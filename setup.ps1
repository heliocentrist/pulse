param([ValidateSet('Feedback','Guided')][string]$Target='Feedback')
$ErrorActionPreference='Stop'
$python=Join-Path $PSScriptRoot '.venv/Scripts/python.exe'
if(-not(Test-Path -LiteralPath $python)){
    & uv venv (Join-Path $PSScriptRoot '.venv') --python 3.12
    if($LASTEXITCODE -ne 0){throw 'Could not create the Python environment'}
}
& uv pip install --python $python -r (Join-Path $PSScriptRoot 'requirements-dev.txt')
if($LASTEXITCODE -ne 0){throw 'Could not install feedback dependencies'}
if($Target -eq 'Guided'){
    & uv pip install --python $python -r (Join-Path $PSScriptRoot 'prototypes/guided-review/requirements.txt')
    if($LASTEXITCODE -ne 0){throw 'Could not install guide dependencies'}
    & $python -m playwright install chromium
    if($LASTEXITCODE -ne 0){throw 'Could not install the review browser'}
}
& (Join-Path $PSScriptRoot 'build.ps1') -Target $Target
