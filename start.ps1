param([string]$Session='', [switch]$Paused, [switch]$Workspace)
& (Join-Path $PSScriptRoot 'feedback-app/start.ps1') @PSBoundParameters
