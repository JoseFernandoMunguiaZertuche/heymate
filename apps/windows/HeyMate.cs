using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Interop;
using System.Speech.Recognition;
using System.Speech.Synthesis;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using Forms = System.Windows.Forms;
using Drawing = System.Drawing;
using Windows.Media.Ocr;
using Windows.Graphics.Imaging;
using Windows.Storage;

partial class HeyMate {
    [STAThread]
    static void Main() {
        bool first;
        using (var signal = new System.Threading.EventWaitHandle(false,
            System.Threading.EventResetMode.AutoReset, @"Local\HeyMate.Open." +
            System.Security.Principal.WindowsIdentity.GetCurrent().User.Value +
            (File.Exists(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "mullama.exe")) ? ".Installed" : ".Dev"), out first)) {
            if (!first) { signal.Set(); return; }
            Run(signal);
        }
    }

    static void Run(System.Threading.EventWaitHandle signal) {
        var app = new Application();
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("Main.xaml")) {
            var window = (Window)XamlReader.Load(stream);
            var mate = new HeyMate(window);
            var registration = System.Threading.ThreadPool.RegisterWaitForSingleObject(signal, delegate {
                window.Dispatcher.InvokeAsync(() => {
                    mate.OpenPanel();
                });
            }, null, -1, false);
            try { app.Run(window); }
            finally { registration.Unregister(null); mate.runtime.Dispose(); }
        }
    }

    readonly Window window;
    readonly TextBox input;
    readonly ComboBox alternatives;
    string speechPrefix;
    readonly TextBlock status;
    readonly StackPanel transcript;
    readonly CheckBox voice;
    readonly List<object> history = new List<object>();
    SpeechRecognitionEngine mic;
    Whisper whisper;
    bool useWindowsSpeech;
    bool accurateSpeech;
    SpeechSynthesizer speaker;
    Process worker;
    int generation;
    bool busy;
    bool compact;
    bool handsFree;
    bool starting;
    bool managed;
    readonly LocalRuntime runtime = new LocalRuntime();
    readonly CheckBox follow;
    readonly Forms.NotifyIcon tray = new Forms.NotifyIcon();
    readonly Forms.ContextMenuStrip menu = new Forms.ContextMenuStrip();
    [DllImport("user32.dll")]
    static extern bool DestroyIcon(IntPtr icon);

    void OpenPanel() {
        if (!window.IsVisible) window.Show();
        if (compact) Toggle();
        Dock();
        window.Activate();
        input.Focus();
    }

    void HidePanel() {
        Stop();
        window.Hide();
    }

    void SetupTray() {
        using (var image = new Drawing.Bitmap(32, 32))
        using (var canvas = Drawing.Graphics.FromImage(image))
        using (var fill = new Drawing.SolidBrush(Drawing.Color.FromArgb(16,62,55)))
        using (var line = new Drawing.Pen(Drawing.Color.FromArgb(166,245,208), 3)) {
            canvas.SmoothingMode = Drawing.Drawing2D.SmoothingMode.AntiAlias;
            canvas.FillEllipse(fill, 0, 0, 32, 32);
            int[] bars = { 3, 7, 10, 6, 3 };
            for (int i = 0; i < bars.Length; i++)
                canvas.DrawLine(line, 6 + i*5, 16-bars[i], 6 + i*5, 16+bars[i]);
            IntPtr icon = image.GetHicon();
            try { tray.Icon = (Drawing.Icon)Drawing.Icon.FromHandle(icon).Clone(); }
            finally { DestroyIcon(icon); }
        }
        menu.Items.Add("Open HeyMate", null, delegate { OpenPanel(); });
        menu.Items.Add("Compact mode", null, delegate { OpenPanel(); Toggle(); });
        menu.Items.Add("Hide in tray", null, delegate { HidePanel(); });
        menu.Items.Add(new Forms.ToolStripSeparator());
        var talk = menu.Items.Add("Talk", null, delegate { OpenPanel(); if (!busy) Listen(follow.IsChecked == true); });
        menu.Items.Add("Stop", null, delegate { Stop(); });
        var speak = (Forms.ToolStripMenuItem)menu.Items.Add("Speak replies", null, delegate { voice.IsChecked = voice.IsChecked != true; });
        var automatic = (Forms.ToolStripMenuItem)menu.Items.Add("Hands-free", null, delegate { follow.IsChecked = follow.IsChecked != true; });
        menu.Items.Add(new Forms.ToolStripSeparator());
        var accuracy = (Forms.ToolStripMenuItem)menu.Items.Add("Higher accuracy (Whisper Base)", null, delegate {
            Stop();
            accurateSpeech = !accurateSpeech;
            useWindowsSpeech = false;
            State(accurateSpeech ? "Whisper Base selected" : "Fast Whisper selected");
        });
        var windowsSpeech = (Forms.ToolStripMenuItem)menu.Items.Add("Use Windows dictation instead of Whisper", null, delegate {
            Stop();
            useWindowsSpeech = !useWindowsSpeech;
            State(useWindowsSpeech ? "Windows dictation selected" : "Offline Whisper (English) selected");
        });
        menu.Items.Add("New chat", null, delegate { OpenPanel(); Button("Clear").RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Button.ClickEvent)); });
        menu.Items.Add("Quit HeyMate", null, delegate { window.Close(); });
        menu.Opening += delegate {
            talk.Enabled = !busy;
            speak.Checked = voice.IsChecked == true;
            automatic.Checked = follow.IsChecked == true;
            automatic.Enabled = follow.IsEnabled;
            windowsSpeech.Checked = useWindowsSpeech;
            accuracy.Checked = accurateSpeech && !useWindowsSpeech;
        };
        tray.Text = "HeyMate";
        tray.ContextMenuStrip = menu;
        tray.MouseClick += (s,e) => { if (e.Button == Forms.MouseButtons.Left) OpenPanel(); };
        tray.Visible = true;
        window.Closed += delegate {
            tray.Visible = false;
            tray.Icon.Dispose();
            tray.Dispose();
            menu.Dispose();
        };
    }
    [DllImport("user32.dll")]
    static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")]
    static extern bool UnregisterHotKey(IntPtr hwnd, int id);

    void Dock() {
        Rect area = SystemParameters.WorkArea;
        window.Width = Math.Min(compact ? 140 : 412, area.Width - 32);
        window.Height = Math.Min(compact ? 48 : 540, area.Height - 32);
        window.Left = area.Right - window.Width - 16;
        window.Top = area.Bottom - window.Height - 16;
    }

    void Toggle() {
        if (!compact) Stop();
        compact = !compact;
        ((Border)window.FindName("Panel")).Visibility = compact ? Visibility.Collapsed : Visibility.Visible;
        Button("Expand").Visibility = compact ? Visibility.Visible : Visibility.Collapsed;
        Dock();
        if (!compact) {
            window.Activate();
            input.Focus();
            State("Ready");
        }
    }

    HeyMate(Window w) {
        window = w;
#if DEBUG
        if (!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("HEYMATE_TEST_WAV"))) {
            w.ShowActivated = false;
            w.Topmost = false;
        }
