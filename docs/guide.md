Bezel turns the edges of your Linux trackpad into a configurable control surface. Bind 1–4 fingers to taps, double taps, holds, swipes, and repeating slides. Normal center touches remain available to your desktop.

This guide covers the current `main` branch. Name-based device selection and the CLI options below require v1.1.0 or later. See the [releases](https://github.com/Indra55/bezel/releases) for published versions.

## Getting started

Bezel is Linux-only (Wayland required).

### Prebuilt binary
```sh
curl -sSfL https://raw.githubusercontent.com/indra55/bezel/main/install.sh | bash
```
*(To update to a newer version, simply run this exact same command again. It will safely back up your old binary and seamlessly restart the service.)*

### From source
```sh
cargo install --git https://github.com/indra55/bezel
```

### Arch Linux

Use the prebuilt installer or build from source with Cargo.

### Permissions

Add yourself to the `input` group (required on all distros):
```sh
sudo usermod -aG input $USER
# reboot your computer after this
```

**NixOS Users:** Add `"input"` and `"uinput"` to your `users.users.<name>.extraGroups` instead of using `usermod`.

If you still get `Permission denied (os error 13)` after rebooting, you may need custom udev rules for your physical and virtual trackpads. Create `/etc/udev/rules.d/99-bezel.rules`:
```udev
SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_TOUCHPAD}=="1", GROUP="input", MODE="0640"
KERNEL=="uinput", MODE="0660", GROUP="input", OPTIONS+="static_node=uinput"
```
Then reload udev rules with `sudo udevadm control --reload-rules && sudo udevadm trigger`.

**NixOS Users:** set either `services.bezel.enable = true` or `hardware.uinput.enable = true`

## Gestures and configuration

Bezel looks for its configuration at `~/.config/bezel/config.toml`.

On first install, `install.sh` opens **Gesture Studio**. Choose your desktop, then an edge. The pixel trackpad previews each binding. Use ↑ and ↓ to move, ← and → to preview bindings on the selected edge, and Enter to edit. In the gesture list, ← and → change the finger count. Search actions with `/` or enter a preset number. Optional tuning defaults to Done.

Press Escape to go back, U to undo the last binding change, and Tab from the edge list to review and save. Space replays a gesture, F opens orbit view, X separates the trackpad layers, and I replays the intro. Press `?` for controls or Q to quit without saving.

The layout fits UTF-8 terminals down to 32 columns × 14 rows. Smaller windows pause editing until you resize. Kitty and Ghostty use terminal graphics in local sessions. Other terminals use Unicode blocks. The preview stops animating after two cycles unless orbit view is open.

To edit your gesture bindings again:

```sh
bezel --configure
```

The flag requires v1.1.0 or later. Gesture Studio is included in the binary and requires Bash; editing an existing configuration also requires Python 3.11+. On NixOS, Bezel uses the packaged `bezel-onboard` helper with its bundled dependencies. From a checkout, run `cargo build --release` and then `./onboard.sh`. The script falls back to numbered prompts if it cannot find a compatible binary.

Use `bezel --configure --plain` for numbered prompts, `--no-animation` to disable gesture animation, `--no-color` for monochrome numbered prompts, or `--color` to enable accents despite `NO_COLOR`. These options follow `--configure`; `bezel --help` lists them. The plain flow offers basic per-edge choices followed by an advanced multi-finger binding editor.

On upgrades, the installer asks whether to run onboarding again. Existing configurations are kept unless you choose **Apply configuration**, which creates a backup. **Save preview only** writes a separate preview, and Cancel leaves your configuration untouched.

On NixOS, the installer prints a Home Manager snippet instead of creating an unmanaged TOML file or systemd service. Import the Bezel Home Manager module, add the snippet, and configure `hardware.uinput` plus the `input` and `uinput` groups in your NixOS configuration. The snippet includes the gesture command tools (`wpctl`, `brightnessctl`, `playerctl`).

For Arch, Debian/Ubuntu, Fedora, and openSUSE, the same installer uses systemd user services and udev; you need Rust only when building from source or when a prebuilt binary is unavailable. The command tools above must be installed separately.

### CLI options

These options require v1.1.0 or later:

```sh
bezel --help
bezel --check-config
bezel --list-devices
bezel --list-displays
bezel --status
bezel --config ./gestures.toml
bezel --config ./gestures.toml --check-config
bezel --config ./gestures.toml --configure --plain
```

`--check-config` parses and validates bindings, recognition settings, and zones without opening input devices or running commands. A missing or invalid file returns a nonzero exit status. Without an explicit path, normal daemon startup still uses built-in defaults when the default file is missing; an explicit `--config PATH` must exist. The selected file is also used for reloads. Gesture Studio can create a missing file or edit an existing one at that path, with the usual preview and backup options.

`--list-devices` lists readable trackpads with type-B multitouch slots, including their names, device paths, and slot counts. It excludes Bezel's virtual trackpad and direct-touch devices, and never grabs devices. Unreadable input devices are reported; if none can be identified and the scan is incomplete, the command fails. It does not accept `--config`.

`--list-displays` lists controllable internal backlights (`/sys/class/backlight`) and external DDC/CI monitors (`ddcutil detect`), including their connector names, brightness percentages, and target selectors for `action = "brightness"`. It does not accept `--config`.

`--status` requires systemd and queries the current user's `bezel.service`. It shows service state, PID, and open `/dev/input` paths when `/proc` permissions allow. It also validates the selected config on disk and prints its configured device. This config inspection does not prove which settings the running process loaded. Manually started daemons and differently named services are outside this status check. Inactive or uninstalled services are reported normally; a failed service query or invalid config returns a nonzero exit status.

To control the user service directly:

```sh
bezel --restart
bezel --stop
```

These run `systemctl --user restart bezel.service` and `systemctl --user stop bezel.service`. Restart also starts a stopped service. Stop releases the trackpad and returns control to the desktop; an intentional stop does not trigger the service's automatic restart policy. Autostart stays enabled, so Bezel can start again in your next session. Both commands use the service's installed executable and configuration and reject `--config`. They contact systemd without parsing the config, so a broken config does not prevent stopping the service. Failures such as a missing service or unavailable user bus return a nonzero exit status. They do not control manually started daemons or services with different names.

To define a gesture, specify the zone and direction, and the command to run:
This example uses Hyprland 0.55+ syntax; older Hyprland releases use different dispatch commands.

```toml
[gestures.top.left]
action = "command"
cmd = "hyprctl dispatch 'hl.dsp.focus({ workspace = \"e-1\" })'"
```
See [config.toml.example](https://github.com/Indra55/bezel/blob/main/config.toml.example) for a basic template.

### Multi-finger gestures

For one-finger volume and two-finger brightness on the **same left edge**:

```toml
[gestures.left.up]
action = "command"
cmd = "wpctl set-volume @DEFAULT_SINK@ 5%+"

[gestures.left.down]
action = "command"
cmd = "wpctl set-volume @DEFAULT_SINK@ 5%-"

[[bindings]]
zone = "left"
fingers = 2
gesture = "swipe_up"
action = "command"
cmd = "brightnessctl set 10%+"

[[bindings]]
zone = "left"
fingers = 2
gesture = "swipe_down"
action = "command"
cmd = "brightnessctl set 10%-"
```

Legacy `[gestures.edge.direction]` entries bind one finger. Use `[[bindings]]` for **1–4 fingers**, with `zone`, `fingers`, `gesture`, `action = "command"`, and `cmd`:

```toml
[[bindings]]
zone = "left"
fingers = 2
gesture = "slide_up"
action = "command"
cmd = "wpctl set-volume @DEFAULT_SINK@ 2%+"
step_distance = 0.03
```

Start one finger at an edge, then add the others within **80 ms** (`join_ms`); they may start inside the pad. Existing center touches stay independent. One edge gesture runs at a time, and contacts arriving after the joining window pass through normally. The selected edge and finger count remain fixed until release. Unconfigured counts do not fall back to one-finger commands; gesture contacts remain reserved until lifted. More than four joining contacts cancel the gesture. Your trackpad must report each contact independently using multitouch slots.

Available gestures:

- `tap`, `double_tap`, `hold`.
- `swipe_up`, `swipe_down`, `swipe_left`, `swipe_right`, and `swipe_up_left`, `swipe_up_right`, `swipe_down_left`, `swipe_down_right`.
- `slide_up`, `slide_down`, `slide_left`, `slide_right`: repeat the command for each movement step, with direction reversal supported.

Swipes fire once when all participating fingers lift. Holds fire once while fingers remain down. Slides and holds suppress release gestures. Diagonal bindings apply within 22.5° of their diagonal; otherwise Bezel uses the dominant cardinal direction. Single taps are delayed only when a double tap is bound for the same edge/count; both taps must finish within the double-tap interval and start close together.

Set shared defaults in `[recognition]`. Distances are fractions of the trackpad axes, not physical millimeters:

| Setting | Default | Per-binding override |
| --- | --- | --- |
| `join_ms` | 80 | Shared only |
| `swipe_distance` | 0.05 | Swipes |
| `tap_distance` | 0.02 | Taps and holds |
| `tap_ms` | 200 | Taps and double taps |
| `double_tap_ms` | 300 | Double taps |
| `hold_ms` | 500 | Holds |
| `step_distance` | 0.03 | Slides |

Distances accept 0.001–1; times accept 1–10000 ms (`join_ms`: 1–1000), with joining time no greater than tap/hold time. Explicit bindings override equivalent legacy entries; duplicate explicit bindings and incompatible overrides are rejected. Valid config reloads affect the next gesture; invalid reloads retain the previous configuration.

Pinch/zoom and double-tap swipes are not implemented. Multi-finger recognition requires independent **type-B multitouch slots**; devices that only report an aggregate finger count are unsupported. Input overflow cancels pending gestures and waits for contacts to lift. Normal center contacts remain available through Bezel's virtual trackpad.

### App-aware edges

With Bezel v1.2.0 or later on Niri and Hyprland, the same gesture can switch browser tabs, seek in a video, or move to the next open file. Gesture Studio offers an off-by-default **Context Swipes** preset for Brave. In the review screen, open **Context Swipes / Brave tabs** and choose **Enable Brave tab switching**. In `--plain` mode, choose **5) Context Swipes** under Advanced bindings. With `wtype` available, one finger along Brave's bottom edge switches to the previous tab on a left swipe and the next tab on a right swipe. The preset uses the `brave-browser` app ID.

For additional apps, add `[[apps."APP_ID".bindings]]` to your TOML. Each entry uses the same fields and tuning overrides as `[[bindings]]`. A matching app entry takes priority for that edge, finger count, and gesture. Other gestures use the global bindings. Gesture Studio preserves app profiles while editing global bindings.

Use the exact `app_id` from `niri msg --json focused-window` or `class` from `hyprctl -j activewindow`. The value is case-sensitive and can vary by package.

```toml
# Firefox: next tab
[[apps."firefox".bindings]]
zone = "bottom"
fingers = 1
gesture = "swipe_right"
action = "command"
cmd = "wtype -M ctrl -P Page_Down -p Page_Down -m ctrl"

# VLC: seek forward ten seconds
[[apps."vlc".bindings]]
zone = "bottom"
fingers = 1
gesture = "swipe_right"
action = "command"
cmd = "playerctl --player=vlc position 10+"

# VS Code: next editor tab
[[apps."Code".bindings]]
zone = "bottom"
fingers = 1
gesture = "swipe_right"
action = "command"
cmd = "wtype -M ctrl -P Page_Down -p Page_Down -m ctrl"
```

The shortcut examples use [wtype](https://github.com/atx/wtype). The VLC example uses [Playerctl](https://github.com/altdesktop/playerctl) with an MPRIS-enabled player. For the reverse gesture, add `swipe_left` entries using `Page_Up` and `position 10-`.

Bezel captures the focused window when the first finger touches the edge. A focus change before dispatch cancels the app-specific action, even between windows of the same app. App commands receive `BEZEL_APP_ID` and `BEZEL_WINDOW_ID`. The window ID is decimal on Niri and a hex address on Hyprland. Use it for commands that can address a specific window, such as `niri msg action toggle-window-floating --id "$BEZEL_WINDOW_ID"`. Tools like `wtype` send keys to the window focused when they run. Bezel checks focus before launching them.

Run `bezel --check-config` after editing. Bezel needs access to your session's IPC socket (`NIRI_SOCKET` on Niri, or `XDG_RUNTIME_DIR` and `HYPRLAND_INSTANCE_SIGNATURE` on Hyprland). Global bindings remain available when the compositor is unsupported or its socket cannot be reached.

### Multi-monitor brightness

Use the built-in `action = "brightness"` action to control laptop displays (via `brightnessctl` / `/sys/class/backlight`) and external monitors (via `ddcutil` over DDC/CI) from the same config. Rapid slides and swipes are coalesced and serialized per display so DDC/CI monitors stay responsive without I2C bus contention, while internal and external displays update in parallel.

Run `bezel --list-displays` to see detected displays and their target names:

```sh
bezel --list-displays
```

Choose what a binding controls with `target` (defaults to `"all"`) and one of:

- `delta` — relative step like `"+10%"`, `"-5%"`, `"10%+"`.
- `set` — absolute percentage like `"50%"` or `50`.
- `sync` — set all target displays to the same brightness: `true` (matches the focused monitor on Niri/Hyprland, falling back to the internal or first display), `"focused"`, `"internal"`, `"external"`, `"average"`, or a specific display selector like `"eDP-1"`.

- `"all"` — adjust all detected internal and external monitors together.
- `"focused"` — adjust only the currently focused monitor (requires Niri or Hyprland IPC, like Context Swipes).
- `"internal"` — adjust internal laptop backlight(s) only.
- `"external"` — adjust external DDC/CI monitor(s) only.
- A specific display — connector name (`"eDP-1"`, `"DP-1"`, `"HDMI-A-1"`), monitor model substring (`"DELL U2723QE"`), `backlight:<name>`, `ddc:<number>`, or `bus:<i2c_bus>`.

```toml
[brightness]
min = 5    # optional floor (0–100, default 0)
max = 100  # optional ceiling (0–100, default 100)

# Synced: 1 finger along the right edge slides both monitors together
[[bindings]]
zone = "right"
fingers = 1
gesture = "slide_up"
action = "brightness"
target = "all"
delta = "+5%"

[[bindings]]
zone = "right"
fingers = 1
gesture = "slide_down"
action = "brightness"
target = "all"
delta = "-5%"

# Independent: 2 fingers control only the external monitor (or a specific connector like "DP-1")
[[bindings]]
zone = "right"
fingers = 2
gesture = "swipe_up"
action = "brightness"
target = "external"
delta = "+10%"

[[bindings]]
zone = "right"
fingers = 2
gesture = "swipe_down"
action = "brightness"
target = "external"
delta = "-10%"

# Sync both monitors to the same brightness on a 3-finger tap
[[bindings]]
zone = "right"
fingers = 3
gesture = "tap"
action = "brightness"
target = "all"
sync = true
```

For external monitors, install `ddcutil`, ensure the `i2c-dev` kernel module is loaded, and grant your user access to `/dev/i2c-*` (usually by joining the `i2c` group and logging back in; on NixOS, enable `hardware.i2c.enable = true` and add `"i2c"` to `extraGroups`). Make sure DDC/CI is enabled in your monitor's on-screen menu.

### Action presets

Gesture Studio offers up to **39 presets** (1–30 and 32–40), with **31** reserved for a custom shell command. The original preset numbers 1–31 are unchanged. Available actions depend on your compositor and installed tools.

| Numbers | Actions |
| --- | --- |
| 1–3, 11 | Volume up/down, mute speakers, mute microphone |
| 4–5 | Brightness up/down (`brightnessctl`) |
| 6–10 | Play/pause, next/previous track, seek forward/backward 10 seconds |
| 12–15 | Previous/next workspace, move window to previous/next workspace |
| 16 | Toggle Hyprland magic workspace |
| 17–19 | Close focused window, toggle fullscreen, toggle floating |
| 20–23 | Focus window left/right/up/down |
| 24 | Open application launcher |
| 25 | Open terminal |
| 26 | Lock screen |
| 27–28 | Screenshot selected region or entire screen |
| 29 | Open clipboard history |
| 30 | Toggle Do Not Disturb |
| 31 | Custom shell command |
| 32–40 | Multi-monitor brightness up/down (all, focused, external, internal) and sync |

Window and workspace presets use commands for Hyprland, Niri, or Sway. Hyprland presets use the Lua dispatcher syntax for 0.55+; older releases can use custom commands. Plasma, GNOME, and generic desktops omit unsupported window/workspace choices.

Utility presets detect fuzzel/wofi/rofi, common terminals, hyprlock/swaylock/loginctl, grim + slurp + wl-copy (or Niri's screenshot UI), cliphist + a picker + wl-copy, and swaync/dunst. grim screenshots are copied to the clipboard; Niri screenshots use Niri's configured saving behavior. Clipboard history needs an existing cliphist capture service. Nix users should add the tools they select to their packages.

See [config.toml.example](https://github.com/Indra55/bezel/blob/main/config.toml.example) and [config.nix.example](https://github.com/Indra55/bezel/blob/main/config.nix.example) for templates.

## NixOS and Home Manager

You can try out Bezel using this command:
```sh
nix run github:indra55/bezel
```

For a permanent installation, first add Bezel to your flake inputs:
```nix
{
  inputs = {
    # ... other inputs
    bezel = {
      url = "github:Indra55/bezel";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  # ... rest of your flake
}
```

Also make sure that you have `extraSpecialArgs = { inherit inputs; };` in your flake outputs.

Bezel provides a NixOS module. To enable it:
```nix
{ inputs, ... }: {
  imports = [
    inputs.bezel.nixosModules.default
  ];
}
```

You can now enable the Bezel service. This snippet will:
1. install the Bezel package on your system;
2. create and enable the Bezel service for all users;
3. configure udev rules.
**NOTE:** you'll still have to add yourself to the `input` and `uinput` groups
```nix
{ ... }: {
  services.bezel.enable = true;
}
```

If you prefer to enable Bezel per-user instead, you can do so using Home Manager.
```nix
{ inputs, ... }: {
  imports = [
    inputs.bezel.homeModules.default
  ];

  services.bezel.enable = true;
}
```

`homeManagerModules.default` remains available for existing configurations.

**NOTE:** If you use the Home Manager module, you'll have to enable uinput separately in your NixOS config, as Home Manager doesn't have access to them:
```nix
{ ... }: {
  hardware.uinput.enable = true;
}
```

After importing the Home Manager module, configure gestures with `services.bezel.config`. See [config.nix.example](https://github.com/Indra55/bezel/blob/main/config.nix.example) for a complete template. Add the command tools used by your gestures to your packages.

## Autostart and OSD

### On-screen notifications

```toml
[osd]
enabled = true
backend = "notify-send" # Valid options: "notify-send", "swayosd", "pipe"
canonical_hints = false # Set to true only if using mako or notify-osd
```

### Starting with your compositor

> **Warning:** If you used the NixOS/HM module or `install.sh` script, Bezel is already running as a `systemd` service! **Do not** add these autostart commands, or you will run two instances simultaneously and they will crash.

Start Bezel when your Wayland compositor starts. **Void Linux / non-systemd** users should use this method instead of a background service. If `bezel` is not in your system `$PATH`, use the absolute path `~/.local/bin/bezel` (or `~/.cargo/bin/bezel` if built with cargo).

For **Hyprland 0.55+** (`~/.config/hypr/hyprland.lua`):
```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("~/.local/bin/bezel")
end)
```

For **older Hyprland** (`~/.config/hypr/hyprland.conf`):
```conf
exec-once = ~/.local/bin/bezel
```

For **Sway** (`~/.config/sway/config`):
```conf
exec ~/.local/bin/bezel
```

For **Niri** (`~/.config/niri/config.kdl`):
```conf
spawn-at-startup "~/.local/bin/bezel"
```

### Web Visualizer (Demo)

Bezel includes a web-based visualizer that shows a graphical representation of your trackpad and animates when you perform gestures. It's useful for testing, debugging, or recording demos.

To use the visualizer:
1. Update your `~/.config/bezel/config.toml` to use the `pipe` OSD backend:
   ```toml
   [osd]
   enabled = true
   backend = "pipe"
   ```
2. Restart Bezel (`systemctl --user restart bezel.service` or restart manually).
3. Start the visualization server from the root of this repository:
   ```sh
   python3 viz/server.py
   ```
4. Open `http://localhost:8080` in your web browser. When you perform gestures, the server will read them from the pipe (`/tmp/bezel-osd`) and broadcast them to the webpage in real-time.

## Troubleshooting

### Compatibility with libinput-gestures

If you are running both Bezel and `libinput-gestures`, you may find that `libinput-gestures` stops working when Bezel is active. This happens because Bezel grabs the physical trackpad exclusively, and `libinput-gestures`' auto-detection heuristic prefers devices with "touchpad" in the name over "trackpad". It will bind to the silenced hardware device instead of the virtual one created by Bezel.

To fix this, you must explicitly tell `libinput-gestures` to use Bezel's virtual device by adding the following line to your `/etc/libinput-gestures.conf` (or `~/.config/libinput-gestures.conf` if you're using a per-user config):
```conf
device Bezel Virtual Trackpad
```
Then restart `libinput-gestures` (`libinput-gestures-setup restart`).
### OSD Notifications Not Showing

If OSD notifications (`notify-send`) fail or don't show up when Bezel is run as a `systemd` service, your compositor might not be exporting the D-Bus environment properly. You can check the logs to see if `notify-send` is exiting with an error. 

To fix this, add the following to your compositor's startup config to import the session variables:

**Hyprland 0.55+** (`hyprland.lua`):
```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP DBUS_SESSION_BUS_ADDRESS")
end)
```

**Older Hyprland** (`hyprland.conf`):
```conf
exec-once = systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP DBUS_SESSION_BUS_ADDRESS
```

**Sway:**
```conf
exec systemctl --user import-environment WAYLAND_DISPLAY SWAYSOCK DBUS_SESSION_BUS_ADDRESS
```
*(Niri does this automatically).*
### Selecting the correct device

If Bezel accidentally grabs a touchscreen or stylus instead of your trackpad, you can bypass auto-detection by explicitly defining the trackpad's name in your `~/.config/bezel/config.toml`.

You can find your trackpad's exact name by running `sudo libinput list-devices` and copying the string from the **Device** line.

```toml
[device]
path = "PIXA3854:00 093A:0239 Touchpad"
```

*(Note: Using the device name is recommended over hardcoding a `/dev/input/event*` path, as event numbers change on reboot.)*

Restart the service for the changes to take effect:

```sh
systemctl --user restart bezel.service
```
### Debugging Logs

To enable more detailed logging, you can set the `BEZEL_LOG` environment variable. Valid log levels are `error`, `warn`, `info`, `debug`, and `trace`. For example:
```sh
BEZEL_LOG=debug bezel
```
If you are running Bezel as a systemd service, you can run `systemctl --user edit bezel.service` and add the following to the override file:
```ini
[Service]
Environment="BEZEL_LOG=debug"
```
Then restart the service.

If your trackpad stops responding, restart the service:
```sh
systemctl --user restart bezel.service
```
