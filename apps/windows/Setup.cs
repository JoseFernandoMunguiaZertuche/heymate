using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using Microsoft.Win32;
using Windows.Media.Ocr;

class Setup {
    static readonly string destination = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "HeyMate");
    static readonly string modelPath = Path.Combine(LocalRuntime.Home, "models",
        "Qwen--Qwen2.5-0.5B-Instruct-GGUF", "qwen2.5-0.5b-instruct-q4_k_m.gguf");
    const string modelHash = "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db";

    static bool ValidModel() {
        if (!File.Exists(modelPath)) return false;
        using (var file = File.OpenRead(modelPath))
        using (var sha = SHA256.Create())
            return BitConverter.ToString(sha.ComputeHash(file)).Replace("-", "").ToLowerInvariant() == modelHash;
    }

    static void CheckWindows(bool interactive) {
        int release = (int)Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full", "Release", 0);
        if (release < 528040) throw new Exception("Install .NET Framework 4.8 or later and retry.");
        bool speech = SpeechRecognitionEngine.InstalledRecognizers().Count > 0;
        bool ocr = OcrEngine.TryCreateFromUserProfileLanguages() != null;
        bool voice;
        using (var synth = new SpeechSynthesizer()) voice = synth.GetInstalledVoices().Any(v => v.Enabled);
        Console.WriteLine("Windows speech: {0}   Voice: {1}   OCR: {2}", speech, voice, ocr);
        if (voice && ocr) return;
        if (!interactive) throw new Exception("Windows language components missing. Run Setup interactively.");
        Console.Write("Install missing English (US) speech, voice or OCR features via Windows Update? [y/N] ");
        if (!String.Equals(Console.ReadLine(), "y", StringComparison.OrdinalIgnoreCase))
            throw new Exception("Install the missing Windows language features and retry.");
        var command = "$ErrorActionPreference='Stop';";
        foreach (var name in new [] { "Basic", "TextToSpeech", "OCR" }) {
            if ((name == "OCR" && ocr) || (name == "Speech" && speech) || (name == "TextToSpeech" && voice)) continue;
            command += "Add-WindowsCapability -Online -Name Language." + name + "~~~en-US~0.0.1.0;";
        }
        using (var process = Process.Start(new ProcessStartInfo(
            Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"),
            "-NoProfile -Command \"" + command + "\"") { UseShellExecute = true, Verb = "runas" })) {
            process.WaitForExit();
            if (process.ExitCode != 0) throw new Exception("Windows language installation failed.");
        }
        throw new Exception("Restart Windows if prompted, then run Setup again to verify language support.");
    }

    static void Extract(string dir, string name) {
        using (var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        using (var output = File.Create(Path.Combine(dir, name))) resource.CopyTo(output);
    }

    // The GPU driver can retain an image handle briefly after the probe exits.
    static void RemoveStage(string stage) {
        for (int attempt = 0; attempt < 6; attempt++) {
            try {
                DeleteImage(stage);
                return;
            } catch (IOException e) {
                if (attempt == 5) Console.Error.WriteLine("Temporary files retained at " + stage + ": " + e.Message);
            } catch (UnauthorizedAccessException e) {
                if (attempt == 5) Console.Error.WriteLine("Temporary files retained at " + stage + ": " + e.Message);
            }
            if (attempt < 5) System.Threading.Thread.Sleep(100 << attempt);
        }
    }

    static void DeleteImage(string stage) {
        if (!Directory.Exists(stage)) return;
        foreach (string file in Directory.EnumerateFiles(stage, "*", SearchOption.AllDirectories)) {
            var attrs = File.GetAttributes(file);
            if ((attrs & FileAttributes.ReadOnly) != 0)
                File.SetAttributes(file, attrs & ~FileAttributes.ReadOnly);
        }
        Directory.Delete(stage, true);
    }

    static void RunInstaller(string command) {
        string log = Path.Combine(Path.GetTempPath(), "HeyMate-" + Guid.NewGuid().ToString("N") + ".log");
        using (var process = Process.Start(new ProcessStartInfo(
            Path.Combine(Environment.SystemDirectory, "msiexec.exe"),
            command + " /qn /norestart /L*V \"" + log + "\"") { UseShellExecute = false })) {
            process.WaitForExit();
            if (process.ExitCode != 0) throw new Exception("Windows Installer returned " + process.ExitCode + ". See " + log);
        }
        File.Delete(log);
    }

    static bool VerifyChat(string stage) {
        bool gpu;
        using (var runtime = new LocalRuntime()) {
            runtime.Start(stage).GetAwaiter().GetResult();
            gpu = runtime.Accelerated;
            Console.WriteLine("Runtime: " + (runtime.Accelerated ? "Vulkan" : "CPU"));
            var start = new ProcessStartInfo(Path.Combine(stage, "heymate-core.exe"), "--stream") {
                UseShellExecute = false, RedirectStandardInput = true, RedirectStandardOutput = true
            };
            using (var worker = Process.Start(start)) {
                worker.StandardInput.WriteLine("{\"text\":\"Respond with just the word hello.\"}");
                worker.StandardInput.Close();
                string line, reply = "";
                var parser = new System.Web.Script.Serialization.JavaScriptSerializer();
                while ((line = worker.StandardOutput.ReadLine()) != null) {
                    var evt = parser.Deserialize<System.Collections.Generic.Dictionary<string,string>>(line);
                    if (evt.ContainsKey("error")) throw new Exception(evt["error"]);
                    if (evt.ContainsKey("reply")) reply = evt["reply"];
                }
                worker.WaitForExit();
                if (worker.ExitCode != 0 || String.IsNullOrWhiteSpace(reply))
                    throw new Exception("Local chat check failed: " + reply);
                Console.WriteLine("Local chat passed: " + reply);
            }
        }
        foreach (string key in new [] { "HEYMATE_SESSION_KEY", "HEYMATE_MULLAMA_PORT", "HEYMATE_MULLAMA_MODEL" })
            Environment.SetEnvironmentVariable(key, null);
        return gpu;
    }

    [STAThread]
    static int Main(string[] args) {
        bool verify = args.Contains("--verify");
        bool unattended = args.Contains("--yes") || verify;
        string stage = Path.Combine(Path.GetTempPath(), "HeyMate-" + Guid.NewGuid().ToString("N"));
        try {
            Console.WriteLine("HeyMate Windows preview | Local installation for this user");
            if (!unattended) {
                Console.Write("Install HeyMate, Mullama and Qwen2.5 0.5B (491 MB if missing)? [y/N] ");
                if (!String.Equals(Console.ReadLine(), "y", StringComparison.OrdinalIgnoreCase)) return 1;
            }
            CheckWindows(!unattended);
            if (!verify && Process.GetProcessesByName("HeyMate").Any(p =>
                String.Equals(p.MainModule.FileName, Path.Combine(destination, "HeyMate.exe"), StringComparison.OrdinalIgnoreCase)))
                throw new Exception("Quit HeyMate before installing an update.");
            Directory.CreateDirectory(stage);
            Extract(stage, "HeyMate.msi");
            string package = "\"" + Path.Combine(stage, "HeyMate.msi") + "\"";
            string image = Path.Combine(stage, "Image");
            RunInstaller("/a " + package + " TARGETDIR=\"" + image + "\"");
            string binaries = Path.GetDirectoryName(Directory.GetFiles(image, "HeyMate.exe", SearchOption.AllDirectories).Single());
            string voiceDir = Path.Combine(binaries, "Voice");
            using (var model = File.OpenRead(Path.Combine(voiceDir, "ggml-tiny.en-q5_1.bin")))
            using (var sha = SHA256.Create()) {
                if (BitConverter.ToString(sha.ComputeHash(model)).Replace("-", "").ToLowerInvariant() !=
                    "c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b")
                    throw new Exception("Invalid fast speech model.");
            }
            using (var model = File.OpenRead(Path.Combine(voiceDir, "ggml-base.en-q5_1.bin")))
            using (var sha = SHA256.Create()) {
                if (BitConverter.ToString(sha.ComputeHash(model)).Replace("-", "").ToLowerInvariant() !=
                    "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f")
                    throw new Exception("Invalid Whisper speech model.");
            }
            using (var speech = Process.Start(new ProcessStartInfo(Path.Combine(voiceDir, "whisper-cli.exe"), "--help") {
                WorkingDirectory = voiceDir, UseShellExecute = false, RedirectStandardError = true, RedirectStandardOutput = true
            })) {
                speech.BeginErrorReadLine();
                speech.BeginOutputReadLine();
                if (!speech.WaitForExit(15000)) { speech.Kill(); throw new TimeoutException("Voice check timed out."); }
                if (speech.ExitCode != 0) throw new Exception("Whisper could not start. Check the Visual C++ x64 runtime.");
            }
            Console.WriteLine("Offline Whisper runtime and model verified.");
            if (!ValidModel()) {
                if (verify) throw new Exception("Model missing or invalid.");
                if (File.Exists(modelPath)) File.Move(modelPath, modelPath + ".invalid-" + Guid.NewGuid().ToString("N"));
                Console.WriteLine("Downloading Qwen2.5 0.5B from Hugging Face...");
                var start = new ProcessStartInfo(Path.Combine(binaries, "mullama.exe"), "pull " + LocalRuntime.Alias) {
                    UseShellExecute = false
                };
                start.EnvironmentVariables["MULLAMA_HOME"] = LocalRuntime.Home;
                using (var pull = Process.Start(start)) {
                    if (!pull.WaitForExit(1800000)) { pull.Kill(); throw new TimeoutException("Model download timed out."); }
                    if (pull.ExitCode != 0) throw new Exception("Model download failed. Check connectivity and retry.");
                }
                if (!ValidModel()) throw new Exception("Model checksum failed. Model will not be loaded.");
            }
            Console.WriteLine("Model verified. Testing the local service...");
            bool gpu;
            try { gpu = VerifyChat(binaries); }
            catch (Exception error) {
                Console.WriteLine(error.Message + " Retrying with the CPU runtime...");
                string vulkan = Path.Combine(binaries, "mullama-vulkan.exe");
                if (File.Exists(vulkan)) {
                    File.SetAttributes(vulkan, FileAttributes.Normal);
                    File.Delete(vulkan);
                }
                gpu = VerifyChat(binaries);
            }
            if (verify) return 0;
            RunInstaller("/i " + package + " ADDLOCAL=" + (gpu ? "Main,GPU" : "Main REMOVE=GPU"));
            string app = Path.Combine(destination, "HeyMate.exe");
            Console.WriteLine("Installed " + app);
            Process.Start(new ProcessStartInfo(app) { UseShellExecute = false, WorkingDirectory = destination });
            return 0;
        } catch (Exception e) {
            Console.Error.WriteLine("Setup stopped: " + e.Message);
            if (!unattended) Console.ReadLine();
            return 1;
        } finally {
            RemoveStage(stage);
        }
    }
}
