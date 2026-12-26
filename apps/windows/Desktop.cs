using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;
using Windows.Storage.Streams;
using Drawing = System.Drawing;

// Only explicit user commands enter this parser. OCR and generated text are data.
sealed partial class DesktopPlan {
    public sealed class Step {
        public string Kind, Argument;
        public Step(string kind, string argument = "") { Kind = kind; Argument = argument; }
        public override string ToString() { return Kind + (Argument.Length == 0 ? "" : ": " + Argument); }
    }
    public readonly List<Step> Steps = new List<Step>();
    public IntPtr Target;
    public string Title;
    public string Preview {
        get { return (Title == null ? "" : "Window: " + Title + "\n") +
            (appId == null ? "" : "Windows app ID: " + appId + "\n") +
            String.Join("\n", Steps.Select((s,i) => (i+1) + ". " + s)); }
    }

    static readonly Dictionary<string,string> Apps = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase) {
        {"notepad","notepad.exe"}, {"calculator","calc.exe"}, {"paint","mspaint.exe"},
        {"file explorer","explorer.exe"}, {"explorer","explorer.exe"}
    };
    static string Folder(string name) {
        switch (name.ToLowerInvariant()) {
            case "documents": return Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
            case "desktop": return Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
            case "pictures": return Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
            case "downloads": return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads");
            default: throw new InvalidOperationException("Unknown folder.");
        }
    }
    static Match Match(string text, string pattern) {
        return Regex.Match(text, "^" + pattern + "$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant,
            TimeSpan.FromMilliseconds(200));
    }

    public static DesktopPlan Parse(string command) {
        string text = Regex.Replace(command.Trim(), @"^(?:(?:hey\s*mate|please|can you|could you)[, ]+)+", "", RegexOptions.IgnoreCase);
        var plan = new DesktopPlan();
        string simple = text.TrimEnd('.', '?', '!');
        Match m;
        if ((m = Match(simple,@"(?:run task|automate)[: ]+(.{1,300}) in this window")).Success) {
            plan.Goal = m.Groups[1].Value;
            plan.Automatic = true;
            plan.Steps.Add(new Step("Inspect controls to prepare a sequence",plan.Goal));
        } else if ((m = Match(simple,@"(?:help me|guide me to|work on) (.{1,300}) in this window")).Success) {
            plan.Steps.Add(new Step("Inspect controls and suggest next step",m.Groups[1].Value));
        } else if ((m = Match(simple,@"watch (?:this window|my screen)( and summari[sz]e changes)?")).Success) {
            plan.Steps.Add(new Step("Watch visible window for 60 seconds",
                m.Groups[1].Success ? "Summarize changes locally" : ""));
        } else if ((m = Match(simple,@"(?:create|make) folder (.{1,80}) in (documents|desktop|downloads|pictures)")).Success) {
            plan.Steps.Add(new Step("Create folder",Child(Folder(m.Groups[2].Value),m.Groups[1].Value)));
        } else if ((m = Match(simple,@"(copy|move|rename) (documents|desktop|downloads|pictures)[\\/](.{1,100}\.txt) to (.{1,100})")).Success) {
            string dir = Folder(m.Groups[2].Value);
            string source = Child(dir,m.Groups[3].Value);
            bool rename = m.Groups[1].Value.Equals("rename",StringComparison.OrdinalIgnoreCase);
            string dest = rename ? Child(dir,m.Groups[4].Value) : Child(Folder(m.Groups[4].Value),Path.GetFileName(source));
            plan.SetFileTask(source,dest,m.Groups[1].Value.Equals("copy",StringComparison.OrdinalIgnoreCase));
        } else if (Match(simple,@"(?:list|show) (?:open )?windows").Success) {
            plan.Steps.Add(new Step("List windows"));
        } else if (Match(simple,@"(?:list|show) (?:installed )?apps").Success) {
            plan.Steps.Add(new Step("List apps"));
        } else if ((m = Match(simple,@"(?:launch|open) app (.{1,100})")).Success) {
            plan.Steps.Add(new Step("Start installed app",m.Groups[1].Value));
        } else if ((m = Match(simple,@"open (display|sound|bluetooth|wi-fi|privacy|storage|notifications|accessibility|windows update) settings")).Success) {
            plan.Steps.Add(new Step("Open settings",m.Groups[1].Value.ToLowerInvariant()));
        } else if ((m = Match(simple,@"(minimize|maximize|restore) (.{1,100})")).Success) {
            plan.Steps.Add(new Step("Switch to",m.Groups[2].Value));
            plan.Steps.Add(new Step("Window state",m.Groups[1].Value.ToLowerInvariant()));
        } else if (Match(simple,@"(?:list|show) controls").Success) {
            plan.Steps.Add(new Step("List controls"));
        } else if ((m = Match(simple,@"(check|uncheck|select|expand|collapse) (.{1,100})")).Success) {
            plan.Steps.Add(new Step(m.Groups[1].Value.ToLowerInvariant(),m.Groups[2].Value));
        } else if ((m = Match(text, @"(?:switch to|focus|activate) (.{1,100}?),? (?:and then|then|and) ((?:type|click|scroll|check|uncheck|select|expand|collapse|list controls) .+|list controls[.!]?)")).Success) {
            plan.Steps.Add(new Step("Switch to",m.Groups[1].Value));
            var parts = Regex.Split(m.Groups[2].Value, @",? (?:and )?then ", RegexOptions.IgnoreCase);
            if (parts.Length > 6) throw new Exception("Use up to six control steps.");
            foreach (var part in parts) {
                if (!Match(part,@"(?:type|click|scroll|check|uncheck|select|expand|collapse) .+|list controls[.!]?").Success)
                    throw new Exception("Use only control commands after switching windows.");
                var next = Parse(part);
                if (next == null || next.Steps.Count != 1 || !RequiresWindow(next.Steps[0].Kind))
                    throw new Exception("Unsupported window step.");
                plan.Steps.Add(next.Steps[0]);
            }
        } else if (Match(simple, @"(?:what(?:['’]s| is) on (?:my |the )?screen|read (?:my |the )?screen|what do you see)").Success) {
            plan.Steps.Add(new Step("Read visible window"));
        } else if ((m = Match(simple, @"(open notepad,? (?:and )?)?summari[sz]e (?:what i['’]m looking at|what i see|(?:my |the )?screen|this window)(?:,? (?:and )?(?:save (?:it |the summary )?(?:to |on )(?:my |the )?desktop))?")).Success) {
            plan.Steps.Add(new Step("Read visible window"));
            plan.Steps.Add(new Step("Summarize locally"));
            if (m.Groups[1].Success || simple.EndsWith("desktop", StringComparison.OrdinalIgnoreCase)) {
                if (simple.EndsWith("desktop", StringComparison.OrdinalIgnoreCase))
                    plan.Steps.Add(new Step("Save new Desktop text file"));
                if (m.Groups[1].Success) plan.Steps.Add(new Step("Open text in Notepad"));
            }
        } else if ((m = Match(simple, @"(?:switch to|focus|activate) (.{1,100})")).Success) {
            plan.Steps.Add(new Step("Switch to", m.Groups[1].Value));
        } else if ((m = Match(simple, @"(?:open|start|launch) (?:the )?(notepad|calculator|paint|file explorer|explorer)")).Success) {
            plan.Steps.Add(new Step("Open app", m.Groups[1].Value));
        } else if ((m = Match(simple, @"(open|list|show) (?:files in )?(?:my |the )?(desktop|documents|pictures|downloads)(?: folder)?(?:[\\/](.+))?")).Success) {
            string path = Folder(m.Groups[2].Value);
            if (String.IsNullOrWhiteSpace(path) || !Directory.Exists(path)) throw new Exception("That folder is unavailable.");
            foreach (var part in m.Groups[3].Value.Split(new[]{'\\','/'},StringSplitOptions.RemoveEmptyEntries)) {
                if (part.Trim(' ','.').Length == 0 || part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                    throw new Exception("Choose a folder or a .txt file under the named location.");
                path = Path.Combine(path, part);
                if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) throw new Exception("Linked paths aren't supported.");
            }
            if (Directory.Exists(path)) plan.Steps.Add(new Step(m.Groups[1].Value.ToLowerInvariant() == "open" ? "Open folder" : "List folder", path));
            else if (File.Exists(path) && Path.GetExtension(path).Equals(".txt",StringComparison.OrdinalIgnoreCase))
                plan.Steps.Add(new Step("View text file", path));
            else throw new Exception("Only folders and .txt files are supported.");
        } else if ((m = Match(text, @"(?:(open notepad,? (?:and |then )?)(?:type|write)|type) (.+?)(,? (?:and |then )save (?:it )?(?:to |on )(?:my |the )?desktop[.!]?)?")).Success) {
            string words = m.Groups[2].Value.Trim('"');
            if (words.Length == 0 || words.Length > 1500 || words.Any(Char.IsControl))
                throw new Exception("Use 1–1500 characters of plain text.");
            if (m.Groups[3].Success) {
                plan.Steps.Add(new Step("Save new Desktop text file", words));
                if (m.Groups[1].Success) plan.Steps.Add(new Step("Open text in Notepad"));
            } else if (m.Groups[1].Success) {
                plan.Steps.Add(new Step("Open Notepad with text", words));
            } else plan.Steps.Add(new Step("Type in empty field", words));
        } else if ((m = Match(simple, @"scroll (up|down)")).Success) {
            plan.Steps.Add(new Step("Scroll", m.Groups[1].Value.ToLowerInvariant()));
        } else if ((m = Match(simple, @"click (?:the )?(.{1,80}?)(?: button)?")).Success) {
            plan.Steps.Add(new Step("Click named button", m.Groups[1].Value.Trim('"')));
        } else return null;
        return plan;
    }

    delegate bool WindowProc(IntPtr hwnd, IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowProc callback, IntPtr arg);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr hwnd, int cmd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder name, int length);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Bounds rect);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wParam, string text,
        uint flags, uint timeout, out IntPtr result);
    [StructLayout(LayoutKind.Sequential)] struct Bounds { public int Left,Top,Right,Bottom; }
    static string Name(IntPtr hwnd) {
        var title = new StringBuilder(512);
        GetWindowText(hwnd,title,title.Capacity);
        return title.ToString();
    }
    static List<IntPtr> Windows(bool minimized) {
        int own = Process.GetCurrentProcess().Id;
        var windows = new List<IntPtr>();
        EnumWindows((hwnd,unused) => {
            int pid;
            GetWindowThreadProcessId(hwnd, out pid);
            if (pid != own && IsWindowVisible(hwnd) && (minimized || !IsIconic(hwnd))) {
                string title = Name(hwnd);
                if (!String.IsNullOrWhiteSpace(title) && title != "Program Manager" && title != "HeyMate") windows.Add(hwnd);
            }
            return true;
        },IntPtr.Zero);
        return windows;
    }
    static bool RequiresWindow(string kind) {
        return new[]{"Inspect controls to prepare a sequence","Inspect controls and suggest next step","Watch visible window for 60 seconds","Read visible window","Click named button","Scroll","Type in empty field",
            "List controls","check","uncheck","select","expand","collapse"}.Contains(kind);
    }

    int targetPid;
    string appId;
    // Resolve through Windows' application catalog. Never pass dictation to a command interpreter.
    static IEnumerable<dynamic> Catalog() {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application",true));
        foreach (dynamic item in shell.NameSpace("shell:AppsFolder").Items())
            if (!String.IsNullOrWhiteSpace((string)item.Name) && !String.IsNullOrWhiteSpace((string)item.Path))
                yield return item;
    }
    static dynamic Installed(string name) {
        var found = Catalog().Where(item => String.Equals((string)item.Name,name,StringComparison.OrdinalIgnoreCase)).Take(2).ToList();
        if (found.Count != 1) throw new Exception("Use the exact name of one installed app. Try List apps.");
        return found[0];
    }
    public static bool IsSystemStep(string kind) {
        return new[]{"List windows","List apps","Start installed app","Open settings","Window state"}.Contains(kind);
    }
    public string SystemStep(Step step,CancellationToken token) {
        token.ThrowIfCancellationRequested();
        switch (step.Kind) {
            case "List windows": return String.Join("\n",Windows(true).Select(Name));
            case "List apps": return String.Join("\n",Catalog().Select(a => (string)a.Name).OrderBy(n => n));
            case "Start installed app":
                dynamic item = Installed(step.Argument);
                if ((string)item.Path != appId) throw new Exception("App changed. Review again.");
                token.ThrowIfCancellationRequested();
                item.InvokeVerb();
                return "Requested launch of " + step.Argument + ". Check the app window.";
            case "Open settings":
                var pages = new Dictionary<string,string> {
                    {"display","display"},{"sound","sound"},{"bluetooth","bluetooth"},{"wi-fi","network-wifi"},
                    {"privacy","privacy"},{"storage","storagesense"},{"notifications","notifications"},
                    {"accessibility","easeofaccess-display"},{"windows update","windowsupdate"}
                };
                Process.Start(new ProcessStartInfo("ms-settings:" + pages[step.Argument]) { UseShellExecute = true });
                return "Requested " + step.Argument + " settings.";
            case "Window state":
                var pattern = (WindowPattern)AutomationElement.FromHandle(Target).GetCurrentPattern(WindowPattern.Pattern);
                var desired = step.Argument == "minimize" ? WindowVisualState.Minimized :
                    step.Argument == "maximize" ? WindowVisualState.Maximized : WindowVisualState.Normal;
                token.ThrowIfCancellationRequested();
                VerifyTarget(true);
                pattern.SetWindowVisualState(desired);
                for (int i=0;i<15;i++) {
                    token.ThrowIfCancellationRequested();
                    if (pattern.Current.WindowVisualState == desired) return Title + ": " + desired;
                    token.WaitHandle.WaitOne(80);
                }
                throw new Exception("Window state could not be confirmed.");
            default: throw new Exception("Unknown system action.");
        }
    }
    public void Bind() {
        var step = Steps[0];
        if (source != null) {
            if (File.Exists(destination) || Directory.Exists(destination)) throw new Exception("Destination already exists.");
            fingerprint = Digest(source);
            return;
        }
        if (step.Kind == "Start installed app") {
            appId = (string)Installed(step.Argument).Path;
            return;
        }
        if (step.Kind == "Switch to") {
            var choices = Windows(true).Where(h => Name(h).IndexOf(step.Argument,StringComparison.OrdinalIgnoreCase) >= 0).ToArray();
            if (choices.Length != 1) throw new Exception("Use a unique part of one window title.");
            Target = choices[0];
        } else if (RequiresWindow(step.Kind))
            Target = Windows(false).FirstOrDefault();
        else return;
        if (Target == IntPtr.Zero) throw new Exception("Open the window you want to work with first.");
        GetWindowThreadProcessId(Target,out targetPid);
        Title = Name(Target);
    }

    void VerifyTarget(bool foreground) {
        int pid;
        GetWindowThreadProcessId(Target,out pid);
        if (pid != targetPid || Name(Target) != Title)
            throw new Exception("The window changed. Select it again and retry.");
        if (foreground && GetForegroundWindow() != Target)
            throw new Exception("Windows did not keep the target in focus. Select the window and try again.");
    }

    public async Task Focus(CancellationToken token) {
        VerifyTarget(false);
        if (IsIconic(Target)) ShowWindowAsync(Target,9);
        if (!SetForegroundWindow(Target)) {
            await Task.Run(() => {
                token.ThrowIfCancellationRequested();
                VerifyTarget(false);
                AutomationElement.FromHandle(Target).SetFocus();
            },token);
        }
        for (int i = 0; i < 40 && GetForegroundWindow() != Target; i++) await Task.Delay(80,token);
        token.ThrowIfCancellationRequested();
        VerifyTarget(true);
    }

    public async Task<string> ReadVisible(CancellationToken token) {
        await Task.Delay(250,token);
        VerifyTarget(true);
        Bounds r;
        if (!GetWindowRect(Target,out r)) throw new Exception("Cannot locate the selected window.");
        var area = Drawing.Rectangle.Intersect(Drawing.Rectangle.FromLTRB(r.Left,r.Top,r.Right,r.Bottom),
            System.Windows.Forms.SystemInformation.VirtualScreen);
        if (area.Width < 20 || area.Height < 20 || Math.Max(area.Width,area.Height) > OcrEngine.MaxImageDimension)
            throw new Exception("Resize the window or use a smaller screenshot.");
        var engine = OcrEngine.TryCreateFromUserProfileLanguages();
        if (engine == null) throw new Exception("Windows OCR language is unavailable.");
        using (var capture = new Drawing.Bitmap(area.Width,area.Height))
        using (var graphics = Drawing.Graphics.FromImage(capture))
        using (var bytes = new MemoryStream()) {
            graphics.CopyFromScreen(area.Location,Drawing.Point.Empty,area.Size);
            VerifyTarget(true);
            capture.Save(bytes,Drawing.Imaging.ImageFormat.Png);
            bytes.Position = 0;
            using (var stream = bytes.AsRandomAccessStream()) {
                var decoder = await BitmapDecoder.CreateAsync(stream);
                using (var image = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied)) {
                    var result = await engine.RecognizeAsync(image);
                    token.ThrowIfCancellationRequested();
                    string text = String.Join("\n",result.Lines.Select(l => l.Text));
                    if (String.IsNullOrWhiteSpace(text)) throw new Exception("No visible text was found.");
                    return text;
                }
            }
        }
    }

    public static string Save(string text) {
        return SaveIn(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),text);
    }

    internal static string SaveIn(string desktop, string text) {
        if (!Directory.Exists(desktop) || String.IsNullOrWhiteSpace(text)) throw new Exception("Desktop or content unavailable.");
        string path = Path.Combine(desktop,"HeyMate " + DateTime.Now.ToString("yyyy-MM-dd HHmmss") + "-" + Guid.NewGuid().ToString("N").Substring(0,6) + ".txt");
        using (var output = new StreamWriter(new FileStream(path,FileMode.CreateNew,FileAccess.Write),new UTF8Encoding(false))) output.Write(text);
        if (File.ReadAllText(path) != text) throw new Exception("The file was created but verification failed.");
        return path;
    }

    public static async Task<string> Launch(string app, string file, CancellationToken token) {
        token.ThrowIfCancellationRequested();
        string executable = Apps[app];
        string path = Path.Combine(executable == "explorer.exe" ? Environment.GetFolderPath(Environment.SpecialFolder.Windows) : Environment.SystemDirectory, executable);
        if (!File.Exists(path)) throw new Exception(app + " isn't installed at its Windows location.");
        using (var process = Process.Start(new ProcessStartInfo(path, file == null ? "" : "\"" + file + "\"") { UseShellExecute = false })) {
            if (process == null) throw new Exception("Windows didn't start " + app);
        }
        for (int i=0; i<24; i++) {
            await Task.Delay(125,token);
            int pid;
            var hwnd = GetForegroundWindow();
            GetWindowThreadProcessId(hwnd,out pid);
            if (pid <= 0) continue;
            try {
                using (var active = Process.GetProcessById(pid)) {
                    string process = active.ProcessName.ToLowerInvariant();
                    bool matches = process == Path.GetFileNameWithoutExtension(executable) ||
                        (executable == "calc.exe" && process.StartsWith("calculator"));
                    if (!matches) continue;
                    if (file != null && Name(hwnd).IndexOf(Path.GetFileNameWithoutExtension(file),StringComparison.OrdinalIgnoreCase) < 0) continue;
                    return "Opened " + (file ?? app) + ".";
                }
            } catch (ArgumentException) { }
        }
        return "Windows accepted the launch request for " + app + ", but I couldn't verify the window.";
    }

    public static async Task<string> NewNote(string content, CancellationToken token) {
        await Launch("notepad",null,token);
        for (int i = 0; i < 35; i++) {
            await Task.Delay(200,token);
            IntPtr hwnd = GetForegroundWindow();
            int pid;
            GetWindowThreadProcessId(hwnd,out pid);
            if (pid <= 0) continue;
            using (var app = Process.GetProcessById(pid)) {
                if (!app.ProcessName.Equals("notepad",StringComparison.OrdinalIgnoreCase)) continue;
            }
            var plan = new DesktopPlan { Target = hwnd, targetPid = pid, Title = Name(hwnd) };
            await Task.Delay(300,token);
            return await Task.Run(() => plan.Operate(new Step("Type in empty field",content), token),token);
        }
        throw new Exception("Notepad did not become active. Open an empty tab and try again.");
    }

    public string Operate(Step step, CancellationToken token) {
        VerifyTarget(true);
        var root = AutomationElement.FromHandle(Target);
        if (step.Kind == "List controls") {
            var types = new[]{ControlType.Button,ControlType.CheckBox,ControlType.RadioButton,ControlType.TabItem,
                ControlType.ListItem,ControlType.ComboBox,ControlType.TreeItem,ControlType.MenuItem};
            var query = new OrCondition(types.Select(t => (Condition)new PropertyCondition(AutomationElement.ControlTypeProperty,t)).ToArray());
            var labels = root.FindAll(TreeScope.Descendants,query).Cast<AutomationElement>()
                .Where(e => !e.Current.IsOffscreen && e.Current.IsEnabled && !e.Current.IsPassword && e.Current.Name.Length > 0)
                .Take(60).Select(e => e.Current.LocalizedControlType + ": " + e.Current.Name).ToArray();
            VerifyTarget(true);
            return labels.Length == 0 ? "No named controls found." : String.Join("\n", labels);
        }
        if (new[]{"check","uncheck","select","expand","collapse"}.Contains(step.Kind)) {
            bool toggle = step.Kind == "check" || step.Kind == "uncheck";
            var available = toggle ? AutomationElement.IsTogglePatternAvailableProperty :
                step.Kind == "select" ? AutomationElement.IsSelectionItemPatternAvailableProperty : AutomationElement.IsExpandCollapsePatternAvailableProperty;
            var query = new AndCondition(new PropertyCondition(available,true),
                new PropertyCondition(AutomationElement.NameProperty,step.Argument,PropertyConditionFlags.IgnoreCase));
            var matches = root.FindAll(TreeScope.Descendants,query).Cast<AutomationElement>()
                .Where(e => !e.Current.IsOffscreen && e.Current.IsEnabled && !e.Current.IsPassword).ToList();
            if (matches.Count == 0) throw new MissingControl();
            if (matches.Count != 1) throw new Exception("Need one matching control. Try List controls.");
            var element = matches[0];
            Action change;
            Func<bool> verified;
            if (toggle) {
                var p = (TogglePattern)element.GetCurrentPattern(TogglePattern.Pattern);
                change = p.Toggle;
                verified = () => p.Current.ToggleState == (step.Kind == "check" ? ToggleState.On : ToggleState.Off);
            } else if (step.Kind == "select") {
                var p = (SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern);
                change = p.Select;
                verified = () => p.Current.IsSelected;
            } else {
                var p = (ExpandCollapsePattern)element.GetCurrentPattern(ExpandCollapsePattern.Pattern);
                change = step.Kind == "expand" ? (Action)p.Expand : p.Collapse;
                verified = () => p.Current.ExpandCollapseState == (step.Kind == "expand" ? ExpandCollapseState.Expanded : ExpandCollapseState.Collapsed);
            }
            if (!verified()) {
                token.ThrowIfCancellationRequested();
                VerifyTarget(true);
                change();
            }
            if (!verified()) throw new Exception("Control state could not be verified. Check the app.");
            return "Verified: " + step;
        }
        if (!new[]{"Click named button","Type in empty field","Scroll"}.Contains(step.Kind))
            throw new Exception("Unsupported control action.");
        bool click = step.Kind == "Click named button";
        bool type = step.Kind == "Type in empty field";
        Condition filter;
        if (click) filter = new AndCondition(new OrCondition(
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Button),
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Hyperlink),
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.MenuItem)),
            new PropertyCondition(AutomationElement.NameProperty,step.Argument,PropertyConditionFlags.IgnoreCase));
        else if (type) filter = new OrCondition(new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Edit),
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Document));
        else filter = new PropertyCondition(AutomationElement.IsScrollPatternAvailableProperty,true);
        var candidates = root.FindAll(TreeScope.Descendants,filter).Cast<AutomationElement>()
            .Where(e => e.Current.IsEnabled && !e.Current.IsOffscreen && !e.Current.IsPassword).ToList();
        if (type && candidates.Count > 1) candidates = candidates.Where(e => e.Current.HasKeyboardFocus).ToList();
        if (!click && !type) candidates = candidates.Where(e => ((ScrollPattern)e.GetCurrentPattern(ScrollPattern.Pattern)).Current.VerticallyScrollable).ToList();
        if (candidates.Count == 0) throw new MissingControl();
        if (candidates.Count != 1) throw new Exception("I couldn't identify one matching accessible control. Focus it or use a more specific name.");
        var control = candidates[0];
        object pattern;
        token.ThrowIfCancellationRequested();
        VerifyTarget(true);
        if (click) {
            if (!control.TryGetCurrentPattern(InvokePattern.Pattern,out pattern)) throw new Exception("Button does not support native activation.");
            token.ThrowIfCancellationRequested();
            VerifyTarget(true);
            ((InvokePattern)pattern).Invoke();
            if (GetForegroundWindow() != Target || Name(Target) != Title)
                return "Invoked " + step.Argument + ". The active window changed.";
            return "Invoked " + step.Argument + ". Check the result in the app.";
        }
        if (type) {
            if (control.Current.ControlType == ControlType.Document &&
                control.Current.NativeWindowHandle != 0 && control.Current.ProcessId == targetPid &&
                control.TryGetCurrentPattern(TextPattern.Pattern,out pattern)) {
                using (var app = Process.GetProcessById(targetPid)) {
                    if (!app.ProcessName.Equals("notepad",StringComparison.OrdinalIgnoreCase))
                        throw new Exception("Use an empty editable field.");
                }
                var document = (TextPattern)pattern;
                string existing = document.DocumentRange.GetText(3);
                if (existing != "" && existing != "\r" && existing != "\r\n")
                    throw new Exception("Notepad contains text. Open a blank tab first.");
                token.ThrowIfCancellationRequested();
                VerifyTarget(true);
                IntPtr result;
                if (SendMessageTimeout(new IntPtr(control.Current.NativeWindowHandle),12,IntPtr.Zero,step.Argument,
                    2,1500,out result) == IntPtr.Zero ||
                    document.DocumentRange.GetText(-1).TrimEnd('\r','\n').Replace("\r\n","\n") != step.Argument.Replace("\r\n","\n"))
                    throw new Exception("Could not verify entry. Check Notepad.");
                return "Entered and verified the text in Notepad.";
            }
            if (!control.TryGetCurrentPattern(ValuePattern.Pattern,out pattern)) throw new Exception("This field doesn't support verified text entry.");
            var value = (ValuePattern)pattern;
            if (value.Current.IsReadOnly || !String.IsNullOrEmpty(value.Current.Value)) throw new Exception("Choose an empty, editable field.");
            token.ThrowIfCancellationRequested();
            VerifyTarget(true);
            value.SetValue(step.Argument);
            if (value.Current.Value != step.Argument) throw new Exception("Text entry could not be verified. Check the field.");
            return "Entered and verified the text.";
        }
        var scroll = (ScrollPattern)control.GetCurrentPattern(ScrollPattern.Pattern);
        double before = scroll.Current.VerticalScrollPercent;
        token.ThrowIfCancellationRequested();
        VerifyTarget(true);
        scroll.Scroll(ScrollAmount.NoAmount,step.Argument == "down" ? ScrollAmount.LargeIncrement : ScrollAmount.LargeDecrement);
        return scroll.Current.VerticalScrollPercent != before ? "Scrolled " + step.Argument + "." : "No movement detected. You may be at the edge.";
    }
}
