#!/bin/bash
# Build a stable local .app identity. This is not a distributable/notarized release.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]] || { echo 'A Mac is required to build Pulse.app.' >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=15.0
profile=debug
for arg in "$@"; do
  case "$arg" in
    --release) profile=release ;;
    *) echo "Usage: bash scripts/build-macos-app.sh [--release]" >&2; exit 1 ;;
  esac
done
if [[ -z "${PULSE_PREBUILT_BINARY:-}" ]]; then
  if [[ "$profile" == release ]]; then
    cargo build -p pulse-review --locked --release
  else
    cargo build -p pulse-review --locked
  fi
fi
app="$PWD/.pulse/build/Pulse.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${PULSE_PREBUILT_BINARY:-target/$profile/pulse-review}" "$app/Contents/MacOS/pulse-review"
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
# Default ad-hoc signing requires no Apple Developer account. Set PULSE_CODESIGN_IDENTITY
# to a local Keychain code-signing certificate if you want macOS TCC permissions to survive rebuilds.
codesign --force --sign "${PULSE_CODESIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
