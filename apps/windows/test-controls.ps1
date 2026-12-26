$ErrorActionPreference = 'Stop'
$framework = "$env:windir\Microsoft.NET\Framework64\v4.0.30319"
$metadata = Get-Item "${env:ProgramFiles(x86)}\Windows Kits\10\UnionMetadata\10.*\Windows.winmd" |
    Sort-Object { [version]$_.Directory.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
$dir = New-Item -ItemType Directory "$PSScriptRoot\..\..\target\debug" -Force
$exe = Join-Path $dir.FullName 'ControlTests.exe'
& "$framework\csc.exe" /nologo /codepage:65001 /target:exe /platform:x64 "/out:$exe" `
    "/lib:$framework\WPF" /r:PresentationFramework.dll,PresentationCore.dll,WindowsBase.dll,System.Xaml.dll,UIAutomationClient.dll,UIAutomationTypes.dll `
    "/r:$metadata" /r:System.Runtime.dll,System.Runtime.WindowsRuntime.dll,System.Windows.Forms.dll,System.Drawing.dll `
    /define:CONTROL_TEST /r:System.Security.dll,System.Web.Extensions.dll "$PSScriptRoot\Tasks.cs" "$PSScriptRoot\Memory.cs" `
    "$PSScriptRoot\Desktop.cs" "$PSScriptRoot\ControlTests.cs"
if ($LASTEXITCODE) { throw 'Control test build failed' }
& $exe
if ($LASTEXITCODE) { throw 'Control test failed' }
