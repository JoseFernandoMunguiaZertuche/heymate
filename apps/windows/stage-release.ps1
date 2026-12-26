$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$version = (Get-Content "$PSScriptRoot\VERSION" -Raw).Trim()
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid Windows version' }
$build = "$root\target\release"
$setup = "$build\HeyMateSetup.exe"
$digest = (Get-FileHash $setup -Algorithm SHA256).Hash
if ($digest -ne (Get-Content "$setup.sha256" -Raw).Trim()) { throw 'Setup checksum mismatch' }
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase("$build\HeyMate.msi",0)
$view = $db.OpenView('SELECT `Value` FROM `Property` WHERE `Property`=''ProductVersion''')
$view.Execute()
if ($view.Fetch().StringData(1) -ne $version) { throw 'MSI version mismatch' }
$dir = "$root\target\releases\HeyMate-$version-windows-x64"
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $setup,"$setup.sha256" $dir -Force
Copy-Item "$root\docs\releases\$version.md" "$dir\RELEASE.md" -Force
if ((Get-FileHash "$dir\HeyMateSetup.exe").Hash -ne $digest) { throw 'Staging failed' }
Write-Host "$dir SHA256 $digest"
