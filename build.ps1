param([ValidateSet('Feedback','Guided')][string]$Target='Feedback',[switch]$Release)
$ErrorActionPreference='Stop'
$package=if($Target -eq 'Guided'){'pulse-guided-review'}else{'pulse-review'}
$cargoArgs=@('build','--manifest-path',(Join-Path $PSScriptRoot 'Cargo.toml'),'-p',$package)
if($Release){$cargoArgs+='--release'}
& cargo @cargoArgs
if($LASTEXITCODE -ne 0){throw "$Target build failed"}
