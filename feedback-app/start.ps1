param([string]$Session='', [switch]$Paused, [switch]$Workspace)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
& (Join-Path $root 'build.ps1') -Target Feedback
$reviewArgs=@()
if($Session){$reviewArgs+=@('--session',$Session)}
if($Paused){$reviewArgs+='--paused'}
if($Workspace){$reviewArgs+='--workspace'}
& (Join-Path $root 'target/debug/pulse-review.exe') @reviewArgs
