using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;

class ControlTests {
    static void Assert(bool condition, string message) {
        if (!condition) throw new Exception(message);
    }

    [STAThread]
    static int Main(string[] args) {
        if (args.Length > 0) {
            var window = new Window { Title = args[0], Width = 560, Height = 370,
                WindowStartupLocation = WindowStartupLocation.CenterScreen, Topmost = true };
            var panel = new StackPanel { Margin = new Thickness(24) };
            var entry = new TextBox { FontSize = 20 };
            var button = new Button { Content = "Test action", Height = 36 };
            panel.Children.Add(new TextBlock { Text = "Local preview 123", FontSize = 28 });
            panel.Children.Add(entry);
            panel.Children.Add(button);
            panel.Children.Add(new CheckBox { Content = "Show details" });
            panel.Children.Add(new RadioButton { Content = "Daily" });
            panel.Children.Add(new Expander { Header = "Options", Content = "Settings" });
            panel.Children.Add(new ScrollViewer { Height = 120,
                Content = new TextBlock { Text = new string('\n', 100) + "Last row" } });
            window.Content = panel;
            button.Click += delegate { window.Title = args[0] + " clicked"; };
            new Application().Run(window);
            return 0;
        }
        try { Test().GetAwaiter().GetResult(); return 0; }
        catch (Exception e) { Console.Error.WriteLine(e); return 1; }
    }

