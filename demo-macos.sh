#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
folder="$PWD/.pulse/demo-macos-$(date +%s)"
mkdir -p "$folder"
cp examples/review-demo/{session.json,team.png,pricing.png} "$folder/"
case "${1:-report}" in
  report) bash start-macos.sh --session "$folder" --ui-preview --workspace --flow-preview ;;
  companion|drawing)
    .venv/bin/python - "$folder/session.json" <<'PY'
import json, sys
from pathlib import Path
path=Path(sys.argv[1]); session=json.loads(path.read_text())
session['ended_at_ms']=None; session['recording_started']=True
path.write_text(json.dumps(session,ensure_ascii=False),encoding='utf-8')
PY
    if [[ "$1" == drawing ]]; then
      bash start-macos.sh --session "$folder" --ui-preview --hold-benchmark --profile-draw "$folder/draw-profile.json" --profile-seconds 10
      printf 'Drawing trace will be written to %s/draw-profile.json when the preview exits.\n' "$folder"
    else
      bash start-macos.sh --session "$folder" --ui-preview --workspace
    fi ;;
  *) echo 'Usage: bash demo-macos.sh [report|companion|drawing]' >&2; exit 1 ;;
esac
