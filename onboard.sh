#!/usr/bin/env bash
# Interactive first-run configuration. The installer uses --if-missing on upgrades.
set -euo pipefail

config_dir="${XDG_CONFIG_HOME:-$HOME/.config}/bezel"
config_file="$config_dir/config.toml"
desktop_explicit=0
if_missing=0
declarative=0
color_mode=auto
plain_mode=0
animation=1
ui_frontend=0
ui_active=0
ui_saved_stty=
ui_fd=0
generated=
editing_existing=0
brave_tabs=
brave_helper=
brave_status=

detect_desktop() {
    local session="${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-}}"
    session="${session,,}"
    case "$session" in
        *hyprland*) echo hyprland ;;
        *niri*) echo niri ;;
        *sway*) echo sway ;;
        *kde*|*plasma*) echo plasma ;;
        *gnome*) echo gnome ;;
        *)
            if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then echo hyprland
            elif [ -n "${NIRI_SOCKET:-}" ]; then echo niri
            elif [ -n "${SWAYSOCK:-}" ]; then echo sway
            else echo generic; fi
            ;;
    esac
}

desktop="$(detect_desktop)"
if [ -f /etc/os-release ]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    if [ "${ID:-}" = nixos ]; then declarative=1; fi
fi

while [ "$#" -gt 0 ]; do
    case "$1" in
        --config)
            [ "$#" -ge 2 ] && [ -n "$2" ] || { echo "--config needs a path" >&2; exit 2; }
            config_file="$2"; config_dir="$(dirname -- "$config_file")"; shift 2 ;;
        --desktop)
            [ "$#" -ge 2 ] || { echo "--desktop needs a value" >&2; exit 2; }
            desktop="$2"; desktop_explicit=1; shift 2 ;;
        --nixos) declarative=1; shift ;;
        --toml) declarative=0; shift ;;
        --color) color_mode=always; shift ;;
        --no-color) color_mode=never; shift ;;
        --plain) plain_mode=1; shift ;;
        --no-animation) animation=0; shift ;;
        --if-missing) if_missing=1; shift ;;
        *) echo "Unknown option: $1" >&2; exit 2 ;;
    esac
done

case "$desktop" in
    hyprland|niri|sway|plasma|gnome|generic) ;;
    *) echo "Unsupported desktop: $desktop" >&2; exit 2 ;;
esac

if [ "$if_missing" -eq 1 ] && [ "$declarative" -eq 0 ] && { [ -e "$config_file" ] || [ -L "$config_file" ]; }; then
    echo "Existing config kept at $config_file"
    exit 0
fi

input_source="none"
if [ -t 0 ]; then
    input_source="stdin"
elif { : </dev/tty; } 2>/dev/null; then
    input_source="tty"
fi

ui_accent='' ui_soft='' ui_halo='' ui_faint='' ui_reset=''
if [ "$color_mode" = always ] || { [ "$color_mode" = auto ] && [ -t 2 ] && [ -z "${NO_COLOR:-}" ]; }; then
    ui_accent=$'\033[38;2;199;139;95m'
    ui_soft=$'\033[38;2;183;175;166m'
    ui_halo=$'\033[38;2;98;75;59m'
    ui_faint=$'\033[38;2;65;55;47m'
    ui_reset=$'\033[0m'
fi

ask() {
    local prompt="$1"
    if [ "$ui_frontend" -eq 1 ]; then panel_input "$prompt"; return; fi
    printf '%s' "$prompt" >&2
    case "$input_source" in
        stdin) IFS= read -r answer || answer="" ;;
        tty) IFS= read -r answer </dev/tty || answer="" ;;
        none) answer=""; printf '\n' >&2 ;;
    esac
}

show_welcome() {
printf '%b' "$ui_soft" >&2
cat >&2 <<'ART'

░▒▓███████▓▒░░▒▓████████▓▒░▒▓████████▓▒░▒▓████████▓▒░▒▓█▓▒░
░▒▓█▓▒░░▒▓█▓▒░▒▓█▓▒░             ░▒▓█▓▒░▒▓█▓▒░      ░▒▓█▓▒░
░▒▓█▓▒░░▒▓█▓▒░▒▓█▓▒░           ░▒▓██▓▒░░▒▓█▓▒░      ░▒▓█▓▒░
░▒▓███████▓▒░░▒▓██████▓▒░    ░▒▓██▓▒░  ░▒▓██████▓▒░ ░▒▓█▓▒░
░▒▓█▓▒░░▒▓█▓▒░▒▓█▓▒░       ░▒▓██▓▒░    ░▒▓█▓▒░      ░▒▓█▓▒░
░▒▓█▓▒░░▒▓█▓▒░▒▓█▓▒░      ░▒▓█▓▒░      ░▒▓█▓▒░      ░▒▓█▓▒░
░▒▓███████▓▒░░▒▓████████▓▒░▒▓████████▓▒░▒▓████████▓▒░▒▓████████▓▒░
ART
printf '%b\n' "$ui_reset" >&2
printf '%bWELCOME TO BEZEL.%b\n' "$ui_accent" "$ui_reset" >&2
printf 'FOUR EDGES. YOUR RULES. ZERO WASTED MOTION.\n' >&2
printf 'A small control surface. Made yours.\n' >&2

}

desktop_name() {
    case "$1" in
        hyprland) echo Hyprland ;; niri) echo Niri ;; sway) echo Sway ;;
        plasma) echo 'KDE Plasma' ;; gnome) echo GNOME ;; generic) echo 'Other Wayland desktop' ;;
    esac
}


declare -A extra_commands=()

pick_command() {
    local candidate
    for candidate in "$@"; do
        if command -v "${candidate%% *}" >/dev/null 2>&1; then
            printf '%s\n' "$candidate"
            return
        fi
    done
}

configure_desktop() {
workspace_prev=""; workspace_next=""; move_prev=""; move_next=""; toggle_magic=""
extra_commands=()
local direction id=20 launcher picker
case "$desktop" in
    hyprland)
        workspace_prev="hyprctl dispatch 'hl.dsp.focus({ workspace = \"e-1\" })'"
        workspace_next="hyprctl dispatch 'hl.dsp.focus({ workspace = \"e+1\" })'"
        move_prev="hyprctl dispatch 'hl.dsp.window.move({ workspace = \"e-1\", follow = true })'"
        move_next="hyprctl dispatch 'hl.dsp.window.move({ workspace = \"e+1\", follow = true })'"
        toggle_magic="hyprctl dispatch 'hl.dsp.workspace.toggle_special(\"magic\")'"
        extra_commands[17]="hyprctl dispatch 'hl.dsp.window.close()'"
        extra_commands[18]="hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = \"fullscreen\", action = \"toggle\" })'"
        extra_commands[19]="hyprctl dispatch 'hl.dsp.window.float({ action = \"toggle\" })'"
        for direction in left right up down; do
            extra_commands[$id]="hyprctl dispatch 'hl.dsp.focus({ direction = \"$direction\" })'"
            id=$((id+1))
        done ;;
    niri)
        workspace_prev='niri msg action focus-workspace-up'
        workspace_next='niri msg action focus-workspace-down'
        move_prev='niri msg action move-window-to-workspace-up'
        move_next='niri msg action move-window-to-workspace-down'
        extra_commands[17]='niri msg action close-window'
        extra_commands[18]='niri msg action fullscreen-window'
        extra_commands[19]='niri msg action toggle-window-floating'
        extra_commands[20]='niri msg action focus-column-left'
        extra_commands[21]='niri msg action focus-column-right'
        extra_commands[22]='niri msg action focus-window-up'
        extra_commands[23]='niri msg action focus-window-down' ;;
    sway)
        workspace_prev='swaymsg workspace prev'
        workspace_next='swaymsg workspace next'
        move_prev='swaymsg move container to workspace prev'
        move_next='swaymsg move container to workspace next'
        extra_commands[17]='swaymsg kill'
        extra_commands[18]='swaymsg fullscreen toggle'
        extra_commands[19]='swaymsg floating toggle'
        for direction in left right up down; do
            extra_commands[$id]="swaymsg focus $direction"
            id=$((id+1))
        done ;;
