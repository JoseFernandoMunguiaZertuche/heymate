param([switch]$Release, [string]$SigningThumbprint)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot/../.."
function Sign-Artifact([string]$File) {
    if (!$SigningThumbprint) { return }
    $tool = Get-Item "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
    & $tool sign /sha1 $SigningThumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $File
    if ($LASTEXITCODE -or (Get-AuthenticodeSignature $File).Status -ne 'Valid') { throw "Signing failed: $File" }
}
$framework = "$env:windir\Microsoft.NET\Framework64\v4.0.30319"
$metadata = Get-Item "${env:ProgramFiles(x86)}\Windows Kits\10\UnionMetadata\10.*\Windows.winmd" |
    Sort-Object { [version]$_.Directory.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
$speech = (Add-Type -AssemblyName System.Speech -PassThru | Select-Object -First 1).Assembly.Location
$cargo = if (Get-Command cargo -ErrorAction SilentlyContinue) { 'cargo' } else { "$HOME\.cargo\bin\cargo.exe" }
$profileName = if ($Release) { 'release' } else { 'debug' }
$extra = @()
if ($Release) { $extra += '--release' }
$compilerOptions = @()
if (!$Release) { $compilerOptions += '/define:DEBUG' }
& $cargo build --locked --manifest-path "$root/Cargo.toml" --target-dir "$root/target" @extra
if ($LASTEXITCODE) { throw 'Core build failed' }
& "$PSScriptRoot\voice-deps.ps1" -Root "$root" -Output "$root\target\$profileName"
& "$framework\csc.exe" @compilerOptions /nologo /codepage:65001 /optimize+ /target:winexe /platform:x64 "/out:$root/target/$profileName/HeyMate.exe" `
    "/lib:$framework\WPF" /r:PresentationFramework.dll,PresentationCore.dll,WindowsBase.dll,System.Xaml.dll,System.Web.Extensions.dll,UIAutomationClient.dll,UIAutomationTypes.dll `
    "/r:$metadata" /r:System.Runtime.dll,System.Runtime.WindowsRuntime.dll,System.Net.Http.dll `
    /r:System.Windows.Forms.dll,System.Drawing.dll "/r:$root\target\$profileName\NAudio.dll" `
    /r:System.Security.dll "$PSScriptRoot\Tasks.cs" "$PSScriptRoot\Memory.cs" `
    "/r:$speech" "/resource:$PSScriptRoot\Main.xaml,Main.xaml" "$PSScriptRoot\HeyMate.cs" "$PSScriptRoot\LocalRuntime.cs" "$PSScriptRoot\Whisper.cs" "$PSScriptRoot\Desktop.cs" "$PSScriptRoot\Actions.cs"
if ($LASTEXITCODE) { throw 'Windows build failed' }
Write-Host "Built $root\target\$profileName\HeyMate.exe"
if ($Release) {
    $ProgressPreference = 'SilentlyContinue'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    function Expand-Dependency($archive) {
        # Extract into a new folder so stale binaries cannot enter the installer.
        $folder = Join-Path "$root\target" ("dependency-" + [guid]::NewGuid().ToString('N'))
        [IO.Compression.ZipFile]::ExtractToDirectory($archive, $folder)
        return $folder
    }
    $cpuDir = $gpuDir = $wix = $null
    try {
    $zip = "$root\target\mullama.zip"
    $name = 'mullama-0.5.1-x86_64-pc-windows-msvc'
    if (!(Test-Path $zip)) {
        Invoke-WebRequest -UseBasicParsing "https://github.com/local-llm-net/mullama/releases/download/v0.5.1/$name.zip" -OutFile $zip
    }
    if ((Get-FileHash $zip).Hash -ne 'c5ee1c4a252bb3452e7e68507327a7929fbeb5cc54c28bf19ddd7b9d8803a3bd') {
        throw "Invalid Mullama archive: $zip"
    }
    $cpuDir = Expand-Dependency $zip
    $runtime = "$cpuDir\$name"
    $gpuZip = "$root\target\vulkan.zip"
    $gpuName = "$name-vulkan"
    if (!(Test-Path $gpuZip)) {
        Invoke-WebRequest -UseBasicParsing "https://github.com/local-llm-net/mullama/releases/download/v0.5.1/$gpuName.zip" -OutFile $gpuZip
    }
    if ((Get-FileHash $gpuZip).Hash -ne '8760b46f062ed20c050ea5d1661b40b7ff43149b94b6adace7908853a73c8491') {
        throw "Invalid Mullama Vulkan archive: $gpuZip"
    }
    $gpuDir = Expand-Dependency $gpuZip
    $out = "$root\target\release"
    $wixZip = "$root\target\wix.zip"
    if (!(Test-Path $wixZip)) {
        Invoke-WebRequest -UseBasicParsing 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' -OutFile $wixZip
    }
    if ((Get-FileHash $wixZip).Hash -ne '6AC824E1642D6F7277D0ED7EA09411A508F6116BA6FAE0AA5F2C7DAA2FF43D31') {
        throw 'WiX archive checksum mismatch'
    }
    $wix = Expand-Dependency $wixZip
    $version = (Get-Content "$PSScriptRoot\VERSION" -Raw).Trim()
    Sign-Artifact "$out\HeyMate.exe"
    Sign-Artifact "$out\heymate-core.exe"
    & "$wix\candle.exe" -nologo -arch x64 "-dVersion=$version" "-dOutput=$out" "-dCpu=$runtime" `
        "-dGpu=$gpuDir\$gpuName" -out "$out\HeyMate.wixobj" "$PSScriptRoot\HeyMate.wxs"
    if ($LASTEXITCODE) { throw 'WiX compile failed' }
    & "$wix\light.exe" -nologo -out "$out\HeyMate.msi" "$out\HeyMate.wixobj"
    if ($LASTEXITCODE) { throw 'MSI build failed' }
    Sign-Artifact "$out\HeyMate.msi"
    & "$framework\csc.exe" /nologo /target:exe /platform:x64 /optimize+ "/out:$out\HeyMateSetup.exe" `
        "/r:$metadata" /r:System.Runtime.dll,System.Runtime.WindowsRuntime.dll,System.Net.Http.dll,System.Web.Extensions.dll "/r:$speech" `
        "/resource:$out\HeyMate.msi,HeyMate.msi" `
        "$PSScriptRoot\Setup.cs" "$PSScriptRoot\LocalRuntime.cs"
    if ($LASTEXITCODE) { throw 'Setup build failed' }
    Sign-Artifact "$out\HeyMateSetup.exe"
    (Get-FileHash "$out\HeyMateSetup.exe").Hash | Set-Content -Encoding ascii "$out\HeyMateSetup.exe.sha256"
    Write-Host "Built $out\HeyMateSetup.exe"
    } finally {
        foreach ($folder in @($cpuDir,$gpuDir,$wix)) {
            if ($folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
        }
    }
}
