# Render only the debug client's WPF surface, with sample inputs. No desktop capture.
$ErrorActionPreference = 'Stop'
$env:HEYMATE_SKIP_HISTORY = '1'
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
$out = New-Item -Force -ItemType Directory "$PSScriptRoot\..\..\docs\images"
$assembly = [Reflection.Assembly]::LoadFrom((Resolve-Path "$PSScriptRoot\..\..\target\debug\HeyMate.exe").Path)
$w = [Windows.Markup.XamlReader]::Load($assembly.GetManifestResourceStream('Main.xaml'))
$type = $assembly.GetType('HeyMate')
$flags = [Reflection.BindingFlags]'Instance,NonPublic'
$client = $type.GetConstructors($flags)[0].Invoke([object[]]@($w))
function Capture($name) {
    $w.UpdateLayout()
    $bitmap = [Windows.Media.Imaging.RenderTargetBitmap]::new(824,1080,192,192,[Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($w.Content)
    $encoder = [Windows.Media.Imaging.PngBitmapEncoder]::new()
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $file = [IO.File]::Create((Join-Path $out.FullName "$name.png"))
    try { $encoder.Save($file) } finally { $file.Dispose() }
}
try {
    $w.ShowActivated = $false
    $w.Topmost = $false
    $w.Show()
    Capture 'welcome'
    $command = 'Open Notepad and type Review the project notes and save it to desktop'
    $plan = $assembly.GetType('DesktopPlan').GetMethod('Parse').Invoke($null,@($command))
    $null = $type.GetMethod('Line',$flags).Invoke($client,@('You',$command))
    $type.GetMethod('Review',$flags).Invoke($client,@($plan))
    Capture 'approval'
} finally { $w.Close() }
