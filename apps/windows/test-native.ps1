# Exercise speech and OCR with synthetic input; never open the microphone or clipboard.
param([switch]$WindowsDictation)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech, System.Drawing, System.Runtime.WindowsRuntime
if (!$WindowsDictation) {
    foreach ($phrase in 'Please open the window.', 'Welcome to HeyMate.') {
        & "$PSScriptRoot\smoke.ps1" -WithSpeech -Phrase $phrase
    }
}
$inaccurate = $false
if ($WindowsDictation) {
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
$audio = New-Object IO.MemoryStream
try {
    $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
    $voice.SetOutputToAudioStream($audio, $format)
    $voice.Speak('Please open the window.')
    $voice.SetOutputToNull()
    if ($audio.Length -lt 1000) { throw 'No speech audio produced' }
    $recognizer = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()[0]
    $engine = [System.Speech.Recognition.SpeechRecognitionEngine]::new($recognizer)
    try {
        $engine.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
        $audio.Position = 0
        $engine.SetInputToAudioStream($audio, $format)
        $result = $engine.Recognize()
        if (!$result.Text) { throw 'Windows could not transcribe the synthesized speech' }
        Write-Host "Speech loopback ($($recognizer.Culture.Name), confidence $($result.Confidence)): $($result.Text)"
        $inaccurate = $result.Text -notmatch 'open the window'
        if ($inaccurate) {
            Write-Warning ("Dictation lost the requested action. Alternatives: " + ($result.Alternates.Text -join '; '))
        }
    } finally { $engine.Dispose() }
} finally {
    $voice.Dispose()
    $audio.Dispose()
}
}

function Await-Operation($operation, [type]$resultType) {
    $method = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and
        $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    } | Select-Object -First 1
    $task = $method.MakeGenericMethod($resultType).Invoke($null, @($operation))
    if (!$task.Wait(15000)) { throw 'Native operation timed out' }
    $task.GetAwaiter().GetResult()
}

$file = Join-Path ([IO.Path]::GetTempPath()) ("heymate-ocr-" + [guid]::NewGuid() + ".png")
$canvas = [Drawing.Bitmap]::new(600,100)
$font = [Drawing.Font]::new('Segoe UI',32)
$graphics = [Drawing.Graphics]::FromImage($canvas)
try {
    $graphics.Clear([Drawing.Color]::White)
    $graphics.DrawString('Local preview 123', $font, [Drawing.Brushes]::Black, 20, 16)
    $canvas.Save($file, [Drawing.Imaging.ImageFormat]::Png)
    $storage = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
    $item = Await-Operation ($storage::GetFileFromPathAsync($file)) $storage
    $stream = Await-Operation ($item.OpenReadAsync()) ([Windows.Storage.Streams.IRandomAccessStreamWithContentType,Windows.Storage.Streams,ContentType=WindowsRuntime])
    $decoderType = [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
    $decoder = Await-Operation ($decoderType::CreateAsync($stream)) $decoderType
    $image = Await-Operation ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics.Imaging,ContentType=WindowsRuntime])
    $ocr = [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]::TryCreateFromUserProfileLanguages()
    $text = Await-Operation ($ocr.RecognizeAsync($image)) ([Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime])
    if ($text.Text -notmatch 'preview 123') { throw "Unexpected OCR: $($text.Text)" }
    Write-Host "Windows OCR: $($text.Text)"
} finally {
    if ($image) { $image.Dispose() }
    if ($stream) { $stream.Dispose() }
    $graphics.Dispose()
    $font.Dispose()
    $canvas.Dispose()
    if (Test-Path $file) { Remove-Item -LiteralPath $file }
}
if ($inaccurate) { throw 'Dictation lost the requested action' }
