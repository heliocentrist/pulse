#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
cargo test -p pulse-review --locked
.venv/bin/python -m pytest feedback-app/tests evals/tests -q
