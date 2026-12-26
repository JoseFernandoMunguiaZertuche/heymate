# Test the native UI and Rust worker against an isolated loopback server.
param([switch]$WithSpeech, [string]$Phrase = 'Please open the window.')
$ErrorActionPreference = 'Stop'
$env:HEYMATE_SKIP_HISTORY = '1'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
if (!('HeyMateWindows' -as [type])) {
Add-Type -ReferencedAssemblies Accessibility @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class HeyMateWindows {
    [DllImport("oleacc.dll")]
    static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint id, ref Guid iid,
        [MarshalAs(UnmanagedType.Interface)] out Accessibility.IAccessible obj);
    public static bool InvokeMenu(IntPtr hwnd, string name) {
        Guid iid = typeof(Accessibility.IAccessible).GUID;
        Accessibility.IAccessible root;
        if (AccessibleObjectFromWindow(hwnd, 0xfffffffc, ref iid, out root) != 0 || root == null) return false;
        for (int i = 1; i <= root.accChildCount; i++) {
            var item = root.get_accChild(i) as Accessibility.IAccessible;
            if (item != null && item.get_accName(0) == name) {
                item.accDoDefaultAction(0);
                return true;
            }
        }
        return false;
    }
    delegate bool Callback(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    public static IntPtr[] Visible(int id) {
        var result = new List<IntPtr>();
        EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
            int pid;
            GetWindowThreadProcessId(hwnd, out pid);
            if (pid == id && IsWindowVisible(hwnd)) result.Add(hwnd);
            return true;
        }, IntPtr.Zero);
        return result.ToArray();
    }
}
'@
}
$server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$server.Start()
$previous = $env:HEYMATE_MULLAMA_PORT
$oldFixture = $env:HEYMATE_TEST_WAV
$wav = Join-Path ([IO.Path]::GetTempPath()) ("heymate-" + [guid]::NewGuid() + ".wav")
$diagnostics = "$wav.log"
$app = $null
try {
    $env:HEYMATE_MULLAMA_PORT = $server.LocalEndpoint.Port
    if ($WithSpeech) {
        Add-Type -AssemblyName System.Speech
        $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
        try {
            $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
            $synth.SetOutputToWaveFile($wav, $format)
            $synth.Speak($Phrase)
        } finally { $synth.Dispose() }
        $env:HEYMATE_TEST_WAV = $wav
    }
    $app = Start-Process "$PSScriptRoot\..\..\target\debug\HeyMate.exe" -PassThru -RedirectStandardError $diagnostics
    if (!$app.WaitForInputIdle(10000)) { throw 'Window did not start' }
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    while (!$app.MainWindowHandle.ToInt64()) {
        if ($app.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Missing window' }
        Start-Sleep -Milliseconds 50
        $app.Refresh()
    }
    $window = [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    function Control($name) {
        $condition = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::AutomationIdProperty, $name)
        $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    while (!(Control Voice)) {
        if ($app.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Voice controls did not initialize' }
        Start-Sleep -Milliseconds 100
        $app.Refresh()
        if ($app.MainWindowHandle.ToInt64()) {
            $window = [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
        }
    }
    (Control Voice).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    if ($WithSpeech) {
        (Control Talk).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        $deadline = [DateTime]::UtcNow.AddSeconds(95)
        $lastStatus = ''
        while (($state = (Control Status).Current.Name) -notmatch 'Review what I heard') {
            if ($lastStatus -ne $state) { Write-Host $state; $lastStatus = $state }
            if ($state -match '^Voice:|^No speech|^Stopped' -or [DateTime]::UtcNow -gt $deadline) { throw $state }
            Start-Sleep -Milliseconds 100
        }
        $draft = (Control Input).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        if (($draft.Current.Value.Trim().TrimEnd('.!?') -replace 'Hey Mate','HeyMate') -ne $Phrase.Trim().TrimEnd('.!?')) {
            throw "Unexpected Whisper transcript: $($draft.Current.Value)"
        }
        if ($server.Pending()) { throw 'Voice sent before review' }
        "Passed offline transcription without sending speech: $($draft.Current.Value)"
    }
    foreach ($n in 1,2) {
        (Control Input).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue("Turn $n")
        $accept = $server.AcceptTcpClientAsync()
        (Control Send).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        if (!$accept.Wait(10000)) { throw (Control Status).Current.Name }
        $client = $accept.Result
        try {
            $client.ReceiveTimeout = 5000
            $stream = $client.GetStream()
            $reader = [IO.StreamReader]::new($stream)
            $size = 0
            while ($line = $reader.ReadLine()) {
                if ($line -match '^content-length: (\d+)') { $size = [int]$Matches[1] }
            }
            $buffer = [char[]]::new($size)
            $null = $reader.ReadBlock($buffer, 0, $size)
            $payload = (-join $buffer) | ConvertFrom-Json
            if ($payload.messages[-1].content -ne "Turn $n") { throw 'Wrong prompt' }
            if ($n -eq 2 -and $payload.messages[-2].content -ne 'Reply 1') { throw 'Lost conversation' }
            if (!$payload.stream) { throw 'Streaming disabled' }
            $contentType = 'application/json'
            $body = '{"choices":[{"message":{"role":"assistant","content":"Reply ' + $n + '"}}]}'
            if ($n -eq 1) {
                $contentType = 'text/event-stream'
                $body = 'data: {"choices":[{"delta":{"content":"Reply "}}]}' + "`n`n" +
                    'data: {"choices":[{"delta":{"content":"1"}}]}' + "`n`ndata: [DONE]`n`n"
            }
            $bytes = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: $contentType`r`nContent-Length: $($body.Length)`r`n`r`n$body")
            $stream.Write($bytes, 0, $bytes.Length)
        } finally { $client.Dispose() }
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        while ((Control Status).Current.Name -ne 'Ready') {
            if ([DateTime]::UtcNow -gt $deadline) { throw (Control Status).Current.Name }
            Start-Sleep -Milliseconds 50
        }
    }
    (Control Input).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue("Open Calculator")
    (Control Send).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $deadline = [DateTime]::UtcNow.AddSeconds(6)
    while (!(Control Approve) -or (Control Approve).Current.IsOffscreen) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Missing desktop approval' }
        Start-Sleep -Milliseconds 80
    }
    if ($server.Pending() -or (Control PlanText).Current.Name -notmatch 'Calculator') { throw 'Incorrect desktop plan' }
    (Control Reject).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $expanded = $window.Current.BoundingRectangle
    (Control Collapse).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        $compact = $window.Current.BoundingRectangle
        if ([DateTime]::UtcNow -gt $deadline) { throw "Compact mode failed: expanded $expanded compact $compact" }
        Start-Sleep -Milliseconds 100
    } until ($compact.Height -lt $expanded.Height -and [Math]::Abs($compact.Bottom - $expanded.Bottom) -le 2 -and [Math]::Abs($compact.Right - $expanded.Right) -le 2)
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    while (!(Control Expand)) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Missing compact launcher' }
        Start-Sleep -Milliseconds 80
    }
    (Control Expand).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    while (!(Control Options) -or $window.Current.BoundingRectangle.Height -lt $expanded.Height - 2) {
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Panel did not expand' }
        Start-Sleep -Milliseconds 80
    }
    (Control Options).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    $hideCondition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, 'Hide in tray')
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    $seenMenus = @{}
    $invoked = $false
    do {
        $hide = $null
        foreach ($handle in [HeyMateWindows]::Visible($app.Id)) {
            if ($handle -eq $app.MainWindowHandle) { continue }
            $menu = [Windows.Automation.AutomationElement]::FromHandle($handle)
            # Framework ToolStrip items expose Microsoft Active Accessibility on older Windows builds.
            if ($menu.Current.ClassName -like 'WindowsForms*' -and [HeyMateWindows]::InvokeMenu($handle, 'Hide in tray')) {
                $invoked = $true
                break
            }
            if (!$seenMenus.ContainsKey($handle)) {
                $seenMenus[$handle] = $menu.Current.ClassName + ': ' + (($menu.FindAll(
                    [Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition
                ) | ForEach-Object { $_.Current.Name }) -join ', ')
            }
            $hide = $menu.FindFirst([Windows.Automation.TreeScope]::Descendants, $hideCondition)
            if ($hide) { break }
        }
        if ([DateTime]::UtcNow -gt $deadline) { throw "Tray menu was not accessible. $($seenMenus.Values -join '; ')" }
        Start-Sleep -Milliseconds 50
    } until ($hide -or $invoked)
    if (!$invoked) { $hide.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    do {
        $app.Refresh()
        if ($app.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Hide to tray failed' }
        Start-Sleep -Milliseconds 50
    } while ($app.MainWindowHandle.ToInt64())
    $duplicate = Start-Process "$PSScriptRoot\..\..\target\debug\HeyMate.exe" -PassThru
    if (!$duplicate.WaitForExit(5000) -or $duplicate.ExitCode -ne 0 -or $app.HasExited) {
        if (!$duplicate.HasExited) { $null = $duplicate.CloseMainWindow() }
        throw 'Second launch did not reuse the first instance'
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    do {
        $app.Refresh()
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Could not restore from tray' }
        Start-Sleep -Milliseconds 50
    } until ($app.MainWindowHandle.ToInt64())
    $window = [Windows.Automation.AutomationElement]::FromHandle($app.MainWindowHandle)
    (Control Input).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue("Interrupt")
    $accept = $server.AcceptTcpClientAsync()
    (Control Send).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    if (!$accept.Wait(10000)) { throw 'Cancellation test did not reach server' }
    try {
        (Control Stop).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        $deadline = [DateTime]::UtcNow.AddSeconds(4)
        while ((Control Status).Current.Name -ne 'Stopped') {
            if ([DateTime]::UtcNow -gt $deadline) { throw 'Request was not interrupted' }
            Start-Sleep -Milliseconds 50
        }
    } finally { $accept.Result.Dispose() }
    'Passed conversation, corner positioning, tray hide/restore, single instance and interruption'
} finally {
    $env:HEYMATE_MULLAMA_PORT = $previous
    $env:HEYMATE_TEST_WAV = $oldFixture
    $server.Stop()
    if ($app -and !$app.HasExited) {
        $null = $app.CloseMainWindow()
        $null = $app.WaitForExit(5000)
    }
    if (Test-Path $wav) { Remove-Item -LiteralPath $wav }
    if (Test-Path $diagnostics) {
        Get-Content $diagnostics -TotalCount 8
        Remove-Item -LiteralPath $diagnostics
    }
}
