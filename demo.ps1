param([ValidateSet('Report','Companion')][string]$View='Report')
$ErrorActionPreference='Stop'
& (Join-Path $PSScriptRoot 'build.ps1')
if($LASTEXITCODE -ne 0){throw 'Build failed'}
$source=Join-Path $PSScriptRoot 'examples/review-demo'
$folder=Join-Path $PSScriptRoot ('.pulse/demo-'+$View.ToLower()+'-'+[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item -LiteralPath (Join-Path $source 'session.json'),(Join-Path $source 'team.png'),(Join-Path $source 'pricing.png') -Destination $folder
if($View -eq 'Companion'){
    $path=Join-Path $folder 'session.json'
    $session=Get-Content -LiteralPath $path -Raw -Encoding utf8 | ConvertFrom-Json
    $session.ended_at_ms=$null
    $session.recording_started=$true
    $session.notes[0].answer=''
    $session.notes[0].resolved=$false
    [System.IO.File]::WriteAllText($path,($session | ConvertTo-Json -Depth 40),[System.Text.UTF8Encoding]::new($false))
}
$reviewArgs=@('--session',$folder,'--ui-preview','--workspace')
if($View -eq 'Report'){$reviewArgs+='--flow-preview'}
& (Join-Path $PSScriptRoot 'target/debug/pulse-review.exe') @reviewArgs
