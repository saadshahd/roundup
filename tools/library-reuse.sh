#!/usr/bin/env bash
set -euo pipefail
exec python3 "$(dirname "$0")/library-reuse.py" "${1:-.}"
