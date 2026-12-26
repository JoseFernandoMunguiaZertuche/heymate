import AppKit

final class Companion: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 440, height: 520),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
    let input = NSTextField()
    let transcript = NSTextView()
    let status = NSTextField(wrappingLabelWithString: "Ready · Local chat")
    let speak = NSButton(checkboxWithTitle: "Speak replies", target: nil, action: nil)
    let voice = NSSpeechSynthesizer()
    var worker: Process?
    var turns: [[String:String]] = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        window.title = "HeyMate"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.level = .floating
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        transcript.isEditable = false
        transcript.isVerticallyResizable = true
        transcript.autoresizingMask = [.width]
        transcript.textContainer?.widthTracksTextView = true
        transcript.font = .systemFont(ofSize: 15)
        scroll.documentView = transcript
        input.placeholderString = "Message HeyMate"
        input.target = self
        input.action = #selector(send)
        let buttons = NSStackView(views: [
            NSButton(title: "Send", target: self, action: #selector(send)),
            NSButton(title: "Stop", target: self, action: #selector(stop)),
            NSButton(title: "New chat", target: self, action: #selector(clear)), speak
        ])
        let stack = NSStackView(views: [scroll, status, input, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        let root = window.contentView!
        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 16),
            stack.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -16),
            stack.topAnchor.constraint(equalTo: root.topAnchor, constant: 16),
            stack.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -16),
            scroll.widthAnchor.constraint(equalTo: stack.widthAnchor),
            scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 180),
            input.widthAnchor.constraint(equalTo: stack.widthAnchor),
            status.widthAnchor.constraint(equalTo: stack.widthAnchor)
        ])
        if let screen = NSScreen.main?.visibleFrame {
            window.setFrameOrigin(NSPoint(x: screen.maxX - 456, y: screen.minY + 16))
        }
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(input)
        NSApp.activate(ignoringOtherApps: true)
        if CommandLine.arguments.contains("--smoke") {
            input.stringValue = "Test local chat"
            send()
        }
    }
    func windowWillClose(_ notification: Notification) { stop(); NSApp.terminate(nil) }
    func applicationWillTerminate(_ notification: Notification) { stop() }
    @objc func stop() {
        if let child = worker, child.isRunning { child.terminate() }
        worker = nil
        voice.stopSpeaking()
        status.stringValue = "Stopped"
    }
    @objc func clear() {
        stop()
        turns.removeAll()
        transcript.string = ""
        input.stringValue = ""
        status.stringValue = "Ready"
    }
    func line(_ text: String) {
        transcript.string += text + "\n\n"
        transcript.scrollToEndOfDocument(nil)
    }
    @objc func send() {
        let text = input.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard worker == nil, !text.isEmpty else { return }
        guard text.count <= 4000 else { status.stringValue = "Use up to 4,000 characters."; return }
        stop()
        let child = Process(), request = Pipe(), response = Pipe()
        child.executableURL = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("heymate-core")
        child.standardInput = request
        child.standardOutput = response
        do {
            let body: [String:Any] = ["text":text, "history":turns]
            let data = try JSONSerialization.data(withJSONObject: body)
            try child.run()
            worker = child
            input.stringValue = ""
            line("You\n" + text)
            status.stringValue = "Thinking…"
            DispatchQueue.global().async {
                try? request.fileHandleForWriting.write(contentsOf: data)
                request.fileHandleForWriting.closeFile()
                let output = response.fileHandleForReading.readDataToEndOfFile()
                child.waitUntilExit()
                let reply = String(decoding: output, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                DispatchQueue.main.async {
                    guard self.worker === child else { return }
                    self.worker = nil
                    guard child.terminationStatus == 0, !reply.isEmpty else {
                        self.status.stringValue = reply.isEmpty ? "Local chat failed" : reply
                        if self.input.stringValue.isEmpty { self.input.stringValue = text }
                        return
                    }
                    self.turns.append(["user":text,"assistant":reply])
                    self.turns = Array(self.turns.suffix(6))
                    self.line("HeyMate\n" + reply)
                    self.status.stringValue = "Ready"
                    if CommandLine.arguments.contains("--smoke") {
                        guard reply == "Fixture reply", self.turns.count == 1,
                              self.transcript.string.contains(reply) else { exit(1) }
                        self.clear()
                        exit(self.turns.isEmpty && self.transcript.string.isEmpty ? 0 : 1)
                    }
                    if self.speak.state == .on { self.voice.startSpeaking(reply) }
                }
            }
        } catch { status.stringValue = error.localizedDescription }
    }
}

let application = NSApplication.shared
let companion = Companion()
application.setActivationPolicy(.regular)
application.delegate = companion
application.run()
