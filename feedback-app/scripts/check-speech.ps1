$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$folder = Join-Path $PSScriptRoot '../../.pulse/review-poc-check'
New-Item -ItemType Directory -Force -Path $folder | Out-Null
$wavePath = Join-Path (Resolve-Path $folder) 'synthetic-speech.wav'
$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    $speaker.SetOutputToWaveFile($wavePath)
    $speaker.Speak('The invitation text is confusing. Maybe we should make the editor role clearer.')
} finally { $speaker.Dispose() }
$lines = & powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'speech.ps1') -WavePath $wavePath
$lines
$events = $lines | ForEach-Object { $_ | ConvertFrom-Json }
$speech = @($events | Where-Object { $_.type -eq 'speech' -and $_.text.Length -gt 10 })
if (-not $speech.Count) { throw 'Synthetic dictation produced no usable text' }
if (-not ($events | Where-Object { $_.type -eq 'speech_started' })) { throw 'No speech-start context event' }
if ($speech[0].started_at_ms -le 0 -or $speech[0].ended_at_ms -lt $speech[0].started_at_ms) { throw 'Invalid speech timing' }
