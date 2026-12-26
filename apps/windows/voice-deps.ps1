param([string]$Root, [string]$Output)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression.FileSystem
function Asset($name, $url, $sha) {
    $path = "$Root\target\$name"
    if (!(Test-Path -LiteralPath $path)) {
        Invoke-WebRequest -UseBasicParsing $url -OutFile "$path.part"
        Move-Item "$path.part" $path -Force
    }
    if ((Get-FileHash -LiteralPath $path).Hash -ne $sha) { throw "Checksum mismatch: $name" }
    return $path
}
$whisper = Asset 'whisper.zip' 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip' 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b'
$weights = Asset 'ggml-base.en-q5_1.bin' 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin' '4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f'
$audio = Asset 'naudio.zip' 'https://api.nuget.org/v3-flatcontainer/naudio/1.10.0/naudio.1.10.0.nupkg' 'e4a80eed41dad794695f9c114432de4667d20bdfa80825aa94d159708cf29217'
$license = Asset 'naudio-license.txt' 'https://raw.githubusercontent.com/naudio/NAudio/v1.10.0/license.txt' '0027e744e6750bc02408b90c6909a7a33093477083d59a7e2660477e05307689'
$voice = "$Output\Voice"
$fast = Asset 'ggml-tiny.en-q5_1.bin' 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en-q5_1.bin' 'c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b'
New-Item -ItemType Directory -Force $voice | Out-Null
Copy-Item $license,$weights,$fast,"$PSScriptRoot\Whisper-LICENSE.txt" $voice -Force
foreach ($file in @($audio, $whisper)) {
    $archive = [IO.Compression.ZipFile]::OpenRead($file)
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.FullName -eq 'lib/net35/NAudio.dll') {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$Output\NAudio.dll", $true)
            } elseif ($entry.FullName -match '^Release/(whisper-cli\.exe|whisper\.dll|ggml[-a-z0-9]*\.dll)$') {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$voice\$($entry.Name)", $true)
            }
        }
    } finally { $archive.Dispose() }
}
if (!(Test-Path "$voice\whisper-cli.exe")) { throw 'Missing Whisper runtime' }
