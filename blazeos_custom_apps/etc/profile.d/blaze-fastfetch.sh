# BlazeOS interactive fastfetch selector
# Uses the animated SolarEvolution APNG logo via Kitty Graphics Protocol
# in Kitty, Ghostty, WezTerm, and Konsole, with crisp truecolor ANSI fallback.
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
                if [ -r /usr/share/blazeos/fastfetch/config.jsonc ]; then
                    command fastfetch --config /usr/share/blazeos/fastfetch/config.jsonc "$@"
                    return $?
                fi
            fi

            command fastfetch "$@"
        }
        ;;
esac
