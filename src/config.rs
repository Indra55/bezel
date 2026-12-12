use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::gesture::{Direction, Gesture, Zone};

#[derive(Debug, Deserialize, Clone)]
pub struct DeviceConfig {
    #[serde(default = "default_device_path")]
    pub path: String,
}

fn default_device_path() -> String {
    "auto".to_string()
}

#[derive(Debug, Deserialize, Clone)]
pub struct ZonesConfig {
    #[serde(default = "default_zone_width")]
    pub left_width: f32,
    #[serde(default = "default_zone_width")]
    pub right_width: f32,
    #[serde(default = "default_zone_height")]
    pub top_height: f32,
    #[serde(default = "default_zone_height")]
    pub bottom_height: f32,
}

fn default_zone_width() -> f32 {
    0.08
}

fn default_zone_height() -> f32 {
    0.08
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct BrightnessConfig {
    pub min: u8,
    pub max: u8,
}

impl Default for BrightnessConfig {
    fn default() -> Self {
        Self { min: 0, max: 100 }
    }
}

impl BrightnessConfig {
    fn validate(&self) -> Result<()> {
        ensure!(self.max <= 100, "brightness.max must be between 0 and 100");
        ensure!(
            self.min <= self.max,
            "brightness.min ({}) must not exceed brightness.max ({})",
            self.min,
            self.max
        );
        Ok(())
    }
}

#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum BrightnessValue {
    Text(String),
    Number(u8),
}

#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum BrightnessSyncValue {
    Flag(bool),
    Source(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncSource {
    Auto,
    Focused,
    Internal,
    External,
    Average,
    Display(String),
}

impl fmt::Display for SyncSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "auto"),
            Self::Focused => write!(f, "focused"),
            Self::Internal => write!(f, "internal"),
            Self::External => write!(f, "external"),
            Self::Average => write!(f, "average"),
            Self::Display(name) => write!(f, "{name}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrightnessChange {
    Delta(i16),
    Set(u8),
    Sync(SyncSource),
}

impl fmt::Display for BrightnessChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Delta(d) if *d > 0 => write!(f, "+{d}%"),
            Self::Delta(d) => write!(f, "{d}%"),
            Self::Set(v) => write!(f, "{v}%"),
            Self::Sync(src) => write!(f, "sync:{src}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrightnessTarget {
    All,
    Focused,
    Internal,
    External,
    Display(String),
}

impl fmt::Display for BrightnessTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => write!(f, "all"),
            Self::Focused => write!(f, "focused"),
            Self::Internal => write!(f, "internal"),
            Self::External => write!(f, "external"),
            Self::Display(name) => write!(f, "{name}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionSpec {
    Command {
        cmd: String,
    },
    Brightness {
        target: BrightnessTarget,
        change: BrightnessChange,
    },
}

impl ActionSpec {
    pub fn describe(&self) -> String {
        match self {
            Self::Command { cmd } => cmd.clone(),
            Self::Brightness { target, change } => format!("brightness ({target}, {change})"),
        }
    }
}

pub fn parse_brightness_delta(raw: &str) -> Result<BrightnessChange> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty(),
        "brightness delta must not be empty (examples: \"+10%\", \"-5%\")"
    );
    let (sign, digits) = if let Some(rest) = trimmed.strip_prefix('+') {
        (1i16, rest.strip_suffix('%').unwrap_or(rest))
    } else if let Some(rest) = trimmed.strip_prefix('-') {
        (-1i16, rest.strip_suffix('%').unwrap_or(rest))
    } else if let Some(rest) = trimmed.strip_suffix('+') {
        (1i16, rest.strip_suffix('%').unwrap_or(rest))
    } else if let Some(rest) = trimmed.strip_suffix('-') {
        (-1i16, rest.strip_suffix('%').unwrap_or(rest))
    } else {
        bail!(
            "brightness delta {raw:?} must include a '+' or '-' sign (examples: \"+10%\", \"-5%\")"
        );
    };
    ensure!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "invalid brightness delta {raw:?} (expected integer percentage like \"+10%\" or \"-5%\")"
    );
    let magnitude: i16 = digits
        .parse()
        .with_context(|| format!("invalid brightness delta {raw:?}"))?;
    ensure!(
        (1..=100).contains(&magnitude),
        "brightness delta magnitude must be between 1 and 100 (got {raw:?})"
    );
    Ok(BrightnessChange::Delta(sign * magnitude))
}

