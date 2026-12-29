# shellcheck shell=sh
if [ -z "${NOCTALIA_ASSETS_DIR:-}" ] && [ -d /usr/share/solarui/noctalia-assets ]; then
    export NOCTALIA_ASSETS_DIR=/usr/share/solarui/noctalia-assets
fi
