using System;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;
using Forms = System.Windows.Forms;

sealed class LocalMemory {
    readonly string path;
    public LocalMemory(string path) { this.path = path; }
    public bool Exists { get { return File.Exists(path); } }
    public void Forget() { File.Delete(path); }
    public List<object> Read() {
        var bytes = ProtectedData.Unprotect(File.ReadAllBytes(path),null,DataProtectionScope.CurrentUser);
        var turns = new JavaScriptSerializer().Deserialize<List<object>>(Encoding.UTF8.GetString(bytes));
        if (turns == null || turns.Count > 6) throw new InvalidDataException();
        return turns;
    }
    public void Save(List<object> turns) {
        var bytes = Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(turns));
        var encrypted = ProtectedData.Protect(bytes,null,DataProtectionScope.CurrentUser);
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        string tmp = path + "." + Guid.NewGuid().ToString("N");
        try {
            File.WriteAllBytes(tmp,encrypted);
            if (Exists) File.Replace(tmp,path,null);
            else File.Move(tmp,path);
        } finally { File.Delete(tmp); }
    }
}

#if !CONTROL_TEST
partial class HeyMate {
    readonly LocalMemory memory = new LocalMemory(Path.Combine(Environment.GetFolderPath(
        Environment.SpecialFolder.LocalApplicationData),"HeyMate",
#if DEBUG
        "dev-history.bin"
#else
        "history.bin"
#endif
    ));
    Forms.ToolStripMenuItem remember;
    void SetupMemory() {
        remember = new Forms.ToolStripMenuItem("Remember last 6 chat turns on this PC");
        menu.Items.Insert(0,remember);
        remember.Click += delegate {
            try {
                if (memory.Exists) {
                    memory.Forget();
                    remember.Checked = false;
                    State("Saved chat removed. New chat clears this session.");
                } else {
                    memory.Save(history);
                    remember.Checked = true;
                    State("Saving up to six chat turns for this Windows account.");
                }
            } catch (Exception e) { State("Memory change failed: " + e.Message); }
        };
        menu.Opening += delegate { remember.Enabled = !busy && speaker == null; };
        if (memory.Exists && String.IsNullOrEmpty(Environment.GetEnvironmentVariable("HEYMATE_SKIP_HISTORY"))) {
            remember.Checked = true;
            try {
                history.AddRange(memory.Read());
                if (history.Count > 0) Line("Memory","Restored " + history.Count + " chat turns. New chat clears them.");
                State("Ready");
            } catch { Line("Memory","Saved chat unreadable. Turn memory off to remove it."); State("Ready"); }
        }
    }
    void SaveHistory() {
        if (!remember.Checked) return;
        try { memory.Save(history); }
        catch { Line("Memory","Could not update saved chat. The previous copy may still exist."); }
    }
}
#endif