esac
launcher="$(pick_command fuzzel 'wofi --show drun' 'rofi -show drun')"
extra_commands[24]="$launcher"
extra_commands[25]="$(pick_command foot kitty alacritty 'wezterm start' konsole gnome-terminal xterm)"
case "$desktop" in
    plasma|gnome) extra_commands[26]="$(pick_command 'loginctl lock-session')" ;;
    *) extra_commands[26]="$(pick_command hyprlock swaylock 'loginctl lock-session')" ;;
esac
if [ "$desktop" = niri ]; then
    extra_commands[27]='niri msg action screenshot'
    extra_commands[28]='niri msg action screenshot-screen'
elif [[ "$desktop" = hyprland || "$desktop" = sway || "$desktop" = generic ]] &&
    command -v grim >/dev/null 2>&1 && command -v wl-copy >/dev/null 2>&1; then
    extra_commands[28]='grim - | wl-copy --type image/png'
    if command -v slurp >/dev/null 2>&1; then
        # Expanded when the gesture runs.
        # shellcheck disable=SC2016
        extra_commands[27]='region=$(slurp) && [ -n "$region" ] && grim -g "$region" - | wl-copy --type image/png'
    fi
fi
picker="$(pick_command 'fuzzel --dmenu' 'wofi --dmenu' 'rofi -dmenu')"
if [ -n "$picker" ] && command -v cliphist >/dev/null 2>&1 && command -v wl-copy >/dev/null 2>&1; then
    extra_commands[29]="entry=\$(cliphist list | $picker) && [ -n \"\$entry\" ] && printf '%s\\n' \"\$entry\" | cliphist decode | wl-copy"
fi
extra_commands[30]="$(pick_command 'swaync-client --toggle-dnd' 'dunstctl set-paused toggle')"
}
configure_desktop

declare -A bindings=(
    [left.up]=1 [left.down]=2 [left.tap]=3
    [right.up]=4 [right.down]=5
    [bottom.left]=8 [bottom.right]=7 [bottom.tap]=6
    [bottom.up]=10 [bottom.down]=9
)
if [ -n "$workspace_prev" ]; then
    bindings[top.left]=12
    bindings[top.right]=13
fi
if [ -n "$toggle_magic" ]; then bindings[top.tap]=16; fi

action_name() {
    case "$1" in
        0) echo 'Unused' ;; 1) echo 'Volume up' ;; 2) echo 'Volume down' ;;
        3) echo 'Mute speakers' ;; 4) echo 'Brightness up' ;;
        5) echo 'Brightness down' ;; 6) echo 'Play / pause' ;;
        7) echo 'Next track' ;; 8) echo 'Previous track' ;;
        9) echo 'Seek forward 10s' ;; 10) echo 'Seek backward 10s' ;;
        11) echo 'Mute microphone' ;; 12) echo 'Previous workspace' ;;
        13) echo 'Next workspace' ;; 14) echo 'Move window to previous workspace' ;;
        15) echo 'Move window to next workspace' ;;
        16) echo 'Toggle magic workspace' ;;
        17) echo 'Close focused window' ;; 18) echo 'Toggle fullscreen' ;;
        19) echo 'Toggle floating' ;; 20) echo 'Focus window left' ;;
        21) echo 'Focus window right' ;; 22) echo 'Focus window up' ;;
        23) echo 'Focus window down' ;; 24) echo 'Open application launcher' ;;
        25) echo 'Open terminal' ;; 26) echo 'Lock screen' ;;
        27) echo 'Screenshot selected region' ;; 28) echo 'Screenshot entire screen' ;;
        29) echo 'Open clipboard history' ;; 30) echo 'Toggle Do Not Disturb' ;;
        32) echo 'All monitors brightness up (+10%)' ;;
        33) echo 'All monitors brightness down (-10%)' ;;
        34) echo 'Focused monitor brightness up (+10%)' ;;
        35) echo 'Focused monitor brightness down (-10%)' ;;
        36) echo 'External monitors brightness up (+10%)' ;;
        37) echo 'External monitors brightness down (-10%)' ;;
        38) echo 'Internal display brightness up (+10%)' ;;
        39) echo 'Internal display brightness down (-10%)' ;;
        40) echo 'Sync all monitors to same brightness' ;;
    esac
}

action_brightness() {
    case "$1" in
        32) printf 'all\tdelta\t+10%%' ;;
        33) printf 'all\tdelta\t-10%%' ;;
        34) if context_swipes_available; then printf 'focused\tdelta\t+10%%'; fi ;;
        35) if context_swipes_available; then printf 'focused\tdelta\t-10%%'; fi ;;
        36) printf 'external\tdelta\t+10%%' ;;
        37) printf 'external\tdelta\t-10%%' ;;
        38) printf 'internal\tdelta\t+10%%' ;;
        39) printf 'internal\tdelta\t-10%%' ;;
        40) printf 'all\tsync\ttrue' ;;
    esac
}

action_available() {
    [ -n "$(action_command "$1")" ] || [ -n "$(action_brightness "$1")" ]
}

brightness_summary() {
    local target kind value
    IFS=$'\t' read -r target kind value <<< "$1"
    if [ "$kind" = set ]; then
        printf 'Brightness %s = %s' "$target" "$value"
    elif [ "$kind" = sync ]; then
        if [ "$value" = true ]; then
            printf 'Sync brightness (%s)' "$target"
        else
            printf 'Sync brightness (%s -> %s)' "$target" "$value"
        fi
    else
        printf 'Brightness %s %s' "$target" "$value"
    fi
}

action_command() {
    case "$1" in
        1) echo 'wpctl set-volume @DEFAULT_SINK@ 5%+' ;;
        2) echo 'wpctl set-volume @DEFAULT_SINK@ 5%-' ;;
        3) echo 'wpctl set-mute @DEFAULT_SINK@ toggle' ;;
        4) echo 'brightnessctl set 10%+' ;;
        5) echo 'brightnessctl set 10%-' ;;
        6) echo 'playerctl play-pause' ;;
        7) echo 'playerctl next' ;;
        8) echo 'playerctl previous' ;;
        9) echo 'playerctl position 10+' ;;
        10) echo 'playerctl position 10-' ;;
        11) echo 'wpctl set-mute @DEFAULT_SOURCE@ toggle' ;;
        12) echo "$workspace_prev" ;; 13) echo "$workspace_next" ;;
        14) echo "$move_prev" ;; 15) echo "$move_next" ;;
        16) echo "$toggle_magic" ;;
        17|18|19|2[0-9]|30) echo "${extra_commands[$1]:-}" ;;
    esac
}

