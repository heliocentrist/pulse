param([ValidateSet('Feedback','Guided','Evals','Experiments')][string]$Target='Feedback')
$ErrorActionPreference='Stop'
$python=Join-Path $PSScriptRoot '.venv/Scripts/python.exe'
if(-not(Test-Path -LiteralPath $python)){throw 'Run setup.ps1 first.'}
Push-Location $PSScriptRoot
try {
    if($Target -eq 'Evals'){
        & $python -m pytest evals/tests -q
        if($LASTEXITCODE -ne 0){throw 'Evaluation harness checks failed'}
    } elseif($Target -eq 'Experiments'){
        if(-not(Test-Path archive/experiments/tests)){throw 'Private historical harnesses are not in the public snapshot. Use -Target Evals for the public evaluation lab.'}
        & $python -m pytest -c archive/experiments/pytest.ini archive/experiments/tests -q
        if($LASTEXITCODE -ne 0){throw 'Experiment checks failed'}
    } else {
        $package=if($Target -eq 'Guided'){'pulse-guided-review'}else{'pulse-review'}
        $tests=if($Target -eq 'Guided'){'prototypes/guided-review/tests'}else{'feedback-app/tests'}
        & cargo test -p $package
        if($LASTEXITCODE -ne 0){throw "$Target native checks failed"}
        & $python -m pytest $tests -q
        if($LASTEXITCODE -ne 0){throw "$Target Python checks failed"}
    }
} finally {Pop-Location}
