$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$wavePath = Join-Path ([IO.Path]::GetTempPath()) ('pulse-object-speech-' + [guid]::NewGuid().ToString('N') + '.wav')
$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    $speaker.SetOutputToWaveFile($wavePath)
    $speaker.Speak('Explain what the editor role means before I send the invitation.')
} finally { $speaker.Dispose() }
$lines = & powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'speech.ps1') -WavePath $wavePath
$events = @($lines | ForEach-Object { $_ | ConvertFrom-Json })
$levels = @($events | Where-Object { $_.type -eq 'audio_level' })
$speech = @($events | Where-Object { $_.type -eq 'speech' -and $_.text.Length -gt 10 })
if (-not $speech.Count) { throw 'Synthetic dictation produced no usable text' }
# This SAPI file input does not emit microphone-level events.
if ($speech[0].started_at_ms -le 0 -or $speech[0].ended_at_ms -lt $speech[0].started_at_ms) { throw 'Invalid speech timing' }
@{ speechEvents = $speech.Count; audioLevelEvents = $levels.Count; peak = ($levels | Measure-Object -Property level -Maximum).Maximum; microphoneUsed = $false } | ConvertTo-Json -Compress
