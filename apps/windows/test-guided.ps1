# Run after build.ps1 and test-controls.ps1 on an interactive desktop.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$env:HEYMATE_SKIP_HISTORY = '1'
$env:HEYMATE_MULLAMA_PORT = '1'
$dir = "$PSScriptRoot\..\..\target\debug"
$title = 'HeyMateFixture' + [guid]::NewGuid().ToString('N')
function Wait-Window($process) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $process.Refresh()
        if ($process.HasExited -or [DateTime]::UtcNow -gt $deadline) { throw 'Test window unavailable' }
        Start-Sleep -Milliseconds 80
    } until ($process.MainWindowHandle.ToInt64())
    [Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
}
function Control($name) {
    $window.FindFirst(4,[Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::AutomationIdProperty,$name))
}
function Click($name) {
    (Control $name).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Wait-Review($step) {
    $deadline = [DateTime]::UtcNow.AddSeconds(18)
    do {
        Start-Sleep -Milliseconds 100
        $plan = (Control PlanText).Current.Name
        if ([DateTime]::UtcNow -gt $deadline) { throw "Missing step $step. Status: $((Control Status).Current.Name)" }
    } until ($plan -and $plan.Contains($step))
    if (!$plan.Contains("Window: $title")) { throw 'Unexpected target; no approval given' }
    $fixtureWindow.SetFocus()
    Click Approve
}
$app = $fixture = $null
try {
    $app = Start-Process "$dir\HeyMate.exe" -PassThru
    $window = Wait-Window $app
    (Control Voice).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    $fixture = Start-Process "$dir\ControlTests.exe" -ArgumentList $title -PassThru
    $fixtureWindow = Wait-Window $fixture
    $fixtureWindow.SetFocus()
    $inputBox = (Control Input).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $inputBox.SetValue('Help me show details then choose Daily then open Options in this window')
    Click Send
    Wait-Review 'Inspect controls'
    Wait-Review '1. check: Show details'
    Wait-Review '1. select: Daily'
    Wait-Review '1. expand: Options'
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ((Control Status).Current.Name -notlike 'No more requested steps*') {
        if ([DateTime]::UtcNow -gt $deadline) { throw (Control Status).Current.Name }
        Start-Sleep -Milliseconds 100
    }
    Write-Host 'Three guided steps approved and verified'
    $fixtureWindow.SetFocus()
    $inputBox.SetValue('Run task uncheck Show details then collapse Options in this window')
    Click Send
    Wait-Review 'Inspect controls to prepare a sequence'
    Wait-Review '2. collapse: Options'
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    while ((Control Status).Current.Name -ne 'Sequence verified.') {
        if ([DateTime]::UtcNow -gt $deadline) { throw (Control Status).Current.Name }
        Start-Sleep -Milliseconds 100
    }
    Write-Host 'Two automatic state changes verified after sequence approval'
    $fixtureWindow.SetFocus()
    $inputBox.SetValue('Watch this window')
    Click Send
    Wait-Review 'Watch visible window'
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 150
        $seen = $window.FindAll(4,[Windows.Automation.Condition]::TrueCondition) |
            Where-Object { $_.Current.Name -like '*Local preview 123*' }
        if ([DateTime]::UtcNow -gt $deadline) { throw "Live OCR failed: $((Control Status).Current.Name)" }
    } until ($seen)
    Click Stop
    Write-Host 'Live OCR read the disposable window'
} finally {
    foreach ($proc in @($fixture,$app)) {
        if ($proc -and !$proc.HasExited) {
            $null = $proc.CloseMainWindow()
            if (!$proc.WaitForExit(3000)) { $proc.Kill() }
        }
    }
}
