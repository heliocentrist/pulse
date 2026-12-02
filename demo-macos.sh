#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
folder="$PWD/.pulse/demo-macos-$(date +%s)"
mkdir -p "$folder"
cp examples/review-demo/{session.json,team.png,pricing.png} "$folder/"
# Generated, completed review only. UI preview never records or invokes models.
bash start-macos.sh --session "$folder" --ui-preview --workspace --flow-preview
