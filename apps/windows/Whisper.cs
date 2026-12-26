using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using NAudio.Wave;

// One utterance per instance. Audio stays in memory and goes to whisper.cpp via stdin.
sealed class Whisper : IDisposable {
    readonly MemoryStream samples = new MemoryStream();
    readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
    WaveInEvent microphone;
    Process decoder;
    int voicedSamples, silence, leading;
    bool disposed;
    public bool Recording { get { return microphone != null; } }
    public double Confidence { get; private set; }

    public void Finish() { finished.TrySetResult(true); }

    void Capture(object sender, WaveInEventArgs frame) {
        if (finished.Task.IsCompleted) return;
        double power = 0;
        for (int i = 0; i + 1 < frame.BytesRecorded; i += 2) {
            double v = BitConverter.ToInt16(frame.Buffer, i);
            power += v * v;
        }
        int count = frame.BytesRecorded / 2;
        if (power > count * 220.0 * 220.0) {
            if (voicedSamples == 0) leading = Math.Max(0,silence - 3200);
            voicedSamples += count;
            silence = 0;
        } else silence += count;
        samples.Write(frame.Buffer, 0, frame.BytesRecorded);
        if ((voicedSamples >= 2400 && silence >= 6400) || samples.Length >= 32000 * 30 ||
            (voicedSamples < 2400 && samples.Length >= 32000 * 10)) Finish();
    }

    async Task<byte[]> Record() {
        microphone = new WaveInEvent { WaveFormat = new WaveFormat(16000, 16, 1), BufferMilliseconds = 50 };
        microphone.DataAvailable += Capture;
        microphone.RecordingStopped += (s, e) => {
            if (e.Exception != null) finished.TrySetException(e.Exception);
            else Finish();
        };
        microphone.StartRecording();
        await finished.Task;
        if (disposed) throw new OperationCanceledException();
        CloseMic();
        if (voicedSamples < 2400) throw new Exception("No speech detected. Check the default microphone.");
        using (var wave = new MemoryStream()) {
            using (var writer = new WaveFileWriter(wave, new WaveFormat(16000, 16, 1)))
                writer.Write(samples.GetBuffer(), leading * 2, (int)samples.Length - 2 * (leading + Math.Max(0,silence-2400)));
            return wave.ToArray();
        }
    }

    public sealed class Transcript { public Segment[] transcription { get; set; } }
    public sealed class Segment { public string text { get; set; } public Token[] tokens { get; set; } }
    public sealed class Token { public double p { get; set; } public int id { get; set; } }

    public async Task<string> Listen(Action decoding, bool accurate) {
        byte[] audio;
#if DEBUG
        string fixture = Environment.GetEnvironmentVariable("HEYMATE_TEST_WAV");
        if (!String.IsNullOrEmpty(fixture)) audio = File.ReadAllBytes(fixture);
        else
#endif
        audio = await Record();
        decoding();
        string dir = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Voice");
        // Whisper uses 50 audio context frames/sec. Leave padding on both sides.
        int context = Math.Min(1500, Math.Max(192, (audio.Length + 639) / 640 + 72));
        string model = accurate ? "ggml-base.en-q5_1.bin" : "ggml-tiny.en-q5_1.bin -ac " + context;
        var start = new ProcessStartInfo(Path.Combine(dir, "whisper-cli.exe"),
            "-m " + model + " -l en -t 4 -bs 1 -bo 1 -nt -np -sns --prompt HeyMate -ojf -of - -f -") {
            WorkingDirectory = dir, CreateNoWindow = true, UseShellExecute = false,
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8
        };
        decoder = Process.Start(start);
        decoder.BeginErrorReadLine();
        var output = decoder.StandardOutput.ReadToEndAsync();
        await decoder.StandardInput.BaseStream.WriteAsync(audio, 0, audio.Length);
        decoder.StandardInput.Close();
        if (await Task.WhenAny(output, Task.Delay(90000)) != output)
            throw new TimeoutException("Transcription timed out.");
        string json = await output;
        if (disposed) throw new OperationCanceledException();
        decoder.WaitForExit();
        if (decoder.ExitCode != 0 || String.IsNullOrWhiteSpace(json))
            throw new Exception("Whisper failed. Run Setup to repair voice files.");
        var segments = new JavaScriptSerializer().Deserialize<Transcript>(json).transcription;
        var text = String.Join(" ", segments.Select(s => s.text.Trim())).Trim();
        Confidence = segments.SelectMany(s => s.tokens).Where(t => t.id < 50256)
            .Select(t => t.p).DefaultIfEmpty(0).Average();
        return text;
    }

    void CloseMic() {
        if (microphone == null) return;
        microphone.DataAvailable -= Capture;
        microphone.StopRecording();
        microphone.Dispose();
        microphone = null;
    }

    public void Dispose() {
        if (disposed) return;
        disposed = true;
        finished.TrySetCanceled();
        CloseMic();
        if (decoder != null) {
            try { if (!decoder.HasExited) decoder.Kill(); } catch (InvalidOperationException) {}
            decoder.Dispose();
        }
        samples.Dispose();
    }
}
