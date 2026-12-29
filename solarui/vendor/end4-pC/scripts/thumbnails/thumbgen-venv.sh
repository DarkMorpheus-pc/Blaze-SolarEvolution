#!/usr/bin/env bash
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
_venv="${ILLOGICAL_IMPULSE_VIRTUAL_ENV:-${XDG_STATE_HOME:-$HOME/.local/state}/quickshell/.venv}"
_venv="${_venv/#\~/$HOME}"
_activated=0
if [ -f "$_venv/bin/activate" ]; then
    # shellcheck disable=SC1091
    source "$_venv/bin/activate" && _activated=1
fi
GIO_USE_VFS=local "$SCRIPT_DIR/thumbgen.py" "$@"
THUMBGEN_EXIT_CODE=$?
if [ "$_activated" -eq 1 ] && command -v deactivate >/dev/null 2>&1; then
    deactivate
fi

exit $THUMBGEN_EXIT_CODE