draw_trackpad() {
    local thin='────────────────────────────'
    local bold='━━━━━━━━━━━━━━━━━━━━━━━━━━━━'
    local haze='┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈'
    local empty='                            '
    local left_arrow='  ←                         '
    local right_arrow='                         →  '
    local top_arrow='             ↑              '
    local bottom_arrow='             ↓              '
    local row
    printf '\n  %b%02d / %s EDGE%b\n' "$ui_accent" "$step" "${1^^}" "$ui_reset" >&2
    case "$1" in
        top)
            printf '         %b%s%b\n' "$ui_halo" "$haze" "$ui_reset" >&2
            printf '        %b╭%s╮%b\n' "$ui_accent" "$bold" "$ui_reset" >&2 ;;
        *) printf '        ╭%s╮\n' "$thin" >&2 ;;
    esac
    for ((row = 0; row < 7; row++)); do
        case "$1" in
            left)
                printf '      %b┆%b%b┊%b%b┃%b' "$ui_faint" "$ui_reset" "$ui_halo" "$ui_reset" "$ui_accent" "$ui_reset" >&2
                if [ "$row" -eq 3 ]; then
                    printf '%b%s%b' "$ui_accent" "$left_arrow" "$ui_reset" >&2
                else
                    printf '%s' "$empty" >&2
                fi
                printf '│\n' >&2 ;;
            right)
                printf '        │' >&2
                if [ "$row" -eq 3 ]; then
                    printf '%b%s%b' "$ui_accent" "$right_arrow" "$ui_reset" >&2
                else
                    printf '%s' "$empty" >&2
                fi
                printf '%b┃%b%b┊%b%b┆%b\n' "$ui_accent" "$ui_reset" "$ui_halo" "$ui_reset" "$ui_faint" "$ui_reset" >&2 ;;
            top)
                if [ "$row" -eq 0 ]; then
                    printf '        │%b%s%b│\n' "$ui_accent" "$top_arrow" "$ui_reset" >&2
                else
                    printf '        │%s│\n' "$empty" >&2
                fi ;;
            bottom)
                if [ "$row" -eq 6 ]; then
                    printf '        │%b%s%b│\n' "$ui_accent" "$bottom_arrow" "$ui_reset" >&2
                else
                    printf '        │%s│\n' "$empty" >&2
                fi ;;
        esac
    done
    case "$1" in
        bottom)
            printf '        %b╰%s╯%b\n' "$ui_accent" "$bold" "$ui_reset" >&2
            printf '         %b%s%b\n' "$ui_halo" "$haze" "$ui_reset" >&2 ;;
        *) printf '        ╰%s╯\n' "$thin" >&2 ;;
    esac
}

show_actions() {
    local id
    printf '\nPick what a gesture does:\n  0) Leave unused\n' >&2
    for id in {1..30} {32..40}; do
        if action_available "$id"; then
            printf ' %2d) %s\n' "$id" "$(action_name "$id")" >&2
        fi
    done
}

# Advanced bindings override the quick setup's single-finger entries.
declare -A advanced_commands=() advanced_brightness=() advanced_tuning=()
declare -A recognition=( [join_ms]=80 [swipe_distance]=0.05 [tap_distance]=0.02 [tap_ms]=200 [double_tap_ms]=300 [hold_ms]=500 [step_distance]=0.03 )
recognition_keys=(join_ms swipe_distance tap_distance tap_ms double_tap_ms hold_ms step_distance)
gesture_names=(tap double_tap hold swipe_up swipe_down swipe_left swipe_right swipe_up_left swipe_up_right swipe_down_left swipe_down_right slide_up slide_down slide_left slide_right)

# Python's TOML parser handles quoted keys, escapes, and multiline commands.
existing_config() {
    python3 - "$config_file" "$@" <<'PYTHON'
import datetime
import json
from pathlib import Path
import sys
try:
    import tomllib
except ImportError:
    print("Editing an existing config requires Python 3.11 or newer.", file=sys.stderr)
    sys.exit(1)

try:
    source = tomllib.loads(Path(sys.argv[1]).read_text())
    if len(sys.argv) == 2:
        edges = {"left", "right", "top", "bottom"}
        supported_gestures = {"tap", "double_tap", "hold", "swipe_up", "swipe_down",
                    "swipe_left", "swipe_right", "swipe_up_left", "swipe_up_right",
                    "swipe_down_left", "swipe_down_right", "slide_up", "slide_down",
                    "slide_left", "slide_right"}
        def record(kind, key, value):
            value = str(value)
            if "\0" in value:
                raise ValueError("NUL characters cannot be edited")
            sys.stdout.buffer.write((kind + "\0" + key + "\0" + value + "\0").encode())

        def brightness_spec(entry):
            target = entry.get("target", "all")
            present = [k for k in ("delta", "set", "sync") if k in entry]
            if len(present) != 1:
                raise ValueError("Unsupported brightness binding")
            kind = present[0]
            val = entry[kind]
            if kind == "sync" and isinstance(val, bool):
                if not val:
                    raise ValueError("Unsupported brightness binding")
                return f"{target}\tsync\ttrue"
            return f"{target}\t{kind}\t{val}"

        for edge, gestures in source.get("gestures", {}).items():
            if edge not in edges:
                raise ValueError(f"Unknown edge: {edge}")
            for direction, action in gestures.items():
                if direction not in {"up", "down", "left", "right", "tap"}:
                    raise ValueError("Unsupported legacy gesture")
                gesture = "tap" if direction == "tap" else "swipe_" + direction
                if action.get("action") == "command":
                    record("command", f"{edge}.1.{gesture}", action["cmd"])
                elif action.get("action") == "brightness":
                    record("brightness", f"{edge}.1.{gesture}", brightness_spec(action))
                else:
                    raise ValueError("Unsupported legacy gesture")
        for binding in source.get("bindings", []):
            if (binding["zone"] not in edges or binding["fingers"] not in range(1, 5)
                    or binding["gesture"] not in supported_gestures):
                raise ValueError("Unsupported binding")
            key = f"{binding['zone']}.{binding['fingers']}.{binding['gesture']}"
            if binding.get("action") == "command":
                record("command", key, binding["cmd"])
            elif binding.get("action") == "brightness":
                record("brightness", key, brightness_spec(binding))
            else:
                raise ValueError("Unsupported binding")
            for setting in ("join_ms", "swipe_distance", "tap_distance", "tap_ms",
                            "double_tap_ms", "hold_ms", "step_distance"):
                if setting in binding:
                    record("tuning", key + "." + setting, binding[setting])
        for key, value in source.get("recognition", {}).items():
            record("recognition", key, value)
    else:
        target = Path(sys.argv[2])
        updated = tomllib.loads(target.read_text())
        for key in ("gestures", "bindings", "recognition"):
            source.pop(key, None)
            if key in updated:
                source[key] = updated[key]

        brave_tabs = sys.argv[3]
        if brave_tabs:
            app_id = "brave-browser"
            apps = source.get("apps", {})
            profile = apps.get(app_id, {})
            def binding_key(binding):
                return (binding["zone"], binding["fingers"], binding["gesture"])
            existing = {binding_key(binding): binding for binding in profile.get("bindings", [])}
            gestures = [("bottom", 1, "swipe_left"), ("bottom", 1, "swipe_right")]
            previous = {key: existing.pop(key, {}) for key in gestures}
            if brave_tabs == "enable":
                for binding in updated["apps"][app_id]["bindings"]:
                    key = binding_key(binding)
                    existing[key] = {**previous[key], **binding}
            if existing:
                profile["bindings"] = list(existing.values())
                apps[app_id] = profile
            else:
                apps.pop(app_id, None)
            if apps:
                source["apps"] = apps
            else:
                source.pop("apps", None)

        def scalar(value):
            if isinstance(value, (datetime.date, datetime.time)):
                return value.isoformat()
            if isinstance(value, list):
                return "[" + ", ".join(scalar(v) for v in value) + "]"
            if isinstance(value, dict):
                return "{ " + ", ".join(json.dumps(k) + " = " + scalar(v) for k, v in value.items()) + " }"
            if isinstance(value, float):
                return str(value)
            return json.dumps(value, ensure_ascii=False)

        lines = []
        def table(values, path=()):
            for key, value in values.items():
                if not isinstance(value, dict):
                    lines.append(json.dumps(key) + " = " + scalar(value))
            for key, value in values.items():
                if isinstance(value, dict):
                    child = path + (key,)
                    lines.append("\n[" + ".".join(json.dumps(k) for k in child) + "]")
                    table(value, child)
        table(source)
        text = "\n".join(lines) + "\n"
        tomllib.loads(text)
        target.write_text(text)
except (OSError, ValueError, KeyError, TypeError) as error:
    print(f"Cannot edit existing config: {error}", file=sys.stderr)
    sys.exit(1)
PYTHON
}