    static async Task Test() {
        var plan = DesktopPlan.Parse("Open Notepad, summarize what I'm looking at, and save it to my desktop.");
        Assert(plan != null && plan.Steps.Count == 4, "Missing multi-step plan");
        Assert(DesktopPlan.Parse("Please write a poem") == null, "Ordinary chat became an action");
        Assert(DesktopPlan.Parse("Open Notepad and type Hello").Steps[0].Argument == "Hello", "Wrong dictation");
        Assert(DesktopPlan.Parse("Switch to Example, then click Next").Steps.Count == 2, "Wrong compound command");
        Assert(DesktopPlan.Parse("Open Notepad and write Hello and save it to desktop").Steps[0].Argument == "Hello", "Wrong saved text");
        Assert(DesktopPlan.Parse("open arbitrary-program.exe") == null, "Unknown program accepted");
        var apps = DesktopPlan.Parse("List apps");
        Assert(apps.SystemStep(apps.Steps[0],CancellationToken.None).Length > 0,"Empty catalog");
        try {
            DesktopPlan.Parse("Launch app HeyMateMissing" + Guid.NewGuid().ToString("N")).Bind();
            throw new Exception("Unknown app accepted");
        } catch (Exception e) { if (!e.Message.Contains("exact name")) throw; }
        Assert(DesktopPlan.Parse("Open sound settings").Steps[0].Argument == "sound","Settings route");
        Assert(DesktopPlan.Parse("Switch to Example then list controls").Steps.Count == 2,"Control discovery");
        Assert(DesktopPlan.Parse("Switch to Example then check Details then select Daily").Steps.Count == 3,"Command sequence");
        Assert(DesktopPlan.Parse("Watch this window").Steps.Count == 1,"Live text");
        Assert(DesktopPlan.Parse("Help me show details in this window").Steps.Count == 1,"Guided task");
        string title = "HeyMateFixture" + Guid.NewGuid().ToString("N");
        string temp = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),title)).FullName;
        using (var child = Process.Start(Process.GetCurrentProcess().MainModule.FileName,title)) {
            try {
                var token = new CancellationTokenSource(TimeSpan.FromSeconds(30)).Token;
                var memory = new LocalMemory(Path.Combine(temp,"history.bin"));
                memory.Save(new System.Collections.Generic.List<object>{new {user="private fixture",assistant="sample"}});
                Assert(memory.Read().Count == 1 && !File.ReadAllText(Path.Combine(temp,"history.bin")).Contains("private fixture"),"Memory protection");
                memory.Save(new System.Collections.Generic.List<object>());
                Assert(memory.Read().Count == 0,"Memory reset");
                memory.Forget();
                Assert(!memory.Exists,"Memory removal");
                string a = Path.Combine(temp,"a.txt"), b = Path.Combine(temp,"b.txt");
                File.WriteAllText(a,"first");
                var transfer = new DesktopPlan();
                transfer.SetFileTask(a,b,true);
                transfer.Bind();
                File.WriteAllText(a,"changed");
                try { transfer.FileTask(transfer.Steps[0],token); throw new Exception("Stale source accepted"); }
                catch (Exception e) { if (!e.Message.Contains("Source changed")) throw; }
                transfer.Bind();
                transfer.FileTask(transfer.Steps[0],token);
                Assert(File.ReadAllText(b) == "changed","Copy failed");
                try { transfer.Bind(); throw new Exception("Would overwrite"); }
                catch (Exception e) { if (!e.Message.Contains("already exists")) throw; }
                var move = new DesktopPlan();
                move.SetFileTask(b,Path.Combine(temp,"c.txt"),false);
                move.Bind();
                move.FileTask(move.Steps[0],token);
                Assert(!File.Exists(b),"Move failed");
                Console.WriteLine("Encrypted memory and verified file operations passed");
                while (child.MainWindowHandle == IntPtr.Zero || child.MainWindowTitle != title) {
                    await Task.Delay(100,token);
                    child.Refresh();
                }
                var target = DesktopPlan.Parse("Switch to " + title);
                target.Bind();
                Assert(target.Target == child.MainWindowHandle, "Wrong target");
                System.Windows.Automation.AutomationElement.FromHandle(child.MainWindowHandle).SetFocus();
                await target.Focus(token);
                Console.WriteLine("Window focus verified");
                var choices = target.Choices(token);
                Console.WriteLine(String.Join("; ",choices));
                var guide = new DesktopPlan { Goal = "show details then choose daily then open options" };
                foreach (string expected in new[]{"check","select","expand"}) {
                    var selected = guide.MatchGoal(choices);
                    Assert(selected != null && selected.Kind == expected,"Wrong suggested step: " + expected);
                    guide.Previous.Add(selected.ToString());
                }
                Assert(guide.Finished,"Did not stop at end of task");
                Console.WriteLine("Guided sequence matched three controls");
                int choice = choices.FindIndex(c => c.Kind == "check" && c.Argument == "Show details");
                Assert(choice >= 0 && DesktopPlan.Choose(choices,(choice+1).ToString()) == choices[choice],"Control planning");
                Assert(DesktopPlan.Choose(choices,"0") == null,"Stop choice");
                try { DesktopPlan.Choose(choices,"1 then 2"); throw new Exception("Unexpected model text accepted"); }
                catch (Exception e) { if (!e.Message.Contains("No valid")) throw; }
                Assert(target.Operate(DesktopPlan.Parse("List controls").Steps[0],token).Contains("Show details"),"Missing checkbox");
                foreach (var cmd in new[]{"Check Show details","Check Show details","Uncheck Show details","Select Daily","Expand Options","Collapse Options"}) {
                    await target.Focus(token);
                    Console.WriteLine(target.Operate(DesktopPlan.Parse(cmd).Steps[0],token));
                }
                foreach (var cmd in new[]{"Maximize ","Restore "}) {
                    await target.Focus(token);
                    Assert(target.SystemStep(DesktopPlan.Parse(cmd+title).Steps[1],token).Contains(title),"Window state failed");
                }
                await target.Focus(token);
                var type = DesktopPlan.Parse("Type Hello world").Steps[0];
                Console.WriteLine(target.Operate(type,token));
                try {
                    target.Operate(type,token);
                    throw new Exception("Overwrote a populated field");
                } catch (Exception e) { if (!e.Message.Contains("empty")) throw; }
                await target.Focus(token);
                string scroll = target.Operate(DesktopPlan.Parse("Scroll down").Steps[0],token);
                Assert(scroll.StartsWith("Scrolled"),scroll);
                Console.WriteLine(scroll);
                await target.Focus(token);
                string text = await target.ReadVisible(token);
                Assert(text.Contains("123"), "Live OCR missed fixture text");
                string file = DesktopPlan.SaveIn(temp,text);
                Assert(File.ReadAllText(file) == text, "Saved content mismatch");
                Console.WriteLine("Window OCR and file read-back verified");
                await target.Focus(token);
                target.Operate(DesktopPlan.Parse("Click Test action").Steps[0],token);
                while (child.MainWindowTitle != title + " clicked") {
                    await Task.Delay(100,token);
                    child.Refresh();
                }
                Console.WriteLine("Button invoked and result observed");
                try {
                    target.Operate(type,token);
                    throw new Exception("Stale target accepted");
                } catch (Exception e) { if (!e.Message.Contains("window changed")) throw; }
            } finally {
                if (!child.HasExited) {
                    child.CloseMainWindow();
                    if (!child.WaitForExit(2000)) child.Kill();
                }
                Directory.Delete(temp,true);
            }
        }
    }
}
