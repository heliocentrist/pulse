#!/bin/bash
# Developer setup: workers remain in this checkout; no credentials are copied.
set -euo pipefail
cd "$(dirname "$0")"
if [[ "$(uname -s)" != Darwin ]]; then echo 'Run this script on your Mac.' >&2; exit 1; fi
command -v uv >/dev/null || { echo 'Install uv, then rerun setup-macos.sh.' >&2; exit 1; }
command -v cargo >/dev/null || { echo 'Install Rust stable and Xcode command line tools first.' >&2; exit 1; }
uv venv .venv --python 3.12 --allow-existing
uv pip install --python .venv/bin/python -r requirements-dev.txt
bash scripts/build-macos-app.sh
printf '\nReady. Configure feedback-app/.env locally, then run bash start-macos.sh.\n'
printf 'For the generated report without recording: bash demo-macos.sh\n'
