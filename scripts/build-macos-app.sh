#!/bin/bash
# Build a stable local .app identity. This is not a distributable/notarized release.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]] || { echo 'A Mac is required to build Pulse.app.' >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=15.0
if [[ -z "${PULSE_PREBUILT_BINARY:-}" ]]; then cargo build -p pulse-review --locked; fi
app="$PWD/.pulse/build/Pulse.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${PULSE_PREBUILT_BINARY:-target/debug/pulse-review}" "$app/Contents/MacOS/pulse-review"
chmod +x "$app/Contents/MacOS/pulse-review"
python3 - "$PWD" "$app" <<'PY'
import json, plistlib, sys
from pathlib import Path
root, app = map(Path, sys.argv[1:])
info = dict(CFBundleIdentifier='local.pulse.feedback', CFBundleName='Pulse',
            CFBundleDisplayName='Pulse', CFBundleExecutable='pulse-review',
            CFBundlePackageType='APPL', CFBundleShortVersionString='0.1.0',
            CFBundleVersion='1', LSMinimumSystemVersion='15.0', NSHighResolutionCapable=True,
            NSMicrophoneUsageDescription='Listen to your narration during a review you start.',
            NSScreenCaptureUsageDescription='Capture the window or screen you select to ground your feedback.')
(app/'Contents/Info.plist').write_bytes(plistlib.dumps(info))
(app/'Contents/Resources/pulse-runtime.json').write_text(json.dumps({'project':str(root.resolve())}), encoding='utf-8')
PY
# Ad-hoc signing is sufficient for local developer tests; no account or private key.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