pub fn parse_brightness_set(raw: &BrightnessValue) -> Result<BrightnessChange> {
    let value = match raw {
        BrightnessValue::Number(v) => *v,
        BrightnessValue::Text(text) => {
            let trimmed = text.trim();
            let digits = trimmed.strip_suffix('%').unwrap_or(trimmed);
            ensure!(
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
                "invalid brightness set value {text:?} (expected 0-100 or \"0%\"-\"100%\")"
            );
            digits
                .parse::<u8>()
                .with_context(|| format!("invalid brightness set value {text:?}"))?
        }
    };
    ensure!(
        value <= 100,
        "brightness set value must be between 0 and 100 (got {value})"
    );
    Ok(BrightnessChange::Set(value))
}

pub fn parse_brightness_sync(raw: &BrightnessSyncValue) -> Result<BrightnessChange> {
    match raw {
        BrightnessSyncValue::Flag(true) => Ok(BrightnessChange::Sync(SyncSource::Auto)),
        BrightnessSyncValue::Flag(false) => {
            bail!("brightness sync cannot be false; omit sync or set sync = true / \"focused\" / \"internal\" / \"external\" / \"average\"")
        }
        BrightnessSyncValue::Source(text) => {
            let trimmed = text.trim();
            ensure!(
                !trimmed.is_empty(),
                "brightness sync source must not be empty"
            );
            let source = match trimmed.to_ascii_lowercase().as_str() {
                "auto" => SyncSource::Auto,
                "focused" => SyncSource::Focused,
                "internal" => SyncSource::Internal,
                "external" => SyncSource::External,
                "average" | "avg" => SyncSource::Average,
                _ => SyncSource::Display(trimmed.to_owned()),
            };
            Ok(BrightnessChange::Sync(source))
        }
    }
}

pub fn parse_brightness_target(raw: Option<&str>) -> Result<BrightnessTarget> {
    let Some(raw) = raw else {
        return Ok(BrightnessTarget::All);
    };
    let trimmed = raw.trim();
    ensure!(!trimmed.is_empty(), "brightness target must not be empty");
    Ok(match trimmed.to_ascii_lowercase().as_str() {
        "all" => BrightnessTarget::All,
        "focused" => BrightnessTarget::Focused,
        "internal" => BrightnessTarget::Internal,
        "external" => BrightnessTarget::External,
        _ => BrightnessTarget::Display(trimmed.to_owned()),
    })
}

