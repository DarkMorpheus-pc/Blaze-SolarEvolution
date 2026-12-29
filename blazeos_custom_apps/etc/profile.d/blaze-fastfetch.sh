# shellcheck shell=bash
# BlazeOS interactive fastfetch selector
# - Kitty, Ghostty, WezTerm, Konsole: slow infinite foreground-wave animated ASCII APNG via kitty-icat
# - Other terminals (Ptyxis / GNOME Console / Alacritty / Tilix): clean static Kitty-proportioned
#   truecolor ASCII art (48x17 wide / 40x14 compact for 80x24) with zero animation flicker.
case "$-" in
    *i*)
        fastfetch() {
            local use_custom=0
            local arg
            for arg in "$@"; do
                case "$arg" in
                    -c|--config|--config=*|-l|--logo|--logo=*|--logo-type|--logo-type=*|-j|--json|--format|--format=*|-h|--help|-v|--version|--version-raw|--gen-config*|--list-*|--print-*)
                        use_custom=1
                        break
                        ;;
                esac
            done

            if [ "$use_custom" -eq 0 ] && [ -t 1 ] && [ -r /usr/share/blazeos/fastfetch/kitty-config.jsonc ]; then
                if command -v kitten >/dev/null 2>&1; then
                    case "${TERM:-}:${TERM_PROGRAM:-}:${KITTY_WINDOW_ID:+kitty}:${WEZTERM_EXECUTABLE:+wezterm}:${KONSOLE_VERSION:+konsole}" in
                        *xterm-kitty*|*:kitty:*|*:ghostty:*|*xterm-ghostty*|*:WezTerm:*|*:wezterm:*|*:konsole*)
                            command fastfetch --config /usr/share/blazeos/fastfetch/kitty-config.jsonc "$@" 2>/dev/null && return 0
                            ;;
                    esac
                fi
                local cols
                cols="$(tput cols 2>/dev/null || echo 80)"
                if [ "$cols" -lt 98 ] && [ -r /usr/share/blazeos/fastfetch/config-compact.jsonc ]; then
                    command fastfetch --config /usr/share/blazeos/fastfetch/config-compact.jsonc "$@"
                    return $?
                fi
                if [ -r /usr/share/blazeos/fastfetch/config.jsonc ]; then
                    command fastfetch --config /usr/share/blazeos/fastfetch/config.jsonc "$@"
                    return $?
                fi
            fi

            command fastfetch "$@"
        }
        ;;
esac
