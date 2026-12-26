# HeyMate

Talk to a local assistant, read text from the window you're working in, and review desktop actions before they run.

**Windows 10/11 x64 · 0.4.0 development preview**

[Download the Windows preview](https://github.com/local-llm-net/heymate/releases/tag/v0.4.0) · [Commands](docs/guide.md#windows-desktop-controls) · [Build from source](docs/guide.md#building-the-windows-preview) · [Launch discussion](https://github.com/orgs/local-llm-net/discussions/16)

<img src="docs/images/welcome.png" width="390" alt="HeyMate conversation panel with Talk, Image and Clipboard controls"> <img src="docs/images/approval.png" width="390" alt="Reviewing the steps to save a new note and open it in Notepad">

## Get started

1. Quit any running copy from the tray. Run `HeyMateSetup.exe` with .NET Framework 4.8 installed. This preview is unsigned. [Check the download](docs/releases/0.3.0.md#verify-the-installer) first.
2. Setup checks speech, OCR and local chat. It downloads the 491 MB Qwen model if missing and tests Vulkan acceleration with CPU fallback.
3. Type a question or choose **Talk**. Allow desktop microphone access, then review the transcript and press **Send**. Choose **Higher accuracy** in the menu if fast dictation misses words.

## Try a task

| Say or type | What to expect |
| --- | --- |
| `Help me show details then choose Daily in this window` | Review suggested controls one at a time, as the app changes. |
| `Run task check Details then select Daily in this window` | Review the whole sequence, then let HeyMate run and verify each state change. |
| `Watch this window` | Follow visible text changes for up to one minute. |
| `Copy Documents\notes.txt to Desktop` | Copy a text file without replacing an existing file. |
| `List apps` | Find a name, then use `Launch app Calculator`. |
| `List windows` | Find a unique title, then try `Maximize project notes`. |
| `Switch to project notes then list controls` | Discover names for commands like `Click Next` or `Check Show details`. |
| `Summarize my screen and save it to desktop` | Review the window title. HeyMate reads visible text, summarizes it locally and verifies a new text file. |

Choose **Run actions** only after checking the target. Windows accessibility support varies by app. Screen reading can capture overlapping windows. A dispatched click or saved file cannot be undone by stopping.

**Ctrl + Alt + Space** shows or collapses the panel. **Ctrl + Alt + .** stops pending work when available. Close the panel to hide it; right-click the tray icon to quit.

## Privacy and platforms

The Windows companion uses offline Whisper, Windows OCR and speech synthesis, and Mullama on loopback. History stays in memory by default. Choose **Remember last 6 chat turns on this PC** to save chat encrypted for your Windows account. Desktop files may sync through your Windows account.

Experimental [AppKit and GTK4 companions](docs/guide.md#native-macos-and-linux-clients) support typed local chat and spoken replies. Desktop actions are Windows-only.

The separate [Tauri clipboard app](docs/guide.md#cross-platform-clipboard-app) supports Windows, macOS and Linux and has its own cloud settings.

## Contribute

See the [organization roadmap](https://github.com/orgs/local-llm-net/projects/1) for priorities and task sizes, or [pick a contribution path](https://github.com/orgs/local-llm-net/discussions/9).

Try a [good first issue](https://github.com/local-llm-net/heymate/issues?q=is%3Aopen+label%3A%22good+first+issue%22), pick a [scoped engineering task](https://github.com/local-llm-net/heymate/issues?q=is%3Aopen+label%3Aagent-ready), or [report a hardware test](https://github.com/local-llm-net/heymate/issues/new?template=test_report.yml). Comment to claim a task and follow the [local-llm.net contribution guide](https://github.com/local-llm-net/.github/blob/main/CONTRIBUTING.md).

Use synthetic text and disposable windows in reports. Keep real clipboard contents, conversation history, model keys, and personal screenshots private.