load_existing() {
    [ "$declarative" -eq 0 ] && [ -f "$config_file" ] || return 0
    local loaded kind key value
    loaded="$(mktemp)"
    if ! existing_config > "$loaded"; then rm -f -- "$loaded"; exit 1; fi
    bindings=()
    while IFS= read -r -d '' kind && IFS= read -r -d '' key && IFS= read -r -d '' value; do
        case "$kind" in
            command) advanced_commands[$key]="$value"; unset 'advanced_brightness[$key]' ;;
            brightness) advanced_brightness[$key]="$value"; advanced_commands[$key]="$(brightness_summary "$value")" ;;
            tuning) advanced_tuning[$key]="$value" ;;
            recognition) recognition[$key]="$value" ;;
        esac
    done < "$loaded"
    rm -f -- "$loaded"
    editing_existing=1
}

choose() {
    local prompt="$1"; shift
    local choices=("$@") i
    for i in "${!choices[@]}"; do printf ' %2d) %s\n' "$((i + 1))" "${choices[$i]}" >&2; done
    while :; do
        ask "$prompt [Enter = 1]: "
        answer="${answer:-1}"
        if [[ "$answer" =~ ^[1-9][0-9]?$ ]] && (( answer <= ${#choices[@]} )); then
            answer="${choices[$((answer - 1))]}"; return
        fi
        echo 'Choose a number from the menu.' >&2
    done
}

read_setting() {
    local name="$1" current="$2" optional="$3"
    while :; do
        ask "$name [$current; Enter keeps${optional:+; d = default}]: " || return 1
        [ -n "$answer" ] || return 0
        if [ -n "$optional" ] && [ "$answer" = d ]; then return 0; fi
        if [[ "$name" = *_ms ]]; then
            if [[ "$answer" =~ ^[1-9][0-9]{0,4}$ ]] && (( answer <= 10000 )); then
                if [ "$name" = join_ms ]; then
                    if (( answer > 1000 || answer > recognition[tap_ms] || answer > recognition[hold_ms] )); then
                        setting_error 'Join must be <= 1000 ms and <= tap/hold times.'; continue
                    fi
                    local setting conflict=0
                    for setting in "${!advanced_tuning[@]}"; do
                        if [[ "$setting" = *.tap_ms || "$setting" = *.hold_ms ]] && (( answer > advanced_tuning[$setting] )); then conflict=1; fi
                    done
                    if [ "$conflict" -eq 1 ]; then setting_error 'Join time exceeds a binding tap/hold override.'; continue; fi
                elif [[ "$name" = tap_ms || "$name" = hold_ms ]] && (( answer < recognition[join_ms] )); then
                    setting_error 'Time must be at least join_ms.'; continue
                fi
                return
            fi
        elif [[ "$answer" =~ ^(0\.[0-9]+|1(\.0+)?)$ ]] && awk -v value="$answer" 'BEGIN { exit !(value >= 0.001 && value <= 1) }'; then return
        fi
        setting_error 'Use 1-10000 ms, or distance 0.001-1.'
    done
}

remove_advanced_binding() {
    unset 'advanced_commands[$key]'
    unset 'advanced_brightness[$key]'
    for setting in "${recognition_keys[@]}"; do unset 'advanced_tuning[$key.$setting]'; done
    if [ "$fingers" = 1 ]; then
        case "$gesture" in
            tap|swipe_up|swipe_down|swipe_left|swipe_right) unset 'bindings[$advanced_edge.${gesture#swipe_}]' ;;
        esac
    fi
}


escape_command() {
    local value="$1" format="$2"
    value="${value//\\/\\\\}"; value="${value//\"/\\\"}"
    value="${value//$'\n'/\\n}"; value="${value//$'\b'/\\b}"; value="${value//$'\f'/\\f}"
    value="${value//$'\t'/\\t}"; value="${value//$'\r'/\\r}"
    if [ "$format" = nix ]; then value="${value//\$\{/\\\$\{}"; fi
    printf '%s' "$value"
}

emit_advanced() {
    local format="$1" key edge fingers gesture setting cmd target kind val
    if [ "$format" = nix ]; then printf '  recognition = {\n'; else printf '\n[recognition]\n'; fi
    for setting in "${recognition_keys[@]}"; do
        if [ "$format" = nix ]; then printf '    %s = %s;\n' "$setting" "${recognition[$setting]}"
        else printf '%s = %s\n' "$setting" "${recognition[$setting]}"; fi
    done
    if [ "$format" = nix ]; then printf '  };\n  bindings = [\n'; fi
    for key in "${!advanced_commands[@]}"; do
        IFS=. read -r edge fingers gesture <<< "$key"
        if [ -n "${advanced_brightness[$key]:-}" ]; then
            IFS=$'\t' read -r target kind val <<< "${advanced_brightness[$key]}"
            target="$(escape_command "$target" "$format")"
            if [ "$kind" = sync ] && [ "$val" = true ]; then
                if [ "$format" = nix ]; then
                    printf '    { zone = "%s"; fingers = %s; gesture = "%s"; action = "brightness"; target = "%s"; sync = true;\n' "$edge" "$fingers" "$gesture" "$target"
                else
                    printf '\n[[bindings]]\nzone = "%s"\nfingers = %s\ngesture = "%s"\naction = "brightness"\ntarget = "%s"\nsync = true\n' "$edge" "$fingers" "$gesture" "$target"
                fi
            else
                val="$(escape_command "$val" "$format")"
                if [ "$format" = nix ]; then
                    printf '    { zone = "%s"; fingers = %s; gesture = "%s"; action = "brightness"; target = "%s"; %s = "%s";\n' "$edge" "$fingers" "$gesture" "$target" "$kind" "$val"
                else
                    printf '\n[[bindings]]\nzone = "%s"\nfingers = %s\ngesture = "%s"\naction = "brightness"\ntarget = "%s"\n%s = "%s"\n' "$edge" "$fingers" "$gesture" "$target" "$kind" "$val"
                fi
            fi
        else
            cmd="$(escape_command "${advanced_commands[$key]}" "$format")"
            if [ "$format" = nix ]; then
                printf '    { zone = "%s"; fingers = %s; gesture = "%s"; action = "command"; cmd = "%s";\n' "$edge" "$fingers" "$gesture" "$cmd"
            else
                printf '\n[[bindings]]\nzone = "%s"\nfingers = %s\ngesture = "%s"\naction = "command"\ncmd = "%s"\n' "$edge" "$fingers" "$gesture" "$cmd"
            fi
        fi
        for setting in "${recognition_keys[@]}"; do
            if [ -n "${advanced_tuning[$key.$setting]:-}" ]; then
                if [ "$format" = nix ]; then printf '      %s = %s;\n' "$setting" "${advanced_tuning[$key.$setting]}"
                else printf '%s = %s\n' "$setting" "${advanced_tuning[$key.$setting]}"; fi
            fi
        done
        if [ "$format" = nix ]; then printf '    }\n'; fi
    done
    if [ "$format" = nix ]; then printf '  ];\n'; fi
}


emit_bindings() {
    local format="$1" edge direction key id cmd spec target kind val
    for edge in left right top bottom; do
        for direction in up down left right tap; do
            key="$edge.$direction"
            id="${bindings[$key]:-0}"
            [ "$id" -ne 0 ] || continue
            spec="$(action_brightness "$id")"
            if [ -n "$spec" ]; then
                IFS=$'\t' read -r target kind val <<< "$spec"
                target="$(escape_command "$target" "$format")"
                if [ "$kind" = sync ] && [ "$val" = true ]; then
                    if [ "$format" = nix ]; then
                        printf '    %s.%s = { action = "brightness"; target = "%s"; sync = true; };\n' "$edge" "$direction" "$target"
                    else
                        printf '\n[gestures.%s.%s]\naction = "brightness"\ntarget = "%s"\nsync = true\n' "$edge" "$direction" "$target"
                    fi
                else
                    val="$(escape_command "$val" "$format")"
                    if [ "$format" = nix ]; then
                        printf '    %s.%s = { action = "brightness"; target = "%s"; %s = "%s"; };\n' "$edge" "$direction" "$target" "$kind" "$val"
                    else
                        printf '\n[gestures.%s.%s]\naction = "brightness"\ntarget = "%s"\n%s = "%s"\n' "$edge" "$direction" "$target" "$kind" "$val"
                    fi
                fi
                continue
            fi
            cmd="$(action_command "$id")"
            cmd="${cmd//\\/\\\\}"
            cmd="${cmd//\"/\\\"}"
            if [ "$format" = nix ]; then
                printf '    %s.%s = { action = "command"; cmd = "%s"; };\n' "$edge" "$direction" "$cmd"
            else
                printf '\n[gestures.%s.%s]\naction = "command"\ncmd = "%s"\n' "$edge" "$direction" "$cmd"
            fi
        done
    done
}

context_swipes_available() {
    [[ "$desktop" = niri || "$desktop" = hyprland ]]
}

context_swipes_menu() {
    local helper choice
    if [ "$ui_frontend" -eq 1 ]; then
        menu_labels=('Keep current settings' 'Enable Brave tab switching' 'Remove Brave tab swipes')
        menu_values=(keep enable remove)
        panel_menu 'Context Swipes / Brave' context_swipes || return 0
        choice="$answer"
    else
        while :; do
            ask 'Context Swipes / Brave  1) Enable tab switching  2) Remove tab swipes  [Enter keeps]: '
            case "$answer" in
                '') return 0 ;;
                1) choice=enable; break ;;
                2) choice=remove; break ;;
                *) echo 'Choose 1, 2, or press Enter.' >&2 ;;
            esac
        done
    fi

    case "$choice" in
        enable)
            if [ "$declarative" -eq 1 ]; then
                brave_helper=wtype
            else
                helper="$(type -P wtype || true)"
                if [ -z "$helper" ] && [ -x "$HOME/.local/bin/wtype" ]; then helper="$HOME/.local/bin/wtype"; fi
                if [ -z "$helper" ]; then
                    if [ "$ui_frontend" -eq 1 ]; then brave_status='Install wtype to enable Brave tab switching.'
                    else echo 'Install wtype to enable Brave tab switching.' >&2; fi
                    return 0
                fi
                if [[ "$helper" != /* ]]; then helper="$PWD/$helper"; fi
                brave_helper="'${helper//\'/\'\\\'\'}'"
            fi
            brave_tabs=enable
            brave_status='Brave tabs assigned to bottom-edge left and right swipes.' ;;
        remove)
            brave_tabs=remove
            brave_status='Brave tab swipes removed.' ;;
    esac
}

emit_context_swipes() {
    [ "$brave_tabs" = enable ] || return 0
    local format="$1" direction key cmd
    if [ "$format" = nix ]; then printf '  apps."brave-browser".bindings = [\n'; fi
    for direction in left right; do
        key=Page_Up
        if [ "$direction" = right ]; then key=Page_Down; fi
        cmd="$(escape_command "$brave_helper -M ctrl -P $key -p $key -m ctrl" "$format")"
        if [ "$format" = nix ]; then
            printf '    { zone = "bottom"; fingers = 1; gesture = "swipe_%s"; action = "command"; cmd = "%s"; }\n' "$direction" "$cmd"
        else
            printf '\n[[apps."brave-browser".bindings]]\nzone = "bottom"\nfingers = 1\ngesture = "swipe_%s"\naction = "command"\ncmd = "%s"\n' "$direction" "$cmd"
        fi
    done
    if [ "$format" = nix ]; then printf '  ];\n'; fi
}

setting_error() {
    if [ "$ui_frontend" -eq 1 ]; then ui_notice="$1"; else printf '%s\n' "$1" >&2; fi
}

plain_wizard() {
    show_welcome
if [ "$desktop_explicit" -eq 0 ] && [ "$editing_existing" -eq 0 ]; then
    printf '\nSession detected: %s\n' "$(desktop_name "$desktop")" >&2
    printf '  1) Hyprland   2) Niri   3) Sway\n' >&2
    printf '  4) KDE Plasma 5) GNOME  6) Other Wayland\n' >&2
    printf '  7) NixOS\n' >&2
    while :; do
        ask "Pick your desktop [Enter = $(desktop_name "$desktop")]: "
        case "$answer" in
            '') break ;; 1) desktop=hyprland; break ;; 2) desktop=niri; break ;;
            3) desktop=sway; break ;; 4) desktop=plasma; break ;;
            5) desktop=gnome; break ;; 6) desktop=generic; break ;;
            7)
                declarative=1
                printf 'NixOS selected. Now choose your desktop (1-6), or press Enter for %s.\n' "$(desktop_name "$desktop")" >&2
                ;;
            *) echo 'Choose 1-7, or press Enter.' >&2 ;;
        esac
    done
fi

    configure_desktop
    set_desktop_defaults
step=0
if [ "$editing_existing" -eq 0 ]; then
for edge in left right top bottom; do
    step=$((step + 1))
    draw_trackpad "$edge"
    printf 'Suggested bindings:\n' >&2
    for direction in up down left right tap; do
        key="$edge.$direction"
        printf '  %-6s → %s\n' "$direction" "$(action_name "${bindings[$key]:-0}")" >&2
    done
    if [ "$input_source" = none ]; then continue; fi
    while :; do
        ask '1) Keep suggested  2) Customize  3) Clear edge  [Enter = 1]: '
        case "$answer" in
            ''|1) break ;;
            2)
                show_actions
                for direction in up down left right tap; do
                    key="$edge.$direction"
                    current="${bindings[$key]:-0}"
                    while :; do
                        ask "$edge / $direction [$(action_name "$current"); Enter keeps]: "
                        if [ -z "$answer" ]; then break; fi
                        if [[ "$answer" =~ ^([0-9]|[12][0-9]|3[02-9]|40)$ ]] && {
                            [ "$answer" = 0 ] || action_available "$answer";
                        }; then
                            if [ "$answer" -eq 0 ]; then unset 'bindings[$key]';
                            else bindings[$key]="$answer"; fi
                            break
                        fi
                        echo 'Choose a number from the action menu.' >&2
                    done
                done
                break ;;
            3)
                for direction in up down left right tap; do
                    key="$edge.$direction"
                    unset 'bindings[$key]'
                done
                break ;;
            *) echo 'Choose 1, 2, or 3.' >&2 ;;
        esac
    done
done
fi

if [ "$input_source" != none ]; then
    while :; do
        printf '\nAdvanced bindings (override quick setup):\n' >&2
        for key in "${!advanced_commands[@]}"; do printf '  %s → %s\n' "$key" "${advanced_commands[$key]}" >&2; done
        printf '1) Add/edit binding  2) Delete binding  3) Shared sensitivity  4) Finish' >&2
        if context_swipes_available; then printf '  5) Context Swipes' >&2; fi
        ask ' [Enter = 4]: '
        case "${answer:-4}" in
            1|2)
                operation="$answer"
                choose 'Edge' left right top bottom; advanced_edge="$answer"
                choose 'Fingers' 1 2 3 4; fingers="$answer"
                choose 'Gesture' "${gesture_names[@]}"; gesture="$answer"
                key="$advanced_edge.$fingers.$gesture"
                if [ "$operation" = 2 ]; then
                    remove_advanced_binding
                    continue
                fi
                show_actions
                echo ' 31) Custom shell command' >&2
                while :; do
                    ask 'Action [Enter keeps existing, or leaves unused]: '
                    if [ -z "$answer" ]; then break; fi
                    if [ "$answer" = 31 ]; then
                        ask 'Shell command: '
                        if [[ "$answer" =~ [^[:space:]] ]]; then unset 'advanced_brightness[$key]'; advanced_commands[$key]="$answer"; break; fi
                    elif [ "$answer" = 0 ]; then remove_advanced_binding; break
                    elif [[ "$answer" =~ ^([1-9]|[12][0-9]|3[02-9]|40)$ ]]; then
                        spec="$(action_brightness "$answer")"
                        if [ -n "$spec" ]; then
                            advanced_brightness[$key]="$spec"
                            advanced_commands[$key]="$(brightness_summary "$spec")"
                            break
                        fi
                        cmd="$(action_command "$answer")"
                        if [ -n "$cmd" ]; then unset 'advanced_brightness[$key]'; advanced_commands[$key]="$cmd"; break; fi
                    fi
                    echo 'Choose an available action or enter a nonempty custom command.' >&2
                done
                [ -n "${advanced_commands[$key]:-}" ] || continue
                case "$gesture" in
                    tap) tuning_keys=(tap_distance tap_ms) ;;
                    double_tap) tuning_keys=(tap_distance tap_ms double_tap_ms) ;;
                    hold) tuning_keys=(tap_distance hold_ms) ;;
                    slide_*) tuning_keys=(step_distance) ;;
                    swipe_*) tuning_keys=(swipe_distance) ;;
                esac
                for setting in "${tuning_keys[@]}"; do
                    read_setting "$setting" "${advanced_tuning[$key.$setting]:-${recognition[$setting]}}" optional
                    case "$answer" in '') ;; d) unset 'advanced_tuning[$key.$setting]' ;; *) advanced_tuning[$key.$setting]="$answer" ;; esac
                done ;;
            3)
                for setting in "${recognition_keys[@]}"; do
                    read_setting "$setting" "${recognition[$setting]}" ''
                    if [ -n "$answer" ]; then recognition[$setting]="$answer"; fi
                done ;;
            4|'') break ;;
            5) if context_swipes_available; then context_swipes_menu; else echo 'Context Swipes require Niri or Hyprland.' >&2; fi ;;
            *) echo 'Choose a number from the menu.' >&2 ;;
        esac
    done
fi
printf '\n%bYOUR EDGE LOADOUT%b\n' "$ui_accent" "$ui_reset" >&2
for edge in left right top bottom; do
    printf '  %-6s ' "${edge^^}" >&2
    for direction in up down left right tap; do
        key="$edge.$direction"
        if [ -n "${bindings[$key]:-}" ]; then
            printf '%s=%s  ' "$direction" "$(action_name "${bindings[$key]}")" >&2
        fi
    done
    printf '\n' >&2
done
    for key in "${!advanced_commands[@]}"; do
        printf '  %s → %s\n' "$key" "${advanced_commands[$key]}" >&2
    done
    if [ "$brave_tabs" = enable ]; then printf '  Brave / bottom edge / previous and next tab\n' >&2; fi
}

set_desktop_defaults() {
    [ "$editing_existing" -eq 0 ] || return 0
    if [ -n "$workspace_prev" ]; then bindings[top.left]=12; bindings[top.right]=13; fi
    if [ -n "$toggle_magic" ]; then bindings[top.tap]=16; fi
}

# The panel uses stderr for drawing and a dedicated terminal fd for input.
# stdout remains available for declarative configuration output.
panel_cleanup() {
    if [ -n "$ui_saved_stty" ]; then stty "$ui_saved_stty" <&"$ui_fd" 2>/dev/null || true; fi
    if [ "$ui_active" -eq 1 ]; then printf '\033[0m\033[?25h\033[?1049l' >&2; fi
    ui_active=0
    if [ -n "$generated" ] && [ -f "$generated" ]; then rm -f -- "$generated"; fi
}

panel_init() {
    [ "$plain_mode" -eq 0 ] && [ -t 2 ] && [ "$input_source" != none ] || return 1
    case "${TERM:-dumb}" in dumb|unknown|'') return 1 ;; esac
    case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in *UTF-8*|*utf8*|*UTF8*|*utf-8*) ;; *) return 1 ;; esac
    command -v stty >/dev/null || return 1
    [ -n "$ui_accent" ] || return 1
    local dir candidate
    local -a candidates=("${BEZEL_STUDIO_BIN:-}")
    if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
        dir="$(dirname -- "${BASH_SOURCE[0]}")"
        if [ -f "$dir/Cargo.toml" ]; then
            candidates+=("$dir/target/release/bezel" "$dir/target/debug/bezel")
        fi
        if [[ "${BASH_SOURCE[0]}" = *bezel-onboard* ]]; then candidates+=("$dir/bezel"); fi
    fi
    candidates+=("$HOME/.local/bin/bezel" "$(type -P bezel || true)")
    studio=''
    for candidate in "${candidates[@]}"; do
        if [ -x "$candidate" ] && [ "$("$candidate" --studio-menu --probe </dev/null 2>/dev/null)" = pixel-v1 ]; then
            studio="$candidate"; break
        fi
    done
    [ -n "${studio:-}" ] || return 1
    if [ "$input_source" = stdin ]; then exec {ui_fd}<&0; else exec {ui_fd}</dev/tty; fi
    ui_saved_stty="$(stty -g <&"$ui_fd")" || return 1
    stty -echo -icanon -ixon -iexten min 1 time 0 <&"$ui_fd" || return 1
    ui_frontend=1 ui_active=1
    trap panel_cleanup EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP
    printf '\033[?1049h\033[?25l\033[2J' >&2
}

ui_edge=left ui_fingers=1 ui_gesture=swipe_up ui_notice='' ui_feedback=''
ui_input_initial='' ui_selected=0 ui_intro=1
menu_labels=() menu_values=() ordered_keys=()
declare -A effective_names=() effective_ids=() edge_labels=()
declare -a preset_names=() preset_commands=() preset_specs=()
pixel_gestures=(swipe_up swipe_down swipe_left swipe_right tap slide_up slide_down double_tap hold
    swipe_up_left swipe_up_right swipe_down_left swipe_down_right slide_left slide_right)

panel_menu() {
    local title="$1" kind="$2" initial="${3:-0}" result i key
    local -a opts=()
    if [ "$ui_intro" = 1 ]; then opts+=(--intro); ui_intro=0; fi
    if [ "$animation" = 0 ]; then opts+=(--no-animation); fi
    # NUL framing keeps arbitrary command text out of argv and shell syntax.
    if ! result="$({
        printf '%s\0' "$kind" "$title" "$initial" "$ui_edge" "$ui_fingers" "$ui_gesture" \
            "${ui_notice:-$ui_feedback}" "$ui_input_initial" "${#menu_labels[@]}"
        for i in "${!menu_labels[@]}"; do
            printf '%s\0' "${menu_values[$i]}" "${menu_labels[$i]}"
        done
        if [[ "$kind" = edge || "$kind" = review ]]; then
            for key in "${ordered_keys[@]}"; do printf '%s\0' "$key" "${effective_names[$key]}"; done
        fi
    } | "$studio" --studio-menu "${opts[@]}" 3<&"$ui_fd")"; then exit 1; fi
    ui_notice='' ui_feedback=''
    case "$result" in
        quit) exit 0 ;;
        back) return 1 ;;
        'text '*) answer="${result#text }"; answer="${answer%!}" ;;
        'select '*) ui_selected="${result#select }"; answer="${menu_values[$ui_selected]}" ;;
        'finger '*) read -r answer ui_fingers ui_selected <<< "$result" ;;
        'undo '*) ui_selected="${result#undo }"; answer=undo ;;
        *) exit 1 ;;
    esac
}

panel_input() {
    local -a menu_labels=("$1") menu_values=(input)
    panel_menu "$1" input
}

panel_presets() {
    local id
    for id in {1..30} {32..40}; do
        if (( id < 31 )); then
            preset_commands[id]="$(action_command "$id")"
            [ -n "${preset_commands[$id]}" ] || continue
        else
            preset_specs[id]="$(action_brightness "$id")"
            [ -n "${preset_specs[$id]}" ] || continue
        fi
        preset_names[id]="$(action_name "$id")"
    done
}

panel_refresh() {
    local edge fingers gesture key cmd id candidate name spec category
    ordered_keys=() effective_names=() effective_ids=() edge_labels=()
    for edge in left right top bottom; do
        edge_labels[$edge]=Unused
        for fingers in 1 2 3 4; do
            for gesture in "${pixel_gestures[@]}"; do
                key="$edge.$fingers.$gesture"
                cmd="${advanced_commands[$key]:-}" spec="${advanced_brightness[$key]:-}"
                if [ -n "$cmd" ]; then
                    id=31
                    for candidate in "${!preset_names[@]}"; do
                        if [[ -n "$spec" && "$spec" = "${preset_specs[$candidate]:-}" ]] ||
                           [[ -z "$spec" && "$cmd" = "${preset_commands[$candidate]:-}" ]]; then
                            id="$candidate"; break
                        fi
                    done
                elif [ "$fingers" = 1 ]; then
                    id="${bindings[$edge.${gesture#swipe_}]:-0}"
                    [ "$id" != 0 ] || continue
                else continue; fi
                name="${preset_names[$id]:-$cmd}"
                ordered_keys+=("$key")
                effective_ids[$key]="$id" effective_names[$key]="$name"
                case "$id" in
                    1|2|3|11) category=Audio ;;
                    4|5|3[2-9]|40) category=Brightness ;;
                    6|7|8|9|10) category=Media ;;
                    1[2-6]) category=Workspaces ;;
                    1[7-9]|2[0-3]) category=Windows ;;
                    *) category=Custom ;;
                esac
                if [[ "${edge_labels[$edge]}" = Unused || "${edge_labels[$edge]}" = "$category" ]]; then
                    edge_labels[$edge]="$category"
                else edge_labels[$edge]=Mixed; fi
            done
        done
    done
}

panel_actions() {
    local id initial=0
    menu_labels=('Leave unused') menu_values=(0)
    for id in "${!preset_names[@]}"; do
        menu_labels+=("${preset_names[$id]}"); menu_values+=("$id")
    done
    menu_labels+=('Custom shell command'); menu_values+=(31)
    for id in "${!menu_values[@]}"; do [ "${menu_values[$id]}" != "$1" ] || initial=$id; done
    panel_menu 'Choose what happens' action "$initial"
}

panel_desktop() {
    local -a desktops=(hyprland niri sway plasma gnome generic)
    local initial=0 i key
    for i in "${!desktops[@]}"; do [ "${desktops[$i]}" != "$desktop" ] || initial=$i; done
    while :; do
        menu_labels=(Hyprland Niri Sway 'KDE Plasma' GNOME 'Other Wayland desktop' NixOS)
        menu_values=("${desktops[@]}" nixos)
        panel_menu 'Your desktop' desktop "$initial" || return 1
        [ "$answer" = nixos ] || break
        menu_labels=(Hyprland Niri Sway 'KDE Plasma' GNOME 'Other Wayland desktop')
        menu_values=("${desktops[@]}")
        if panel_menu 'NixOS / Your desktop' desktop "$initial"; then
            declarative=1
            break
        fi
    done
    desktop="$answer"
    configure_desktop
    # Drop compositor-specific presets that are unavailable on the new desktop.
    for key in "${!bindings[@]}"; do
        action_available "${bindings[$key]}" || unset 'bindings[$key]'
    done
}

panel_tuning() {
    local optional="$1" setting current
    local -a fields=("${@:2}")
    while :; do
        menu_labels=() menu_values=("${fields[@]}" "done")
        for setting in "${fields[@]}"; do
            current="${recognition[$setting]}"
            if [ -n "$optional" ]; then current="${advanced_tuning[$key.$setting]:-$current}"; fi
            menu_labels+=("$setting / $current")
        done
        menu_labels+=('Done')
        panel_menu 'Optional tuning' tuning "${#fields[@]}" || return 0
        [ "$answer" != "done" ] || return 0
        setting="$answer" current="${recognition[$answer]}"
        if [ -n "$optional" ]; then current="${advanced_tuning[$key.$setting]:-$current}"; fi
        if read_setting "$setting" "$current" "$optional"; then
            if [ -z "$answer" ]; then continue; fi
            if [ -n "$optional" ]; then
                if [ "$answer" = d ]; then unset 'advanced_tuning[$key.$setting]'; else advanced_tuning[$key.$setting]="$answer"; fi
            else recognition[$setting]="$answer"; fi
            ui_feedback='✓ Sensitivity updated.'
        fi
    done
}

# Accessed through the namerefs in panel_snapshot.
# shellcheck disable=SC2034
declare -A saved_bindings=() saved_advanced_commands=() saved_advanced_brightness=() saved_advanced_tuning=()
can_undo=0
panel_snapshot() {
    local array entry
    for array in bindings advanced_commands advanced_brightness advanced_tuning; do
        local -n src="$1$array" dest="$2$array"
        dest=()
        # shellcheck disable=SC2034,SC2004
        for entry in "${!src[@]}"; do dest[$entry]="${src[$entry]}"; done
    done
}

panel_undo() {
    if [ "$can_undo" = 1 ]; then
        panel_snapshot saved_ ''
        can_undo=0
        panel_refresh
        ui_feedback='Last binding change undone.'
    else ui_feedback='Nothing to undo.'; fi
}

panel_edit() {
    local key="$1" advanced_edge fingers gesture setting id cmd
    local -a tuning_keys
    IFS=. read -r advanced_edge fingers gesture <<< "$key"
    ui_edge="$advanced_edge" ui_fingers="$fingers" ui_gesture="$gesture"
    panel_actions "${effective_ids[$key]:-0}" || return 0
    id="$answer"
    if [ "$id" = 31 ]; then
        if [ -z "${advanced_brightness[$key]:-}" ]; then ui_input_initial="${advanced_commands[$key]:-}"; fi
        while :; do
            if ! ask 'Shell command'; then ui_input_initial=''; return 0; fi
            ui_input_initial=''
            if [[ "$answer" =~ [^[:space:]] ]]; then cmd="$answer"; break; fi
            ui_notice='Enter a nonempty shell command.'
        done
    fi
    panel_snapshot '' saved_
    can_undo=1
    if [ "$id" = 0 ]; then
        remove_advanced_binding
        ui_feedback='Binding cleared.  U Undo'
    else
        if [ "$fingers" = 1 ]; then unset 'bindings[$advanced_edge.${gesture#swipe_}]'; fi
        unset 'advanced_brightness[$key]'
        if [ "$id" = 31 ]; then advanced_commands[$key]="$cmd"
        elif (( id >= 32 )); then
            advanced_brightness[$key]="${preset_specs[$id]}"
            advanced_commands[$key]="$(brightness_summary "${preset_specs[$id]}")"
        else advanced_commands[$key]="${preset_commands[$id]}"; fi
        case "$gesture" in
            tap) tuning_keys=(tap_distance tap_ms) ;;
            double_tap) tuning_keys=(tap_distance tap_ms double_tap_ms) ;;
            hold) tuning_keys=(tap_distance hold_ms) ;;
            slide_*) tuning_keys=(step_distance) ;;
            swipe_*) tuning_keys=(swipe_distance) ;;
        esac
        panel_tuning optional "${tuning_keys[@]}"
        ui_feedback='Binding assigned.  U Undo'
    fi
    panel_refresh
}

panel_gestures() {
    local gesture key selection=0
    ui_edge="$1" ui_fingers=1
    while :; do
        menu_labels=() menu_values=("${pixel_gestures[@]}" "done")
        for gesture in "${pixel_gestures[@]}"; do
            key="$ui_edge.$ui_fingers.$gesture"
            menu_labels+=("${gesture//_/ } / ${effective_names[$key]:-·}")
        done
        menu_labels+=('Done')
        panel_menu 'Choose a gesture' gesture "$selection" || return 0
        selection=$ui_selected
        case "$answer" in
            done) return 0 ;;
            finger) continue ;;
            undo) panel_undo ;;
            *) panel_edit "$ui_edge.$ui_fingers.$answer" ;;
        esac
    done
}

panel_review() {
    local key selection=0 advanced_edge fingers gesture setting
    while :; do
        if [ "$declarative" -eq 1 ]; then
            menu_labels=('Print Home Manager config' 'Back to bindings' Cancel)
            menu_values=(1 back 3)
        else
            menu_labels=('Save preview only' 'Apply configuration' 'Back to bindings' Cancel)
            menu_values=(2 1 back 3)
        fi
        menu_labels+=('Shared sensitivity' 'Clear an edge')
        menu_values+=(sensitivity clear)
        if context_swipes_available; then
            menu_labels+=('Context Swipes / Brave tabs')
            menu_values+=(context_swipes)
        fi
        for key in "${ordered_keys[@]}"; do
            local label="${key//./ }"
            menu_labels+=("${label//_/ } / ${effective_names[$key]}")
            menu_values+=("$key")
        done
        panel_menu 'Review setup' review "$selection" || return 1
        selection=$ui_selected
        case "$answer" in
            back) return 1 ;;
            3) exit 0 ;;
            1|2) save_choice="$answer"; return 0 ;;
            sensitivity) panel_tuning '' "${recognition_keys[@]}" ;;
            clear)
                menu_labels=(Left Right Top Bottom Cancel) menu_values=(left right top bottom cancel)
                panel_menu 'Clear all on this edge?' clear 4 || continue
                [ "$answer" != cancel ] || continue
                panel_snapshot '' saved_
                can_undo=1
                for key in "${ordered_keys[@]}"; do
                    IFS=. read -r advanced_edge fingers gesture <<< "$key"
                    if [ "$advanced_edge" = "$answer" ]; then remove_advanced_binding; fi
                done
                panel_refresh
                ui_feedback='Edge cleared.  U Undo' ;;
            context_swipes) context_swipes_menu; ui_notice="$brave_status" ;;
            undo) panel_undo ;;
            *) panel_edit "$answer" ;;
        esac
    done
}

panel_wizard() {
    local edge selection=0
    if [ "$editing_existing" = 0 ] && [ "$desktop_explicit" = 0 ]; then
        panel_desktop || exit 0
        set_desktop_defaults
    fi
    panel_presets
    panel_refresh
    while :; do
        menu_labels=() menu_values=(left right top bottom review)
        for edge in left right top bottom; do
            menu_labels+=("${edge^} / ${edge_labels[$edge]}")
        done
        menu_labels+=('Review setup / →')
        panel_menu 'Choose an edge' edge "$selection" || exit 0
        selection=$ui_selected
        case "$answer" in
            review) if panel_review; then return 0; fi ;;
            undo) panel_undo ;;
            *) panel_gestures "$answer" ;;
        esac
    done
}

save_choice=''
load_existing
if panel_init; then
    panel_wizard
    panel_cleanup
    ui_frontend=0
else
    plain_wizard
fi

if [ "$declarative" -eq 1 ]; then
    printf '\n%bYOUR NIXOS LOADOUT%b\n' "$ui_accent" "$ui_reset" >&2
    cat <<'NIX'
# Import Bezel's Home Manager module, then add:
services.bezel.enable = true;
NIX
    nix_pkgs='wireplumber brightnessctl playerctl'
    has_ddc=0
    for key in "${!bindings[@]}"; do
        if [[ "${bindings[$key]}" =~ ^(3[2-7]|40)$ ]]; then has_ddc=1; fi
    done
    for key in "${!advanced_brightness[@]}"; do
        if [[ "${advanced_brightness[$key]}" != internal$'\t'* ]]; then has_ddc=1; fi
    done
    if [ "$has_ddc" -eq 1 ]; then nix_pkgs="$nix_pkgs ddcutil"; fi
    if [ "$brave_tabs" = enable ]; then nix_pkgs="$nix_pkgs wtype"; fi
    printf 'home.packages = with pkgs; [ %s ];\n' "$nix_pkgs"
    cat <<'NIX'
services.bezel.config = {
  zones = { left_width = 0.08; right_width = 0.08; top_height = 0.08; bottom_height = 0.08; };
  gestures = {
NIX
    emit_bindings nix
    printf '  };\n'
    emit_advanced nix
    emit_context_swipes nix
    printf '};\n'
    printf '# Also enable hardware.uinput and add your user to the input and uinput groups in NixOS.\n' >&2
    exit 0
fi

mkdir -p "$config_dir"
generated="$(mktemp "$config_dir/.config.toml.XXXXXX")"
{
    printf '# Generated by Bezel onboarding for %s.\n' "$desktop"
    printf '[zones]\nleft_width = 0.08\nright_width = 0.08\ntop_height = 0.08\nbottom_height = 0.08\n'
    emit_bindings toml
    emit_advanced toml
    emit_context_swipes toml
} > "$generated"
if [ "$editing_existing" -eq 1 ]; then
    if ! existing_config "$generated" "$brave_tabs"; then rm -f -- "$generated"; exit 1; fi
fi

if [ -e "$config_file" ] || [ -L "$config_file" ]; then
    printf '\nYour current config is safe at %s.\n' "$config_file" >&2
    printf 'A preview does not change your active gestures. Applying saves your bindings and recognition settings after making a backup. Existing device, zone, and OSD settings are kept.\n' >&2
    if [ -n "$save_choice" ]; then answer="$save_choice"
    elif [ "$input_source" = none ]; then answer=2
    else
        while :; do
            ask '1) Apply now (back up current config)  2) Save preview only  3) Cancel  [Enter = 2]: '
            case "$answer" in ''|1|2|3) break ;; *) echo 'Choose 1, 2, or 3.' >&2 ;; esac
        done
    fi
    case "$answer" in
        ''|2)
            preview="$(mktemp "$config_dir/config.preview.XXXXXX.toml")"
            mv "$generated" "$preview"
            echo "Preview saved to $preview. Your active config is unchanged; run onboarding again and choose Apply to install changes." ;;
        1)
            backup="$(mktemp "$config_file.backup.XXXXXX")"
            cp -p "$config_file" "$backup"
            mv "$generated" "$config_file"
            echo "Saved old config to $backup"
            echo "New config installed at $config_file. Restart Bezel to load it." ;;
        3) rm -- "$generated"; echo 'Cancelled; current config untouched.' ;;
    esac
elif [ "$save_choice" = 2 ]; then
    preview="$(mktemp "$config_dir/config.preview.XXXXXX.toml")"
    mv "$generated" "$preview"
    echo "Preview saved to $preview. No active configuration was created."
else
    mv "$generated" "$config_file"
    echo "Created $config_file for $desktop"
fi
