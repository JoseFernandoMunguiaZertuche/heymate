"""GTK4 client. The adjacent Rust worker handles loopback chat."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import threading

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk


class Companion(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="net.dmware.HeyMate")
        self.history = []
        self.window = self.worker = self.speaker = None

    def do_activate(self):
        if self.window:
            self.window.present()
            return
        self.window = Gtk.ApplicationWindow(application=self, title="HeyMate")
        self.window.set_default_size(430, 520)
        panel = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                        margin_top=16, margin_bottom=16, margin_start=16, margin_end=16)
        self.window.set_child(panel)
        self.log = Gtk.TextView(editable=False, cursor_visible=False, wrap_mode=Gtk.WrapMode.WORD_CHAR)
        panel.append(Gtk.ScrolledWindow(child=self.log, vexpand=True))
        self.status = Gtk.Label(label="Ready · Local chat", xalign=0, wrap=True)
        panel.append(self.status)
        self.entry = Gtk.Entry(placeholder_text="Message HeyMate", max_length=4000)
        self.entry.connect("activate", self.send)
        panel.append(self.entry)
        row = Gtk.Box(spacing=8)
        panel.append(row)
        for label, handler in [("Send", self.send), ("Stop", self.stop), ("New chat", self.clear)]:
            button = Gtk.Button(label=label)
            button.connect("clicked", handler)
            row.append(button)
        self.speak = Gtk.CheckButton(label="Speak replies")
        self.speak.set_sensitive(bool(shutil.which("espeak-ng")))
        row.append(self.speak)
        self.window.connect("close-request", self.stop)
        self.window.present()
        self.entry.grab_focus()
        if "--smoke" in sys.argv:
            GLib.idle_add(self.run_smoke)

    def run_smoke(self):
        self.entry.set_text("Test local chat")
        self.send()
        return False

    def stop(self, *_):
        for proc in (self.worker, self.speaker):
            if proc and proc.poll() is None:
                proc.terminate()
        self.worker = self.speaker = None
        self.status.set_label("Stopped")
        return False

    def clear(self, *_):
        self.stop()
        self.history.clear()
        self.log.get_buffer().set_text("")
        self.entry.set_text("")
        self.status.set_label("Ready")

    def line(self, text):
        buf = self.log.get_buffer()
        buf.insert(buf.get_end_iter(), text + "\n\n")
        self.log.scroll_to_iter(buf.get_end_iter(), 0, False, 0, 0)

    def send(self, *_):
        text = self.entry.get_text().strip()
        if not text or self.worker:
            return
        self.stop()
        path = Path(__file__).resolve().with_name("heymate-core")
        try:
            proc = subprocess.Popen([str(path)], stdin=subprocess.PIPE,
                                    stdout=subprocess.PIPE, encoding="utf-8")
        except OSError as error:
            self.status.set_label(str(error))
            return
        self.worker = proc
        self.line("You\n" + text)
        self.entry.set_text("")
        self.status.set_label("Thinking…")
        payload = json.dumps({"text": text, "history": self.history})

        def chat():
            try:
                answer = proc.communicate(payload, timeout=100)[0].strip()
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.communicate()
                answer = "Local model timed out."
            GLib.idle_add(self.finish, proc, text, answer)

        threading.Thread(target=chat, daemon=True).start()

    def finish(self, proc, text, answer):
        if self.worker is not proc:
            return
        self.worker = None
        if proc.returncode or not answer:
            self.status.set_label(answer or "Local chat failed")
            if not self.entry.get_text():
                self.entry.set_text(text)
            return
        self.history = (self.history + [{"user": text, "assistant": answer}])[-6:]
        self.line("HeyMate\n" + answer)
        self.status.set_label("Ready")
        if "--smoke" in sys.argv:
            assert answer == "Fixture reply" and len(self.history) == 1
            assert self.log.get_buffer().get_char_count() > 0
            self.clear()
            assert not self.history and not self.log.get_buffer().get_char_count()
            self.window.close()
            return
        if self.speak.get_active():
            try:
                self.speaker = subprocess.Popen(["espeak-ng", "--stdin"], stdin=subprocess.PIPE)
                threading.Thread(target=self.speaker.communicate,
                                 args=(answer.encode(),), daemon=True).start()
            except OSError:
                self.status.set_label("Speech unavailable")


if __name__ == "__main__":
    raise SystemExit(Companion().run([sys.argv[0]]))
