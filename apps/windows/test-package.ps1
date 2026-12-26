# For clean Windows CI runners only. Keep existing installations untouched.
$ErrorActionPreference = 'Stop'
$package = (Resolve-Path "$PSScriptRoot\..\..\target\release\HeyMate.msi").Path
$dir = "$env:LOCALAPPDATA\Programs\HeyMate"
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'HeyMate.lnk'
if ((Test-Path $dir) -or (Test-Path $link) -or (Test-Path 'HKCU:\Software\HeyMate')) {
    throw 'Run this packaging test on a clean Windows user profile.'
}
function Run-Msi($arguments) {
    $process = Start-Process "$env:windir\System32\msiexec.exe" -ArgumentList "$arguments /qn /norestart" -Wait -PassThru
    if ($process.ExitCode) { throw "Windows Installer returned $($process.ExitCode)" }
}
try {
    Run-Msi "/i `"$package`" ADDLOCAL=Main,GPU"
    foreach ($name in 'HeyMate.exe','heymate-core.exe','mullama.exe','mullama-vulkan.exe','Mullama-LICENSE.txt','NAudio.dll','Voice\whisper-cli.exe','Voice\ggml-base.en-q5_1.bin','Voice\ggml-tiny.en-q5_1.bin') {
        if (!(Test-Path "$dir\$name")) { throw "Missing $name" }
    }
    if (!(Test-Path $link)) { throw 'Missing Start menu shortcut' }
    Remove-Item -LiteralPath "$dir\heymate-core.exe"
    Run-Msi "/fa `"$package`""
    if (!(Test-Path "$dir\heymate-core.exe")) { throw 'MSI repair failed' }
} finally {
    if (Test-Path 'HKCU:\Software\HeyMate') { Run-Msi "/x `"$package`"" }
}
if ((Test-Path $dir) -or (Test-Path $link)) { throw 'MSI removal incomplete' }
