#!/usr/bin/env bash
# BlazeOS non-Kitty terminal animated ASCII art fastfetch player.
# Can be sourced from /etc/profile.d/blaze-fastfetch.sh (so fastfetch sees the
# real parent terminal such as ptyxis/alacritty/tilix) or executed standalone.
# Adapts automatically between full 52x23 wide ASCII art (cols >= 106, lines >= 28)
# and crisp 36x17 compact ASCII art (default 80x24 Ptyxis/Uç Birim) with linewrap
# disabled so lines never wrap and the slow foreground wave sweeps cleanly in place.

_blaze_play_ascii_fastfetch() {
    local cols lines cfg frames_dir hero_ans min_cols min_logo_rows out rc total_lines
    cols="$(tput cols 2>/dev/null || echo 80)"
    lines="$(tput lines 2>/dev/null || echo 24)"

    if [ "$cols" -ge 106 ] && [ "$lines" -ge 28 ]; then
        cfg="/usr/share/blazeos/fastfetch/config.jsonc"
        frames_dir="/usr/share/blazeos/fastfetch/ascii-frames"
        hero_ans="/usr/share/blazeos/fastfetch/logo.ans"
        min_cols=106
        min_logo_rows=23
    else
        cfg="/usr/share/blazeos/fastfetch/config-compact.jsonc"
        frames_dir="/usr/share/blazeos/fastfetch/ascii-frames-compact"
        hero_ans="/usr/share/blazeos/fastfetch/logo-compact.ans"
        min_cols=76
        min_logo_rows=17
    fi

    if [ ! -r "$cfg" ]; then
        cfg="/usr/share/blazeos/fastfetch/config.jsonc"
    fi

    out="$(command fastfetch --config "$cfg" --pipe false "$@" 2>/dev/null)"
    rc=$?
    # Disable terminal auto-wrap while printing so long CPU/GPU strings never wrap into row 2
    printf '\033[?7l%s\n\033[?7h' "$out"

    if [ "$rc" -ne 0 ] || [ ! -t 1 ] || [ ! -t 0 ] || [ ! -d "$frames_dir" ]; then
        return "$rc"
    fi

    total_lines="$(printf '%s\n' "$out" | wc -l)"
    if [ "$cols" -lt "$min_cols" ] || [ "$lines" -lt $((total_lines + 1)) ] || [ "$total_lines" -lt "$min_logo_rows" ]; then
        return 0
    fi

    local prev_int prev_term
    prev_int="$(trap -p INT)"
    prev_term="$(trap -p TERM)"

    _blaze_ascii_draw_frame() {
        local file="$1"
        local line
        # Restore bottom cursor -> jump up exact fastfetch height -> step down 1 for logo top padding
        printf '\0338\033[%dA\033[1B' "$total_lines"
        while IFS= read -r line; do
            printf '\r\033[1C%s\033[0m\033[1B' "$line"
        done < "$file"
    }

    _blaze_ascii_restore() {
        printf '\0338\033[0m\033[?7h\033[?25h'
    }

    trap '_blaze_ascii_restore; return 130' INT TERM
    printf '\0337\033[?7l\033[?25l'

    local skipped=0 f _key
    for f in "$frames_dir"/frame-*.ans; do
        [ -r "$f" ] || continue
        _blaze_ascii_draw_frame "$f"
        # Slow calm 115ms pace; any keypress immediately finishes onto the crisp Hero frame
        if IFS= read -r -s -n 1 -t 0.115 _key 2>/dev/null; then
            skipped=1
            break
        fi
    done

    if [ "$skipped" -eq 1 ] && [ -r "$hero_ans" ]; then
        _blaze_ascii_draw_frame "$hero_ans"
    fi

    _blaze_ascii_restore
    if [ -n "$prev_int" ]; then eval "$prev_int"; else trap - INT; fi
    if [ -n "$prev_term" ]; then eval "$prev_term"; else trap - TERM; fi
    return 0
}

# Execute directly if run as a standalone script rather than sourced
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    _blaze_play_ascii_fastfetch "$@"
    exit $?
fi
