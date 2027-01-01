# BlazeOS Annual New Year Tradition — Secret Terminal Easter Egg
# Typing "A New Universe Begins" or "Yeni Bir Evren Başlıyor" in an interactive
# terminal launches the 2027 BlazeOS New Year celebration preview.

case "$-" in
    *i*) ;;
    *) return 0 2>/dev/null || exit 0 ;;
esac

__blaze_ny_check_phrase() {
    local raw="$*"
    local norm
    norm="$(printf '%s' "$raw" | tr '[:upper:]' '[:lower:]' | sed -E 's/[.!?,]+$//; s/^[[:space:]]+//; s/[[:space:]]+$//; s/[[:space:]]+/ /g; s/İ/i/g; s/I/i/g; s/Ş/ş/g; s/Ğ/ğ/g; s/Ü/ü/g; s/Ö/ö/g; s/Ç/ç/g')"
    case "$norm" in
        "a new universe begins"|"yeni bir evren başlıyor"|"yeni bir evren basliyor")
            if command -v solar-shell >/dev/null 2>&1; then
                solar-shell new-year --preview --year 2027
                return $?
            fi
            ;;
    esac
    return 127
}

if [ -n "${BASH_VERSION:-}" ]; then
    if declare -F command_not_found_handle >/dev/null 2>&1 && ! declare -F __blaze_prev_cnf_handle >/dev/null 2>&1; then
        eval "$(declare -f command_not_found_handle | sed '1s/command_not_found_handle/__blaze_prev_cnf_handle/')"
    fi
    command_not_found_handle() {
        __blaze_ny_check_phrase "$@"
        local rc=$?
        if [ "$rc" -ne 127 ]; then
            return "$rc"
        fi
        if declare -F __blaze_prev_cnf_handle >/dev/null 2>&1; then
            __blaze_prev_cnf_handle "$@"
            return $?
        fi
        printf 'bash: %s: command not found\n' "$1" >&2
        return 127
    }
elif [ -n "${ZSH_VERSION:-}" ]; then
    if (( $+functions[command_not_found_handler] )) && ! (( $+functions[__blaze_prev_cnf_handler] )); then
        functions[__blaze_prev_cnf_handler]="${functions[command_not_found_handler]}"
    fi
    command_not_found_handler() {
        __blaze_ny_check_phrase "$@"
        local rc=$?
        if [ "$rc" -ne 127 ]; then
            return "$rc"
        fi
        if (( $+functions[__blaze_prev_cnf_handler] )); then
            __blaze_prev_cnf_handler "$@"
            return $?
        fi
        printf 'zsh: command not found: %s\n' "$1" >&2
        return 127
    }
fi
