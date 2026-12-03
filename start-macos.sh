#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
app="$PWD/.pulse/build/Pulse.app"
[[ -x "$app/Contents/MacOS/pulse-review" ]] || { echo 'Run bash setup-macos.sh first.' >&2; exit 1; }
[[ -x .venv/bin/python ]] || { echo 'Python workers are missing. Run bash setup-macos.sh.' >&2; exit 1; }
# LaunchServices uses the stable bundle identity; do not start a second capture process.
exec open -n "$app" --args "$@"
