param([Parameter(Mandatory=$true)][ValidatePattern('^[a-p]{32}$')][string]$ExtensionId)
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot
$executable = Join-Path (Split-Path $project -Parent) 'target\debug\pulse-review.exe'
if (-not (Test-Path -LiteralPath $executable)) { throw 'Build the native POC first.' }
$manifest = Join-Path $project 'browser\native-host.json'
$json = @{name='com.pulse.review';description='Local Pulse review context';path=$executable;type='stdio';allowed_origins=@("chrome-extension://$ExtensionId/")} | ConvertTo-Json
[System.IO.File]::WriteAllText($manifest, $json, (New-Object System.Text.UTF8Encoding($false)))
foreach ($browser in @('Google\Chrome','Microsoft\Edge')) {
    $key = "HKCU:\Software\$browser\NativeMessagingHosts\com.pulse.review"
    New-Item -Path $key -Force | Out-Null
    Set-Item -LiteralPath $key -Value $manifest
}
Write-Output 'Local native host registered. Click the extension on a page to enable context for that tab.'
