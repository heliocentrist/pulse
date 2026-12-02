param([string]$Session='', [switch]$Paused, [switch]$Workspace, [string]$Handover='')
$ErrorActionPreference='Stop'
$root=Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
& (Join-Path $root 'build.ps1') -Target Guided
$reviewArgs=@()
if($Session){$reviewArgs+=@('--session',$Session)}
if($Handover){$reviewArgs+=@('--handover',$Handover)}
if($Paused){$reviewArgs+='--paused'}
if($Workspace){$reviewArgs+='--workspace'}
& (Join-Path $root 'target/debug/pulse-guided-review.exe') @reviewArgs