#endif
        input = (TextBox)w.FindName("Input");
        alternatives = (ComboBox)w.FindName("Alternatives");
        alternatives.SelectionChanged += delegate {
            var choice = alternatives.SelectedItem as string;
            if (choice == null) return;
            string draft = (speechPrefix + " " + choice).Trim();
            bool truncated = draft.Length > input.MaxLength;
            input.Text = truncated ? draft.Substring(0, input.MaxLength) : draft;
            input.CaretIndex = input.Text.Length;
            State((truncated ? "Text shortened. " : "") + "Review what I heard, then press Send.");
        };
        input.TextChanged += delegate {
            if (alternatives.Visibility == Visibility.Visible && input.IsKeyboardFocused) ClearAlternatives();
        };
        status = (TextBlock)w.FindName("Status");
        transcript = (StackPanel)w.FindName("Transcript");
        voice = (CheckBox)w.FindName("Voice");
        follow = (CheckBox)w.FindName("Follow");
        follow.Unchecked += delegate { if (handsFree) Stop(); };
        Button("Collapse").Click += delegate { Toggle(); };
        Button("Expand").Click += delegate { Toggle(); };
        SetupTray();
        SetupActions();
        Button("Options").Click += delegate { menu.Show(Forms.Cursor.Position); };
        Button("Quit").Click += delegate { HidePanel(); };
        Button("Snip").Click += delegate { ReadImage(true); };
        Dock();
        w.SourceInitialized += delegate {
            var handle = new WindowInteropHelper(w).Handle;
            var source = HwndSource.FromHwnd(handle);
            source.AddHook(WindowMessage);
            if (!RegisterHotKey(handle, 1, 0x4003, 0x20))
                ((TextBlock)w.FindName("Shortcut")).Text = "Ctrl + Alt + Space unavailable";
            globalStop = RegisterHotKey(handle, 2, 0x4003, 0xBE);
            w.Closed += delegate { UnregisterHotKey(handle, 1); UnregisterHotKey(handle, 2); };
        };
        Button("Send").Click += delegate { Send(input.Text); };
        Button("Talk").Click += delegate {
            if (whisper != null && whisper.Recording) whisper.Finish();
            else Listen(follow.IsChecked == true);
        };
        Button("ReadImage").Click += delegate { ReadImage(); };
        Button("Stop").Click += delegate { Stop(); };
        Button("Clear").Click += delegate {
            Stop();
            history.Clear();
            SaveHistory();
            transcript.Children.Clear();
            input.Clear();
            State("Ready");
        };
        voice.Unchecked += delegate { follow.IsChecked = false; follow.IsEnabled = false; if (speaker != null) Stop(); };
        voice.Checked += delegate { follow.IsEnabled = true; };
        input.KeyDown += (s, e) => { if (e.Key == Key.Enter) Send(input.Text); };
        w.PreviewKeyDown += (s, e) => { if (e.Key == Key.Escape) Stop(); };
        w.Closing += delegate { Stop(); runtime.Dispose(); };
        w.Loaded += async delegate {
            input.Focus();
            string dir = AppDomain.CurrentDomain.BaseDirectory;
            if (!File.Exists(Path.Combine(dir, "mullama.exe")) ||
                !String.IsNullOrEmpty(Environment.GetEnvironmentVariable("HEYMATE_MULLAMA_PORT"))) return;
            managed = starting = true;
            State("Starting the local model...");
            string message = "Ready";
            try {
                await runtime.Start(dir);
                message = runtime.Accelerated ? "Ready  ·  Local GPU" : "Ready  ·  Local CPU";
            }
            catch (Exception e) { message = e.Message; }
            starting = false;
            State(message);
        };
    }

    IntPtr WindowMessage(IntPtr hwnd, int msg, IntPtr key, IntPtr data, ref bool handled) {
        if (msg == 0x0312 && key.ToInt32() == 2) {
            Stop();
            handled = true;
        }
        if (msg == 0x0312 && key.ToInt32() == 1 && window.IsEnabled) {
            if (!window.IsVisible) OpenPanel(); else Toggle();
            handled = true;
        }
        if (msg == 0x007E || msg == 0x001A) window.Dispatcher.InvokeAsync(Dock);
        return IntPtr.Zero;
    }

    Button Button(string name) { return (Button)window.FindName(name); }

    void State(string text, bool working = false) {
        status.Text = text;
        busy = working || starting;
        Button("Snip").IsEnabled = Button("ReadImage").IsEnabled = Button("Talk").IsEnabled = Button("Send").IsEnabled = !busy;
        Button("Talk").Content = "Talk";
        ((StackPanel)window.FindName("Welcome")).Visibility = transcript.Children.Count == 0 && !busy ? Visibility.Visible : Visibility.Collapsed;
    }

    async void ReadImage(bool clipboard = false) {
        Stop();
        var picker = new Microsoft.Win32.OpenFileDialog { Filter = "Images|*.png;*.jpg;*.jpeg;*.bmp" };
        if (!clipboard && picker.ShowDialog(window) != true) { State("Ready"); return; }
        int id = generation;
        State("Reading locally with Windows OCR...", true);
        try {
            var engine = OcrEngine.TryCreateFromUserProfileLanguages();
            if (engine == null) { State("Install a Windows OCR language first."); return; }
            Windows.Storage.Streams.IRandomAccessStream stream;
            if (clipboard) {
                var data = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
                if (!data.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Bitmap)) {
                    State("Take a screenshot with Win + Shift + S first.");
                    return;
                }
                var image = await data.GetBitmapAsync();
                stream = await image.OpenReadAsync();
            } else {
                var file = await StorageFile.GetFileFromPathAsync(picker.FileName);
                stream = await file.OpenAsync(FileAccessMode.Read);
            }
            using (stream) {
                var decoder = await Windows.Graphics.Imaging.BitmapDecoder.CreateAsync(stream);
                if (id != generation) return;
                if (Math.Max(decoder.PixelWidth, decoder.PixelHeight) > OcrEngine.MaxImageDimension) {
                    State("Image too large for Windows OCR. Try a smaller crop.");
                    return;
                }
                using (var bitmap = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied)) {
                    var result = await engine.RecognizeAsync(bitmap);
                    if (id != generation) return;
                    if (String.IsNullOrWhiteSpace(result.Text)) { State("No text found."); return; }
                    string draft = (input.Text + " " + result.Text).Trim();
                    bool truncated = draft.Length > input.MaxLength;
                    input.Text = truncated ? draft.Substring(0, input.MaxLength) : draft;
                    State((truncated ? "Text shortened. " : "") + "Review the text before sending.");
                    input.Focus();
                }
            }
        } catch (Exception e) {
            if (id == generation) State("Windows OCR unavailable: " + e.Message);
        }
    }

    void ClearAlternatives() {
        alternatives.Visibility = Visibility.Collapsed;
        alternatives.ItemsSource = null;
        speechPrefix = null;
    }

    void Stop() {
        CancelActions();
#if DEBUG
        if (whisper != null && !String.IsNullOrEmpty(Environment.GetEnvironmentVariable("HEYMATE_TEST_WAV")))
            Console.Error.WriteLine("Voice interrupted: " + new StackTrace(1, false).ToString());
#endif
        ClearAlternatives();
        handsFree = false;
        generation++;
        if (whisper != null) {
            whisper.Dispose();
            whisper = null;
        }
        if (mic != null) {
            mic.RecognizeAsyncCancel();
            mic.Dispose();
            mic = null;
        }
        if (speaker != null) {
            speaker.SpeakAsyncCancelAll();
            speaker.Dispose();
            speaker = null;
        }
        if (worker != null) {
            try { worker.Kill(); } catch (InvalidOperationException) { }
            worker = null;
        }
        State("Stopped");
    }

    void Listen(bool continuous) {
        Stop();
        handsFree = continuous;
        int id = generation;
        if (!useWindowsSpeech) {
            ListenOffline(id, continuous);
            return;
        }
        try {
            var engines = SpeechRecognitionEngine.InstalledRecognizers();
            if (engines.Count == 0) { State("Install a Windows speech language or type below."); return; }
            mic = new SpeechRecognitionEngine(engines[0]);
            mic.LoadGrammar(new DictationGrammar());
#if DEBUG
            string fixture = Environment.GetEnvironmentVariable("HEYMATE_TEST_WAV");
            if (!String.IsNullOrEmpty(fixture)) mic.SetInputToWaveFile(fixture);
            else
#endif
            mic.SetInputToDefaultAudioDevice();
            mic.RecognizeCompleted += (s, e) => window.Dispatcher.InvokeAsync(() => {
                if (id != generation) return;
                mic.Dispose();
                mic = null;
                State("I didn't catch that. Try again or type below.");
                if (!e.Cancelled && e.Error == null && e.Result != null) {
                    string words = e.Result.Text.Trim().TrimEnd('.', '!', '?');
                    if (words.Equals("stop listening", StringComparison.OrdinalIgnoreCase)) {
                        Stop();
                    } else if (!continuous || e.Result.Confidence < 0.8 || input.Text.Length != 0) {
                        handsFree = false;
                        speechPrefix = input.Text;
                        var choices = new[] { e.Result.Text }.Concat(e.Result.Alternates.Select(a => a.Text))
                            .Distinct(StringComparer.OrdinalIgnoreCase).Take(5).ToArray();
                        alternatives.ItemsSource = choices;
                        alternatives.SelectedIndex = 0;
                        if (choices.Length > 1) alternatives.Visibility = Visibility.Visible;
                        input.Focus();
                    } else Send(e.Result.Text, true);
                }
            });
            State(continuous ? "Listening... Say “stop listening” to finish." : "Listening...", true);
            mic.RecognizeAsync(RecognizeMode.Single);
        } catch (Exception e) {
            Stop();
            State("Microphone unavailable: " + e.Message);
        }
    }

    async void ListenOffline(int id, bool continuous) {
        using (var session = new Whisper()) {
            whisper = session;
            State("Listening with Whisper… Pause or press Finish.", true);
            Button("Talk").Content = "Finish";
            Button("Talk").IsEnabled = true;
            try {
                string text = await session.Listen(() => State("Transcribing locally…", true), accurateSpeech);
                if (generation != id) return;
                whisper = null;
                State("Ready");
                if (String.IsNullOrWhiteSpace(text)) { State("No speech detected."); return; }
                if (text.TrimEnd('.', '!', '?').Equals("stop listening", StringComparison.OrdinalIgnoreCase)) {
                    Stop();
                } else if (continuous && session.Confidence >= 0.8 && input.Text.Length == 0) {
                    Send(text, true);
                } else {
                    handsFree = false;
                    speechPrefix = input.Text;
                    alternatives.ItemsSource = new[] { text };
                    alternatives.SelectedIndex = 0;
                    input.Focus();
                }
            } catch (Exception error) {
                if (generation == id) {
                    whisper = null;
                    handsFree = false;
                    State("Voice: " + error.Message + " Windows dictation is available in the menu.");
                }
            }
        }
    }

    int speaking;
    void SpeechDone() {
        if (worker != null || speaking > 0 || speaker == null) return;
        speaker.Dispose();
        speaker = null;
        State("Ready");
        if (handsFree) Listen(true);
    }

    void Say(string reply) {
        if (String.IsNullOrWhiteSpace(reply) || voice.IsChecked != true) return;
        int id = generation;
        try {
            if (speaker == null) {
                speaking = 0;
                speaker = new SpeechSynthesizer { Rate = 2 };
                speaker.SpeakCompleted += (s, e) => window.Dispatcher.InvokeAsync(() => {
                    if (id != generation || s != speaker) return;
                    speaking--;
                    if (e.Error != null) handsFree = false;
                    SpeechDone();
                });
            }
            speaking++;
            State("Speaking...  Press Esc to interrupt.", worker != null);
            speaker.SpeakAsync(reply);
        } catch (Exception e) {
            if (speaker != null) speaker.Dispose();
            speaker = null;
            handsFree = false;
            State("Audio unavailable: " + e.Message, worker != null);
        }
    }

    TextBlock Line(string name, string text) {
        transcript.Children.Add(new TextBlock {
            Text = name, FontWeight = FontWeights.SemiBold, Foreground = Brushes.Teal
        });
        var line = new TextBlock {
            Text = text, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 4, 8, 16)
        };
        transcript.Children.Add(line);
        ((ScrollViewer)window.FindName("Scroll")).ScrollToEnd();
        return line;
    }

    async Task<string> Ask(string text, int id, bool stream) {
        var start = new ProcessStartInfo(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "heymate-core.exe"), stream ? "--stream" : "") {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
            RedirectStandardOutput = true, StandardOutputEncoding = Encoding.UTF8
        };
        var serializer = new JavaScriptSerializer();
        using (var process = Process.Start(start)) {
            worker = process;
            try {
                var bytes = Encoding.UTF8.GetBytes(serializer.Serialize(new { text, history = stream ? history : new List<object>() }));
                await process.StandardInput.BaseStream.WriteAsync(bytes, 0, bytes.Length);
                process.StandardInput.Close();
                if (!stream) {
                    string answer = (await process.StandardOutput.ReadToEndAsync()).Trim();
                    await Task.Run(() => process.WaitForExit());
                    if (process.ExitCode != 0 || answer.Length == 0) throw new Exception(answer);
                    return answer;
                }
                string record, reply = "", pending = "";
                TextBlock line = null;
                while ((record = await process.StandardOutput.ReadLineAsync()) != null) {
                    if (generation != id) throw new OperationCanceledException();
                    var evt = serializer.Deserialize<Dictionary<string,string>>(record);
                    if (evt.ContainsKey("error")) throw new Exception(evt["error"]);
                    if (evt.ContainsKey("reply")) { reply = evt["reply"]; break; }
                    if (!evt.ContainsKey("delta")) continue;
                    if (line == null) line = Line("HeyMate", "");
                    line.Text += evt["delta"];
                    pending += evt["delta"];
                    ((ScrollViewer)window.FindName("Scroll")).ScrollToEnd();
                    if (pending.Length >= 5 && ".!?\n".Contains(pending.Last())) {
                        Say(pending);
                        pending = "";
                    }
                }
                if (generation != id) throw new OperationCanceledException();
                if (String.IsNullOrWhiteSpace(reply)) throw new Exception("No reply from the local model.");
                if (line == null) { Line("HeyMate", reply); pending = reply; }
                else line.Text = reply;
                Say(pending);
                return reply;
            } finally { if (worker == process) worker = null; }
        }
    }

    async void Send(string text, bool continuous = false) {
        if (busy || String.IsNullOrWhiteSpace(text)) return;
        Stop();
        handsFree = continuous;
        int id = generation;
        if (input.Text == text) input.Clear();
        Line("You", text);
        State("Thinking...", true);
        try {
            var plan = DesktopPlan.Parse(text);
            if (plan != null) {
                handsFree = false;
                await Task.Run(() => plan.Bind());
                if (id != generation) return;
                Review(plan);
                return;
            }
            if (managed && !runtime.Running) {
                starting = true;
                State("Restarting the local model...");
                try { await runtime.Start(AppDomain.CurrentDomain.BaseDirectory); }
                finally { starting = false; }
                if (id != generation) { State("Stopped"); return; }
                State("Thinking...", true);
            }
            string reply = await Ask(text, id, true);
            if (id != generation) return;
            history.Add(new { user = text, assistant = reply });
            if (history.Count > 6) history.RemoveAt(0);
            SaveHistory();
            State(speaker == null ? "Ready" : "Speaking... Press Esc to interrupt.");
            SpeechDone();
        } catch (Exception e) {
            if (id == generation) {
                Stop();
                if (input.Text.Length == 0) input.Text = text;
                State("Conversation unavailable: " + e.Message);
            }
        }
    }
}