fn resolve_action_fields(
    action: &str,
    cmd: Option<&str>,
    target: Option<&str>,
    delta: Option<&str>,
    set: Option<&BrightnessValue>,
    sync: Option<&BrightnessSyncValue>,
) -> Result<ActionSpec> {
    match action {
        "command" => {
            ensure!(
                target.is_none() && delta.is_none() && set.is_none() && sync.is_none(),
                "action = \"command\" does not accept target, delta, set, or sync"
            );
            let cmd = cmd
                .filter(|c| !c.trim().is_empty())
                .context("action = \"command\" requires a nonempty cmd")?;
            Ok(ActionSpec::Command {
                cmd: cmd.to_owned(),
            })
        }
        "brightness" => {
            ensure!(cmd.is_none(), "action = \"brightness\" does not accept cmd");
            let change = match (delta, set, sync) {
                (Some(delta), None, None) => parse_brightness_delta(delta)?,
                (None, Some(set), None) => parse_brightness_set(set)?,
                (None, None, Some(sync)) => parse_brightness_sync(sync)?,
                (None, None, None) => {
                    bail!("action = \"brightness\" requires one of delta (e.g. \"+10%\"), set (e.g. \"50%\"), or sync (e.g. true)")
                }
                _ => {
                    bail!("action = \"brightness\" accepts only one of delta, set, or sync")
                }
            };
            let target = parse_brightness_target(target)?;
            Ok(ActionSpec::Brightness { target, change })
        }
        other => bail!("unsupported action {other:?}; expected \"command\" or \"brightness\""),
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct GestureAction {
    pub action: String,
    #[serde(default)]
    pub cmd: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub delta: Option<String>,
    #[serde(default)]
    pub set: Option<BrightnessValue>,
    #[serde(default)]
    pub sync: Option<BrightnessSyncValue>,
}

impl GestureAction {
    fn command(cmd: impl Into<String>) -> Self {
        Self {
            action: "command".into(),
            cmd: Some(cmd.into()),
            target: None,
            delta: None,
            set: None,
            sync: None,
        }
    }

    pub fn resolve(&self) -> Result<ActionSpec> {
        resolve_action_fields(
            &self.action,
            self.cmd.as_deref(),
            self.target.as_deref(),
            self.delta.as_deref(),
            self.set.as_ref(),
            self.sync.as_ref(),
        )
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Recognition {
    pub join_ms: u64,
    pub swipe_distance: f32,
    pub tap_distance: f32,
    pub tap_ms: u64,
    pub double_tap_ms: u64,
    pub hold_ms: u64,
    pub step_distance: f32,
}

impl Default for Recognition {
    fn default() -> Self {
        Self {
            join_ms: 80,
            swipe_distance: 0.05,
            tap_distance: 0.02,
            tap_ms: 200,
            double_tap_ms: 300,
            hold_ms: 500,
            step_distance: 0.03,
        }
    }
}

impl Recognition {
    fn validate(&self) -> Result<()> {
        use anyhow::ensure;
        for (name, value) in [
            ("swipe_distance", self.swipe_distance),
            ("tap_distance", self.tap_distance),
            ("step_distance", self.step_distance),
        ] {
            ensure!(
                value.is_finite() && (0.001..=1.0).contains(&value),
                "{name} must be between 0.001 and 1"
            );
        }
        ensure!(
            (1..=1000).contains(&self.join_ms),
            "join_ms must be between 1 and 1000"
        );
        for (name, value) in [
            ("tap_ms", self.tap_ms),
            ("double_tap_ms", self.double_tap_ms),
            ("hold_ms", self.hold_ms),
        ] {
            ensure!(
                (1..=10000).contains(&value),
                "{name} must be between 1 and 10000"
            );
        }
        ensure!(
            self.join_ms <= self.tap_ms && self.join_ms <= self.hold_ms,
            "join_ms must not exceed tap_ms or hold_ms"
        );
        Ok(())
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub zone: Zone,
    pub fingers: u8,
    pub gesture: Gesture,
    pub action: String,
    #[serde(default)]
    pub cmd: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub delta: Option<String>,
    #[serde(default)]
    pub set: Option<BrightnessValue>,
    #[serde(default)]
    pub sync: Option<BrightnessSyncValue>,
    pub swipe_distance: Option<f32>,
    pub tap_distance: Option<f32>,
    pub tap_ms: Option<u64>,
    pub double_tap_ms: Option<u64>,
    pub hold_ms: Option<u64>,
    pub step_distance: Option<f32>,
}

impl Binding {
    fn resolve_action(&self) -> Result<ActionSpec> {
        resolve_action_fields(
            &self.action,
            self.cmd.as_deref(),
            self.target.as_deref(),
            self.delta.as_deref(),
            self.set.as_ref(),
            self.sync.as_ref(),
        )
    }

    fn resolve(&self, defaults: &Recognition) -> Option<(ActionSpec, Recognition)> {
        let action = self.resolve_action().ok()?;
        Some((action, self.settings(defaults)))
    }

    fn settings(&self, defaults: &Recognition) -> Recognition {
        Recognition {
            join_ms: defaults.join_ms,
            swipe_distance: self.swipe_distance.unwrap_or(defaults.swipe_distance),
            tap_distance: self.tap_distance.unwrap_or(defaults.tap_distance),
            tap_ms: self.tap_ms.unwrap_or(defaults.tap_ms),
            double_tap_ms: self.double_tap_ms.unwrap_or(defaults.double_tap_ms),
            hold_ms: self.hold_ms.unwrap_or(defaults.hold_ms),
            step_distance: self.step_distance.unwrap_or(defaults.step_distance),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct AppProfile {
    bindings: Vec<Binding>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct OsdConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_osd_backend")]
    pub backend: String,
    #[serde(default)]
    pub canonical_hints: Option<bool>,
    #[serde(default)]
    pub pipe_path: Option<String>,
}

fn default_osd_backend() -> String {
    "notify-send".to_string()
}

#[derive(Debug, Deserialize, Clone)]
pub struct Config {
    #[serde(default)]
    pub recognition: Recognition,
    #[serde(default)]
    pub brightness: BrightnessConfig,
    #[serde(default)]
    pub bindings: Vec<Binding>,
    #[serde(default)]
    pub apps: HashMap<String, AppProfile>,
    #[serde(default)]
    pub device: DeviceConfig,
    #[serde(default)]
    pub zones: ZonesConfig,
    #[serde(default)]
    pub gestures: HashMap<Zone, HashMap<Direction, GestureAction>>,
    #[serde(default)]
    pub osd: OsdConfig,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        DeviceConfig {
            path: default_device_path(),
        }
    }
}

impl Default for ZonesConfig {
    fn default() -> Self {
        ZonesConfig {
            left_width: default_zone_width(),
            right_width: default_zone_width(),
            top_height: default_zone_height(),
            bottom_height: default_zone_height(),
        }
    }
}

impl Default for OsdConfig {
    fn default() -> Self {
        OsdConfig {
            enabled: false,
            backend: default_osd_backend(),
            canonical_hints: None,
            pipe_path: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut gestures = HashMap::new();

        let mut left_gestures = HashMap::new();
        left_gestures.insert(
            Direction::Up,
            GestureAction::command("wpctl set-volume @DEFAULT_SINK@ 5%+"),
        );
        left_gestures.insert(
            Direction::Down,
            GestureAction::command("wpctl set-volume @DEFAULT_SINK@ 5%-"),
        );
        left_gestures.insert(
            Direction::Tap,
            GestureAction::command("wpctl set-mute @DEFAULT_SINK@ toggle"),
        );
        gestures.insert(Zone::Left, left_gestures);

        let mut right_gestures = HashMap::new();
        right_gestures.insert(
            Direction::Up,
            GestureAction::command("brightnessctl set 10%+"),
        );
        right_gestures.insert(
            Direction::Down,
            GestureAction::command("brightnessctl set 10%-"),
        );
        gestures.insert(Zone::Right, right_gestures);

        let mut top_gestures = HashMap::new();
        top_gestures.insert(
            Direction::Left,
            GestureAction::command("hyprctl dispatch 'hl.dsp.focus({ workspace = \"e-1\" })'"),
        );
        top_gestures.insert(
            Direction::Right,
            GestureAction::command("hyprctl dispatch 'hl.dsp.focus({ workspace = \"e+1\" })'"),
        );
        top_gestures.insert(
            Direction::Tap,
            GestureAction::command("hyprctl dispatch 'hl.dsp.workspace.toggle_special(\"magic\")'"),
        );
        gestures.insert(Zone::Top, top_gestures);

        let mut bottom_gestures = HashMap::new();
        bottom_gestures.insert(
            Direction::Left,
            GestureAction::command("playerctl previous"),
        );
        bottom_gestures.insert(Direction::Right, GestureAction::command("playerctl next"));
        bottom_gestures.insert(
            Direction::Tap,
            GestureAction::command("playerctl play-pause"),
        );
        gestures.insert(Zone::Bottom, bottom_gestures);

        Config {
            recognition: Recognition::default(),
            brightness: BrightnessConfig::default(),
            bindings: Vec::new(),
            apps: HashMap::new(),
            device: DeviceConfig::default(),
            zones: ZonesConfig::default(),
            gestures,
            osd: OsdConfig::default(),
        }
    }
}

pub fn get_config_path() -> PathBuf {
    if let Some(mut path) = dirs::config_dir() {
        path.push("bezel");
        path.push("config.toml");
        path
    } else {
        PathBuf::from("config.toml")
    }
}

pub fn load_config(path: &Path) -> Result<Config> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read config file at {:?}", path))?;
    let config: Config = toml::from_str(&content).context("Failed to parse config.toml")?;

    config.validate()?;
    Ok(config)
}

impl Config {
    pub fn has_focused_brightness(&self) -> bool {
        let is_focused = |spec: Result<ActionSpec>| {
            matches!(
                spec,
                Ok(ActionSpec::Brightness {
                    target: BrightnessTarget::Focused,
                    ..
                }) | Ok(ActionSpec::Brightness {
                    change: BrightnessChange::Sync(SyncSource::Focused),
                    ..
                })
            )
        };
        self.gestures
            .values()
            .flat_map(|g| g.values())
            .any(|a| is_focused(a.resolve()))
            || self.bindings.iter().any(|b| is_focused(b.resolve_action()))
            || self
                .apps
                .values()
                .flat_map(|p| &p.bindings)
                .any(|b| is_focused(b.resolve_action()))
    }

    pub fn app_binding(
        &self,
        app_id: &str,
        zone: Zone,
        fingers: u8,
        gesture: Gesture,
    ) -> Option<(ActionSpec, Recognition)> {
        self.apps
            .get(app_id)?
            .bindings
            .iter()
            .find(|b| b.zone == zone && b.fingers == fingers && b.gesture == gesture)
            .and_then(|binding| binding.resolve(&self.recognition))
    }

    pub fn binding(
        &self,
        zone: Zone,
        fingers: u8,
        gesture: Gesture,
    ) -> Option<(ActionSpec, Recognition)> {
        if let Some(b) = self
            .bindings
            .iter()
            .find(|b| b.zone == zone && b.fingers == fingers && b.gesture == gesture)
        {
            return b.resolve(&self.recognition);
        }
        if fingers != 1 {
            return None;
        }
        self.gestures
            .get(&zone)?
            .iter()
            .find(|(d, _)| Gesture::from(**d) == gesture)
            .and_then(|(_, action)| Some((action.resolve().ok()?, self.recognition.clone())))
    }

    pub fn validate(&self) -> Result<()> {
        self.recognition
            .validate()
            .context("Invalid recognition settings")?;
        self.brightness
            .validate()
            .context("Invalid brightness settings")?;
        for width in [
            self.zones.left_width,
            self.zones.right_width,
            self.zones.top_height,
            self.zones.bottom_height,
        ] {
            ensure!(
                width.is_finite() && (0.0..=0.5).contains(&width),
                "Zone widths must be between 0 and 0.5"
            );
        }
        for (zone, actions) in &self.gestures {
            for (direction, action) in actions {
                action
                    .resolve()
                    .with_context(|| format!("Invalid legacy gesture ({zone:?}, {direction:?})"))?;
            }
        }
        self.validate_bindings(&self.bindings)?;
        for (app_id, profile) in &self.apps {
            ensure!(
                !app_id.trim().is_empty(),
                "App profiles require a nonempty app ID"
            );
            self.validate_bindings(&profile.bindings)
                .with_context(|| format!("Invalid app profile {app_id:?}"))?;
        }
        Ok(())
    }

    fn validate_bindings(&self, bindings: &[Binding]) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for (index, b) in bindings.iter().enumerate() {
            let label = format!(
                "binding {} ({:?}, {} fingers, {:?})",
                index + 1,
                b.zone,
                b.fingers,
                b.gesture
            );
            ensure!((1..=4).contains(&b.fingers), "{label}: fingers must be 1–4");
            ensure!(
                seen.insert((b.zone, b.fingers, b.gesture)),
                "{label}: duplicate binding"
            );
            b.resolve_action().with_context(|| label.clone())?;
            let tap = matches!(b.gesture, Gesture::Tap | Gesture::DoubleTap);
            let hold = b.gesture == Gesture::Hold;
            let slide = matches!(
                b.gesture,
                Gesture::SlideUp | Gesture::SlideDown | Gesture::SlideLeft | Gesture::SlideRight
            );
            ensure!(
                b.tap_distance.is_none() || tap || hold,
                "{label}: tap_distance only applies to taps and holds"
            );
            ensure!(
                b.tap_ms.is_none() || tap,
                "{label}: tap_ms only applies to taps"
            );
            ensure!(
                b.double_tap_ms.is_none() || b.gesture == Gesture::DoubleTap,
                "{label}: double_tap_ms only applies to double taps"
            );
            ensure!(
                b.hold_ms.is_none() || hold,
                "{label}: hold_ms only applies to holds"
            );
            ensure!(
                b.step_distance.is_none() || slide,
                "{label}: step_distance only applies to slides"
            );
            ensure!(
                b.swipe_distance.is_none() || (!tap && !hold && !slide),
                "{label}: swipe_distance only applies to swipes"
            );
            b.settings(&self.recognition)
                .validate()
                .with_context(|| label)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_explicit_override() {
        let text = "[gestures.left.up]\naction='command'\ncmd='legacy'\n[[bindings]]\nzone='left'\nfingers=1\ngesture='swipe_up'\naction='command'\ncmd='override'\nswipe_distance=0.1\n";
        let c: Config = toml::from_str(text).unwrap();
        c.validate().unwrap();
        let (action, r) = c.binding(Zone::Left, 1, Gesture::SwipeUp).unwrap();
        assert_eq!(
            action,
            ActionSpec::Command {
                cmd: "override".into()
            }
        );
        assert_eq!(r.swipe_distance, 0.1);
        assert!(c.binding(Zone::Left, 2, Gesture::SwipeUp).is_none());
        let c: Config = toml::from_str(include_str!("../config.toml.example")).unwrap();
        c.validate().unwrap();
        assert!(c.binding(Zone::Left, 1, Gesture::SwipeUp).is_some());
        Config::default().validate().unwrap();
    }
    #[test]
    fn invalid_settings_and_bindings_are_rejected() {
        let binding =
            "[[bindings]]\nzone='left'\nfingers=2\ngesture='tap'\naction='command'\ncmd='true'\n";
        for text in [
            format!("{binding}{binding}"),
            binding.replace("fingers=2", "fingers=5"),
            format!("{binding}step_distance=0.1"),
            format!("{binding}tap_ms=0"),
            "[recognition]\nstep_distance=nan".into(),
            "[recognition]\nhold_ms=40".into(),
            "[zones]\nleft_width=-0.1".into(),
            binding.replace("cmd='true'", "cmd=''"),
            binding.replace("action='command'", "action='unknown'"),
            format!("{binding}target='all'"),
            format!("{binding}delta='+10%'"),
            "[brightness]\nmin=80\nmax=50".into(),
            "[brightness]\nmax=101".into(),
        ] {
            assert!(
                toml::from_str::<Config>(&text).unwrap().validate().is_err(),
                "{text}"
            );
        }
        assert!(toml::from_str::<Config>(&format!("{binding}unknown=1")).is_err());
    }

    #[test]
    fn brightness_bindings_and_validation() {
        let valid = r#"
[brightness]
min = 5
max = 95

[gestures.right.up]
action = "brightness"
delta = "+10%"

[[bindings]]
zone = "right"
fingers = 1
gesture = "slide_down"
action = "brightness"
delta = "5%-"

[[bindings]]
zone = "right"
fingers = 2
gesture = "swipe_up"
action = "brightness"
target = "focused"
delta = "+15"

[[bindings]]
zone = "right"
fingers = 2
gesture = "double_tap"
action = "brightness"
target = "DP-1"
set = "50%"

[[bindings]]
zone = "right"
fingers = 3
gesture = "tap"
action = "brightness"
target = "external"
set = 80

[[bindings]]
zone = "right"
fingers = 3
gesture = "double_tap"
action = "brightness"
sync = true

[[bindings]]
zone = "right"
fingers = 3
gesture = "hold"
action = "brightness"
sync = "average"
"#;
        let c: Config = toml::from_str(valid).unwrap();
        c.validate().unwrap();
        assert_eq!(c.brightness, BrightnessConfig { min: 5, max: 95 });
        assert!(c.has_focused_brightness());
        assert_eq!(
            c.binding(Zone::Right, 1, Gesture::SwipeUp).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::All,
                change: BrightnessChange::Delta(10),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 1, Gesture::SlideDown).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::All,
                change: BrightnessChange::Delta(-5),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 2, Gesture::SwipeUp).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::Focused,
                change: BrightnessChange::Delta(15),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 2, Gesture::DoubleTap).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::Display("DP-1".into()),
                change: BrightnessChange::Set(50),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 3, Gesture::Tap).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::External,
                change: BrightnessChange::Set(80),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 3, Gesture::DoubleTap).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::All,
                change: BrightnessChange::Sync(SyncSource::Auto),
            }
        );
        assert_eq!(
            c.binding(Zone::Right, 3, Gesture::Hold).unwrap().0,
            ActionSpec::Brightness {
                target: BrightnessTarget::All,
                change: BrightnessChange::Sync(SyncSource::Average),
            }
        );

        let base =
            "[[bindings]]\nzone='right'\nfingers=2\ngesture='swipe_up'\naction='brightness'\n";
        for invalid in [
            base.to_string(),
            format!("{base}delta='+10%'\nset='50%'"),
            format!("{base}delta='+10%'\nsync=true"),
            format!("{base}set='50%'\nsync='internal'"),
            format!("{base}sync=false"),
            format!("{base}sync='   '"),
            format!("{base}delta='+10%'\ncmd='true'"),
            format!("{base}delta='10%'"),
            format!("{base}delta='+0%'"),
            format!("{base}delta='+101%'"),
            format!("{base}delta='-abc'"),
            format!("{base}set='101%'"),
            format!("{base}set=105"),
            format!("{base}set='-10%'"),
            format!("{base}delta='+10%'\ntarget='   '"),
        ] {
            assert!(
                toml::from_str::<Config>(&invalid)
                    .unwrap()
                    .validate()
                    .is_err(),
                "expected error for:\n{invalid}"
            );
        }
    }

    #[test]
    fn app_profiles_reuse_binding_validation_and_scope_duplicates() {
        let binding =
            "zone='bottom'\nfingers=1\ngesture='swipe_right'\naction='command'\ncmd='true'\n";
        let firefox = format!("[[apps.firefox.bindings]]\n{binding}");
        let qualified_app = format!("[[apps.\"org.example.App\".bindings]]\n{binding}");
        let accepted = format!("[[bindings]]\n{binding}{firefox}{qualified_app}");
        toml::from_str::<Config>(&accepted)
            .unwrap()
            .validate()
            .unwrap();

        for invalid in [
            format!("{firefox}{firefox}"),
            firefox.replace("fingers=1", "fingers=5"),
        ] {
            let err = toml::from_str::<Config>(&invalid)
                .unwrap()
                .validate()
                .unwrap_err();
            assert!(err.to_string().contains("Invalid app profile \"firefox\""));
        }
    }
}
