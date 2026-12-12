use anyhow::{bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::time::timeout;
use tracing::{debug, info, warn};

use crate::config::{BrightnessChange, BrightnessConfig, BrightnessTarget, SyncSource};
use crate::focus::Compositor;

const BACKLIGHT_ROOT: &str = "/sys/class/backlight";
const DRM_ROOT: &str = "/sys/class/drm";
const BRIGHTNESSCTL_TIMEOUT: Duration = Duration::from_secs(3);
const DDCUTIL_TIMEOUT: Duration = Duration::from_secs(5);
const EXTERNAL_CACHE_TTL: Duration = Duration::from_secs(10);
const MISS_REDISCOVER_COOLDOWN: Duration = Duration::from_secs(5);

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayKind {
    Internal,
    External,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DisplayId {
    Internal(String),
    ExternalBus(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayInfo {
    pub id: DisplayId,
    pub connector: Option<String>,
    pub name: String,
    pub ddc_display: Option<u32>,
    pub sysfs_path: Option<PathBuf>,
}

impl DisplayInfo {
    pub fn kind(&self) -> DisplayKind {
        match self.id {
            DisplayId::Internal(_) => DisplayKind::Internal,
            DisplayId::ExternalBus(_) => DisplayKind::External,
        }
    }

    pub fn label(&self) -> String {
        match (&self.connector, &self.id) {
            (Some(conn), _) => format!("{conn} ({})", self.name),
            (None, DisplayId::Internal(dev)) => format!("backlight:{dev}"),
            (None, DisplayId::ExternalBus(bus)) => format!("{} (bus:{bus})", self.name),
        }
    }

    pub fn target_hint(&self) -> String {
        if let Some(conn) = &self.connector {
            return conn.clone();
        }
        match &self.id {
            DisplayId::Internal(dev) => format!("backlight:{dev}"),
            DisplayId::ExternalBus(bus) => self
                .ddc_display
                .map(|n| format!("ddc:{n}"))
                .unwrap_or_else(|| format!("bus:{bus}")),
        }
    }

    pub fn matches_selector(&self, selector: &str) -> bool {
        let sel = selector.trim();
        if sel.is_empty() {
            return false;
        }
        let lower = sel.to_ascii_lowercase();
        if let Some(dev) = lower.strip_prefix("backlight:") {
            return matches!(&self.id, DisplayId::Internal(name) if name.eq_ignore_ascii_case(dev));
        }
        if let Some(num) = lower.strip_prefix("ddc:") {
            return num
                .parse::<u32>()
                .ok()
                .is_some_and(|n| self.ddc_display == Some(n));
        }
        if let Some(bus) = lower.strip_prefix("bus:") {
            return bus
                .parse::<u32>()
                .ok()
                .is_some_and(|b| self.id == DisplayId::ExternalBus(b));
        }
        if self
            .connector
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(sel))
        {
            return true;
        }
        if matches!(&self.id, DisplayId::Internal(dev) if dev.eq_ignore_ascii_case(sel)) {
            return true;
        }
        self.name.to_ascii_lowercase().contains(&lower)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub current: u32,
    pub max: u32,
}

impl Level {
    pub fn percent(self) -> u8 {
        if self.max == 0 {
            return 0;
        }
        ((self.current as f64 / self.max as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryReport {
    pub displays: Vec<DisplayInfo>,
    pub ddcutil_missing: bool,
    pub ddcutil_error: Option<String>,
}

trait BrightnessBackend: Send + Sync + 'static {
    fn discover(&self) -> BoxFuture<'_, DiscoveryReport>;
    fn drm_fingerprint(&self) -> Vec<(String, String)>;
    fn read_level<'a>(&'a self, display: &'a DisplayInfo) -> BoxFuture<'a, Result<Level>>;
    fn write_percent<'a>(
        &'a self,
        display: &'a DisplayInfo,
        percent: u8,
        max: u32,
    ) -> BoxFuture<'a, Result<()>>;
}

struct RealBackend;

impl BrightnessBackend for RealBackend {
    fn discover(&self) -> BoxFuture<'_, DiscoveryReport> {
        Box::pin(async {
            let mut displays = discover_internal_at(Path::new(BACKLIGHT_ROOT));
            let drm_map = drm_i2c_connectors_at(Path::new(DRM_ROOT));
            let mut report = DiscoveryReport::default();

            match timeout(
                DDCUTIL_TIMEOUT,
                Command::new("ddcutil").arg("detect").output(),
            )
            .await
            {
                Ok(Ok(output)) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let external = parse_ddcutil_detect(&stdout, &drm_map);
                    if !output.status.success() && external.is_empty() {
                        let msg = stderr.trim();
                        if !msg.is_empty() {
                            report.ddcutil_error = Some(msg.to_owned());
                        } else {
                            report.ddcutil_error = Some(format!(
                                "ddcutil detect exited with status {}",
                                output.status
                            ));
                        }
                    }
                    displays.extend(external);
                }
                Ok(Err(err)) if err.kind() == ErrorKind::NotFound => {
                    report.ddcutil_missing = true;
                }
                Ok(Err(err)) => {
                    report.ddcutil_error = Some(format!("Failed to run ddcutil: {err}"));
                }
                Err(_) => {
                    report.ddcutil_error = Some("Timed out running ddcutil detect".to_owned());
                }
            }

            report.displays = displays;
            report
        })
    }

    fn drm_fingerprint(&self) -> Vec<(String, String)> {
        drm_status_fingerprint_at(Path::new(DRM_ROOT))
    }

    fn read_level<'a>(&'a self, display: &'a DisplayInfo) -> BoxFuture<'a, Result<Level>> {
        Box::pin(async move {
            match &display.id {
                DisplayId::Internal(dev) => {
                    if let Some(path) = &display.sysfs_path {
                        if let Ok(level) = read_sysfs_level(path) {
                            return Ok(level);
                        }
                    }
                    let output = timeout(
                        BRIGHTNESSCTL_TIMEOUT,
                        Command::new("brightnessctl")
                            .args(["-m", "-d", dev, "info"])
                            .output(),
                    )
                    .await
                    .context("Timed out running brightnessctl info")?
                    .context("Failed to execute brightnessctl")?;
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        bail!("brightnessctl info failed for {dev}: {}", stderr.trim());
                    }
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    parse_brightnessctl_info(&stdout).with_context(|| {
                        format!(
                            "Could not parse brightnessctl output for {dev}: {}",
                            stdout.trim()
                        )
                    })
                }
                DisplayId::ExternalBus(bus) => {
                    let bus_str = bus.to_string();
                    let output = timeout(
                        DDCUTIL_TIMEOUT,
                        Command::new("ddcutil")
                            .args(["--bus", &bus_str, "getvcp", "10", "--brief"])
                            .output(),
                    )
                    .await
                    .with_context(|| format!("Timed out reading brightness from bus {bus}"))?
                    .context("Failed to execute ddcutil")?;
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        bail!("ddcutil getvcp failed on bus {bus}: {}", stderr.trim());
                    }
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    parse_ddcutil_getvcp(&stdout).with_context(|| {
                        format!(
                            "Could not parse ddcutil getvcp output on bus {bus}: {}",
                            stdout.trim()
                        )
                    })
                }
            }
        })
    }

    fn write_percent<'a>(
        &'a self,
        display: &'a DisplayInfo,
        percent: u8,
        max: u32,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            match &display.id {
                DisplayId::Internal(dev) => {
                    let arg = format!("{percent}%");
                    match timeout(
                        BRIGHTNESSCTL_TIMEOUT,
                        Command::new("brightnessctl")
                            .args(["-d", dev, "set", &arg])
                            .output(),
                    )
                    .await
                    {
                        Ok(Ok(output)) if output.status.success() => Ok(()),
                        Ok(Ok(output)) => {
                            let stderr = String::from_utf8_lossy(&output.stderr);
                            bail!("brightnessctl set failed for {dev}: {}", stderr.trim());
                        }
                        Ok(Err(err)) if err.kind() == ErrorKind::NotFound => {
                            if let Some(path) = &display.sysfs_path {
                                let raw = percent_to_raw(percent, max);
                                tokio::fs::write(path.join("brightness"), format!("{raw}\n"))
                                    .await
                                    .with_context(|| {
                                        format!(
                                            "brightnessctl not found and direct sysfs write failed for {}",
                                            path.display()
                                        )
                                    })
                            } else {
                                bail!(
                                    "brightnessctl not found and no sysfs path available for {dev}"
                                );
                            }
                        }
                        Ok(Err(err)) => Err(err)
                            .with_context(|| format!("Failed to run brightnessctl for {dev}")),
                        Err(_) => bail!("Timed out running brightnessctl set for {dev}"),
                    }
                }
                DisplayId::ExternalBus(bus) => {
                    let bus_str = bus.to_string();
                    let vcp_value = percent_to_raw(percent, max).to_string();
                    let output = timeout(
                        DDCUTIL_TIMEOUT,
                        Command::new("ddcutil")
                            .args(["--bus", &bus_str, "setvcp", "10", &vcp_value, "--noverify"])
                            .output(),
                    )
                    .await
                    .with_context(|| format!("Timed out setting brightness on bus {bus}"))?
                    .context("Failed to execute ddcutil")?;
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        bail!("ddcutil setvcp failed on bus {bus}: {}", stderr.trim());
                    }
                    Ok(())
                }
            }
        })
    }
}

fn percent_to_raw(percent: u8, max: u32) -> u32 {
    let max = max.max(1);
    ((percent as f64 / 100.0) * max as f64)
        .round()
        .clamp(0.0, max as f64) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingOp {
    Delta(i16),
    Set(u8),
}

impl PendingOp {
    fn apply_bounds(self, bounds: BrightnessConfig) -> Self {
        match self {
            Self::Delta(d) => Self::Delta(d.clamp(-100, 100)),
            Self::Set(v) => Self::Set(v.clamp(bounds.min, bounds.max)),
        }
    }

    fn merge(&mut self, incoming: PendingOp, bounds: BrightnessConfig) {
        match (*self, incoming) {
            (_, Self::Set(v)) => {
                *self = Self::Set(v.clamp(bounds.min, bounds.max));
            }
            (Self::Delta(acc), Self::Delta(d)) => {
                *self = Self::Delta(acc.saturating_add(d).clamp(-100, 100));
            }
            (Self::Set(v), Self::Delta(d)) => {
                let next = (v as i16 + d).clamp(bounds.min as i16, bounds.max as i16) as u8;
                *self = Self::Set(next);
            }
        }
    }
}

struct WorkerState {
    display: DisplayInfo,
    pending: Option<(PendingOp, BrightnessConfig)>,
}

struct DisplayWorker {
    state: Mutex<WorkerState>,
    notify: Notify,
}

#[derive(Default)]
struct DisplayCache {
    displays: Vec<DisplayInfo>,
    discovered_at: Option<Instant>,
    drm_fingerprint: Vec<(String, String)>,
    dirty: bool,
    warned_ddcutil_missing: bool,
}

pub struct BrightnessController {
    backend: Arc<dyn BrightnessBackend>,
    cache: Arc<Mutex<DisplayCache>>,
    discover_lock: AsyncMutex<()>,
    workers: Mutex<HashMap<DisplayId, Arc<DisplayWorker>>>,
}

impl BrightnessController {
    pub fn new() -> Self {
        Self::with_backend(Arc::new(RealBackend))
    }

    fn with_backend(backend: Arc<dyn BrightnessBackend>) -> Self {
        Self {
            backend,
            cache: Arc::new(Mutex::new(DisplayCache::default())),
            discover_lock: AsyncMutex::new(()),
            workers: Mutex::new(HashMap::new()),
        }
    }

    pub async fn apply(
        &self,
        target: BrightnessTarget,
        change: BrightnessChange,
        bounds: BrightnessConfig,
        compositor: Option<&Compositor>,
    ) {
        let focused_output = if matches!(target, BrightnessTarget::Focused) {
            let Some(compositor) = compositor else {
                warn!("Brightness target 'focused' requires a Niri or Hyprland session");
                return;
            };
            match compositor.focused_output().await {
                Ok(Some(name)) => Some(name),
                Ok(None) => {
                    debug!("No focused output reported by compositor; skipping brightness update");
                    return;
                }
                Err(err) => {
                    warn!(%err, "Could not query focused monitor from compositor");
                    return;
                }
            }
        } else {
            None
        };

        let (all_displays, matched) = self
            .resolve_displays(&target, focused_output.as_deref())
            .await;
        if matched.is_empty() {
            match &target {
                BrightnessTarget::Focused => warn!(
                    "No controllable display matched focused output {:?}",
                    focused_output.as_deref().unwrap_or("")
                ),
                other => warn!("No controllable displays matched brightness target '{other}'"),
            }
            return;
        }

        match change {
            BrightnessChange::Delta(d) => {
                for display in matched {
                    self.enqueue(display, PendingOp::Delta(d), bounds);
                }
            }
            BrightnessChange::Set(v) => {
                for display in matched {
                    self.enqueue(display, PendingOp::Set(v), bounds);
                }
            }
            BrightnessChange::Sync(source) => {
                self.apply_sync(source, &all_displays, matched, bounds, compositor)
                    .await;
            }
        }
    }

    async fn apply_sync(
        &self,
        source: SyncSource,
        all_displays: &[DisplayInfo],
        matched: Vec<DisplayInfo>,
        bounds: BrightnessConfig,
        compositor: Option<&Compositor>,
    ) {
        let (ref_pct, source_id) = match &source {
            SyncSource::Average => {
                let mut sum: u32 = 0;
                let mut count: u32 = 0;
                for display in &matched {
                    match self.backend.read_level(display).await {
                        Ok(lvl) => {
                            sum += lvl.percent() as u32;
                            count += 1;
                        }
                        Err(err) => {
                            let label = display.label();
                            warn!(display = %label, %err, "Skipping unreadable display in brightness sync average");
                        }
                    }
                }
                if count == 0 {
                    warn!("Could not read brightness from any display to compute sync average");
                    return;
                }
                let avg = ((sum as f64 / count as f64).round().clamp(0.0, 100.0)) as u8;
                (avg, None)
            }
            _ => {
                let ref_display = match &source {
                    SyncSource::Auto => {
                        let focused = match compositor {
                            Some(comp) => comp.focused_output().await.ok().flatten(),
                            None => None,
                        };
                        focused
                            .as_deref()
                            .and_then(|out| {
                                select_displays(all_displays, &BrightnessTarget::Focused, Some(out))
                                    .into_iter()
                                    .next()
                            })
                            .or_else(|| {
                                all_displays
                                    .iter()
                                    .find(|d| d.kind() == DisplayKind::Internal)
                                    .cloned()
                            })
                            .or_else(|| matched.first().cloned())
                    }
                    SyncSource::Focused => {
                        let Some(comp) = compositor else {
                            warn!("Brightness sync 'focused' requires a Niri or Hyprland session");
                            return;
                        };
                        let output = match comp.focused_output().await {
                            Ok(Some(out)) => out,
                            Ok(None) => {
                                debug!("No focused output reported; skipping brightness sync");
                                return;
                            }
                            Err(err) => {
                                warn!(%err, "Could not query focused monitor for brightness sync");
                                return;
                            }
                        };
                        select_displays(all_displays, &BrightnessTarget::Focused, Some(&output))
                            .into_iter()
                            .next()
                    }
                    SyncSource::Internal => {
                        select_displays(all_displays, &BrightnessTarget::Internal, None)
                            .into_iter()
                            .next()
                    }
                    SyncSource::External => {
                        select_displays(all_displays, &BrightnessTarget::External, None)
                            .into_iter()
                            .next()
                    }
                    SyncSource::Display(selector) => select_displays(
                        all_displays,
                        &BrightnessTarget::Display(selector.clone()),
                        None,
                    )
                    .into_iter()
                    .next(),
                    SyncSource::Average => unreachable!(),
                };

                let Some(ref_display) = ref_display else {
                    warn!("No controllable display matched brightness sync source '{source}'");
                    return;
                };
                match self.backend.read_level(&ref_display).await {
                    Ok(lvl) => (lvl.percent(), Some(ref_display.id)),
                    Err(err) => {
                        let label = ref_display.label();
                        warn!(display = %label, %err, "Failed to read reference display brightness for sync");
                        return;
                    }
                }
            }
        };

        let clamped = ref_pct.clamp(bounds.min, bounds.max);
        info!(
            source = %source,
            percent = clamped,
            targets = matched.len(),
            "Syncing display brightness"
        );
        for display in matched {
            if source_id.as_ref() == Some(&display.id) && clamped == ref_pct {
                continue;
            }
            self.enqueue(display, PendingOp::Set(clamped), bounds);
        }
    }

    async fn resolve_displays(
        &self,
        target: &BrightnessTarget,
        focused_output: Option<&str>,
    ) -> (Vec<DisplayInfo>, Vec<DisplayInfo>) {
        let fingerprint = self.backend.drm_fingerprint();
        let needs_initial = {
            let cache = self.cache.lock().unwrap();
            cache.discovered_at.is_none() || cache.dirty || cache.drm_fingerprint != fingerprint
        };

        if needs_initial {
            self.refresh_displays(fingerprint).await;
        }

        let displays = { self.cache.lock().unwrap().displays.clone() };
        let matched = select_displays(&displays, target, focused_output);
        if !matched.is_empty() {
            return (displays, matched);
        }

        let can_retry = {
            let cache = self.cache.lock().unwrap();
            cache
                .discovered_at
                .is_none_or(|t| t.elapsed() >= MISS_REDISCOVER_COOLDOWN)
        };
        if can_retry {
            let fresh_fp = self.backend.drm_fingerprint();
            self.refresh_displays(fresh_fp).await;
            let displays = { self.cache.lock().unwrap().displays.clone() };
            let matched = select_displays(&displays, target, focused_output);
            return (displays, matched);
        }

        (displays, Vec::new())
    }

    async fn refresh_displays(&self, fingerprint: Vec<(String, String)>) {
        let _guard = self.discover_lock.lock().await;
        {
            let cache = self.cache.lock().unwrap();
            if cache.discovered_at.is_some()
                && !cache.dirty
                && cache.drm_fingerprint == fingerprint
                && cache
                    .discovered_at
                    .is_some_and(|t| t.elapsed() < MISS_REDISCOVER_COOLDOWN)
            {
                return;
            }
        }

        let report = self.backend.discover().await;
        let mut cache = self.cache.lock().unwrap();
        if report.ddcutil_missing && !cache.warned_ddcutil_missing {
            warn!("ddcutil is not installed; external monitor brightness control is unavailable");
            cache.warned_ddcutil_missing = true;
        }
        if let Some(err) = report.ddcutil_error {
            warn!("External monitor discovery issue: {err}");
        }
        debug!(
            count = report.displays.len(),
            "Discovered controllable displays"
        );
        cache.displays = report.displays;
        cache.discovered_at = Some(Instant::now());
        cache.drm_fingerprint = fingerprint;
        cache.dirty = false;
    }

    fn enqueue(&self, display: DisplayInfo, op: PendingOp, bounds: BrightnessConfig) {
        let worker = {
            let mut workers = self.workers.lock().unwrap();
            if let Some(existing) = workers.get(&display.id) {
                Arc::clone(existing)
            } else {
                let worker = Arc::new(DisplayWorker {
                    state: Mutex::new(WorkerState {
                        display: display.clone(),
                        pending: None,
                    }),
                    notify: Notify::new(),
                });
                workers.insert(display.id.clone(), Arc::clone(&worker));
                tokio::spawn(run_display_worker(
                    Arc::clone(&worker),
                    Arc::clone(&self.backend),
                    Arc::clone(&self.cache),
                ));
                worker
            }
        };

        {
            let mut state = worker.state.lock().unwrap();
            state.display = display;
            match &mut state.pending {
                Some((existing_op, existing_bounds)) => {
                    existing_op.merge(op, bounds);
                    *existing_bounds = bounds;
                }
                None => {
                    state.pending = Some((op.apply_bounds(bounds), bounds));
                }
            }
        }
        worker.notify.notify_one();
    }
}

async fn run_display_worker(
    worker: Arc<DisplayWorker>,
    backend: Arc<dyn BrightnessBackend>,
    cache: Arc<Mutex<DisplayCache>>,
) {
    let mut cached_level: Option<(u8, u32, Instant)> = None;

    loop {
        let next = {
            let mut state = worker.state.lock().unwrap();
            state
                .pending
                .take()
                .map(|(op, bounds)| (state.display.clone(), op, bounds))
        };

        let Some((target_display, op, bounds)) = next else {
            worker.notify.notified().await;
            continue;
        };

        let is_external = target_display.kind() == DisplayKind::External;
        let cached = cached_level
            .filter(|(_, _, fetched)| is_external && fetched.elapsed() < EXTERNAL_CACHE_TTL);

        let (current_pct, max) = match (op, cached) {
            (PendingOp::Set(_), Some((pct, max, _))) => (Some(pct), max),
            (PendingOp::Delta(_), Some((pct, max, _))) => (Some(pct), max),
            _ => match backend.read_level(&target_display).await {
                Ok(level) => (Some(level.percent()), level.max),
                Err(err) => {
                    let display_label = target_display.label();
                    if let PendingOp::Set(_) = op {
                        debug!(
                            display = %display_label,
                            %err,
                            "Could not read current brightness before absolute set; assuming max=100"
                        );
                        (None, 100)
                    } else {
                        warn!(
                            display = %display_label,
                            %err,
                            "Failed to read brightness"
                        );
                        cached_level = None;
                        cache.lock().unwrap().dirty = true;
                        continue;
                    }
                }
            },
        };

        let target_pct = match op {
            PendingOp::Delta(0) => continue,
            PendingOp::Delta(delta) => {
                let base = current_pct.unwrap_or(0) as i16;
                (base + delta).clamp(bounds.min as i16, bounds.max as i16) as u8
            }
            PendingOp::Set(val) => val.clamp(bounds.min, bounds.max),
        };

        let display_label = target_display.label();
        if current_pct == Some(target_pct) {
            cached_level = Some((target_pct, max, Instant::now()));
            debug!(
                display = %display_label,
                percent = target_pct,
                "Brightness already at target"
            );
            continue;
        }

        match backend
            .write_percent(&target_display, target_pct, max)
            .await
        {
            Ok(()) => {
                cached_level = Some((target_pct, max, Instant::now()));
                info!(
                    display = %display_label,
                    percent = target_pct,
                    "Updated display brightness"
                );
            }
            Err(err) => {
                warn!(
                    display = %display_label,
                    percent = target_pct,
                    %err,
                    "Failed to set display brightness"
                );
                cached_level = None;
                cache.lock().unwrap().dirty = true;
            }
        }
    }
}

pub fn select_displays(
    displays: &[DisplayInfo],
    target: &BrightnessTarget,
    focused_output: Option<&str>,
) -> Vec<DisplayInfo> {
    match target {
        BrightnessTarget::All => displays.to_vec(),
        BrightnessTarget::Internal => displays
            .iter()
            .filter(|d| d.kind() == DisplayKind::Internal)
            .cloned()
            .collect(),
        BrightnessTarget::External => displays
            .iter()
            .filter(|d| d.kind() == DisplayKind::External)
            .cloned()
            .collect(),
        BrightnessTarget::Focused => {
            let Some(output) = focused_output else {
                return Vec::new();
            };
            displays
                .iter()
                .filter(|d| {
                    d.connector
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(output))
                })
                .cloned()
                .collect()
        }
        BrightnessTarget::Display(selector) => displays
            .iter()
            .filter(|d| d.matches_selector(selector))
            .cloned()
            .collect(),
    }
}

pub fn strip_card_prefix(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("card")?;
    let dash = rest.find('-')?;
    if dash == 0 || !rest[..dash].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let connector = &rest[dash + 1..];
    (!connector.is_empty()).then_some(connector)
}

pub fn discover_internal_at(backlight_root: &Path) -> Vec<DisplayInfo> {
    let Ok(entries) = std::fs::read_dir(backlight_root) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();

    let mut out = Vec::new();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if read_sysfs_level(&path).is_err() {
            continue;
        }
        let connector = std::fs::read_link(path.join("device"))
            .ok()
            .and_then(|target| {
                target
                    .file_name()
                    .and_then(|f| f.to_str())
                    .and_then(strip_card_prefix)
                    .map(str::to_owned)
            });
        out.push(DisplayInfo {
            id: DisplayId::Internal(name.to_owned()),
            connector,
            name: name.to_owned(),
            ddc_display: None,
            sysfs_path: Some(path),
        });
    }
    out
}

fn read_sysfs_level(path: &Path) -> Result<Level> {
    let current: u32 = std::fs::read_to_string(path.join("brightness"))
        .with_context(|| format!("Failed to read {}/brightness", path.display()))?
        .trim()
        .parse()
        .context("Invalid sysfs brightness value")?;
    let max: u32 = std::fs::read_to_string(path.join("max_brightness"))
        .with_context(|| format!("Failed to read {}/max_brightness", path.display()))?
        .trim()
        .parse()
        .context("Invalid sysfs max_brightness value")?;
    if max == 0 {
        bail!("sysfs max_brightness is 0");
    }
    Ok(Level { current, max })
}

pub fn drm_i2c_connectors_at(drm_root: &Path) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let Ok(entries) = std::fs::read_dir(drm_root) else {
        return map;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(connector) = strip_card_prefix(dir_name) else {
            continue;
        };
        if let Ok(link) = std::fs::read_link(path.join("ddc")) {
            if let Some(bus) = link
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("i2c-"))
                .and_then(|n| n.parse::<u32>().ok())
            {
                map.entry(bus).or_insert_with(|| connector.to_owned());
                continue;
            }
        }
        if let Ok(children) = std::fs::read_dir(&path) {
            for child in children.flatten() {
                if let Some(bus) = child
                    .file_name()
                    .to_str()
                    .and_then(|n| n.strip_prefix("i2c-"))
                    .and_then(|n| n.parse::<u32>().ok())
                {
                    map.entry(bus).or_insert_with(|| connector.to_owned());
                }
            }
        }
    }
    map
}

pub fn drm_status_fingerprint_at(drm_root: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(drm_root) else {
        return Vec::new();
    };
    let mut statuses = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if strip_card_prefix(dir_name).is_none() {
            continue;
        }
        if let Ok(status) = std::fs::read_to_string(path.join("status")) {
            statuses.push((dir_name.to_owned(), status.trim().to_owned()));
        }
    }
    statuses.sort();
    statuses
}

pub fn parse_ddcutil_detect(output: &str, drm_map: &HashMap<u32, String>) -> Vec<DisplayInfo> {
    let mut displays = Vec::new();
    let mut seen_buses = HashSet::new();

    let mut current_num: Option<u32> = None;
    let mut current_bus: Option<u32> = None;
    let mut current_connector: Option<String> = None;
    let mut current_model: Option<String> = None;
    let mut in_valid = false;

    let flush = |displays: &mut Vec<DisplayInfo>,
                 seen_buses: &mut HashSet<u32>,
                 num: &mut Option<u32>,
                 bus: &mut Option<u32>,
                 connector: &mut Option<String>,
                 model: &mut Option<String>| {
        if let (Some(n), Some(b)) = (*num, *bus) {
            if seen_buses.insert(b) {
                let conn = connector.take().or_else(|| drm_map.get(&b).cloned());
                let name = model
                    .take()
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| format!("Display {n}"));
                displays.push(DisplayInfo {
                    id: DisplayId::ExternalBus(b),
                    connector: conn,
                    name,
                    ddc_display: Some(n),
                    sysfs_path: None,
                });
            }
        }
        *num = None;
        *bus = None;
        *connector = None;
        *model = None;
    };

    for line in output.lines() {
        let is_top_level = !line.starts_with(char::is_whitespace) && !line.trim().is_empty();
        if is_top_level {
            if in_valid {
                flush(
                    &mut displays,
                    &mut seen_buses,
                    &mut current_num,
                    &mut current_bus,
                    &mut current_connector,
                    &mut current_model,
                );
            }
            if let Some(rest) = line.strip_prefix("Display ") {
                current_num = rest.split_whitespace().next().and_then(|s| s.parse().ok());
                in_valid = current_num.is_some();
            } else {
                in_valid = false;
            }
            continue;
        }
        if !in_valid {
            continue;
        }
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("I2C bus:") {
            if let Some(bus_str) = rest.trim().strip_prefix("/dev/i2c-") {
                current_bus = bus_str.trim().parse().ok();
            }
        } else if let Some(rest) = trimmed.strip_prefix("DRM connector:") {
            let raw = rest.trim();
            if !raw.is_empty() {
                current_connector = Some(strip_card_prefix(raw).unwrap_or(raw).to_owned());
            }
        } else if let Some(rest) = trimmed.strip_prefix("Model:") {
            let name = rest.trim();
            if !name.is_empty() {
                current_model = Some(name.to_owned());
            }
        } else if let Some(rest) = trimmed.strip_prefix("Monitor:") {
            // Brief format: MFG:MODEL:SERIAL
            let parts: Vec<_> = rest.trim().split(':').collect();
            if parts.len() >= 2 && !parts[1].trim().is_empty() {
                current_model = Some(parts[1].trim().to_owned());
            }
        }
    }

    if in_valid {
        flush(
            &mut displays,
            &mut seen_buses,
            &mut current_num,
            &mut current_bus,
            &mut current_connector,
            &mut current_model,
        );
    }

    displays
}

pub fn parse_ddcutil_getvcp(output: &str) -> Option<Level> {
    for line in output.lines() {
        let trimmed = line.trim();
        // Brief format: "VCP 10 C 50 100"
        if let Some(rest) = trimmed.strip_prefix("VCP ") {
            let parts: Vec<_> = rest.split_whitespace().collect();
            if parts.len() >= 4
                && (parts[0].eq_ignore_ascii_case("10") || parts[0].eq_ignore_ascii_case("0x10"))
                && parts[1] == "C"
            {
                let current: u32 = parts[2].parse().ok()?;
                let max: u32 = parts[3].parse().ok()?;
                if max > 0 {
                    return Some(Level { current, max });
                }
            }
        }
        // Standard format: "VCP code 0x10 (Brightness): current value = 50, max value = 100"
        if trimmed.contains("current value") && trimmed.contains("max value") {
            let cur_part = trimmed.split("current value").nth(1)?;
            let current: u32 = cur_part
                .split('=')
                .nth(1)?
                .split(',')
                .next()?
                .trim()
                .parse()
                .ok()?;
            let max_part = trimmed.split("max value").nth(1)?;
            let max: u32 = max_part
                .split('=')
                .nth(1)?
                .split(|c: char| !c.is_ascii_digit())
                .find(|s| !s.is_empty())?
                .parse()
                .ok()?;
            if max > 0 {
                return Some(Level { current, max });
            }
        }
    }
    None
}

pub fn parse_brightnessctl_info(output: &str) -> Option<Level> {
    // Machine-readable format: "intel_backlight,backlight,48000,50%,96000"
    let line = output.lines().find(|l| !l.trim().is_empty())?;
    let parts: Vec<_> = line.trim().split(',').collect();
    if parts.len() < 5 {
        return None;
    }
    let current: u32 = parts[2].trim().parse().ok()?;
    let max: u32 = parts[4].trim().parse().ok()?;
    (max > 0).then_some(Level { current, max })
}

pub async fn list_displays() -> Result<()> {
    let backend = RealBackend;
    let report = backend.discover().await;

    if report.displays.is_empty() {
        println!("No controllable displays found.");
    } else {
        for display in &report.displays {
            let kind = match display.kind() {
                DisplayKind::Internal => "internal",
                DisplayKind::External => "external",
            };
            let connector = display.connector.as_deref().unwrap_or("-");
            let source = match &display.id {
                DisplayId::Internal(dev) => format!("backlight:{dev}"),
                DisplayId::ExternalBus(bus) => format!("/dev/i2c-{bus}"),
            };
            let level = match backend.read_level(display).await {
                Ok(lvl) => format!("{}%", lvl.percent()),
                Err(_) => "unknown".to_owned(),
            };
            println!(
                "{kind}\t{connector}\t{source}\t{level}\t{}\t(target = \"{}\")",
                display.name,
                display.target_hint()
            );
        }
    }

    if report.ddcutil_missing {
        eprintln!(
            "Note: ddcutil was not found; install ddcutil to detect and control external monitors."
        );
    } else if let Some(err) = report.ddcutil_error {
        eprintln!("Note: ddcutil reported an error while scanning external monitors: {err}");
        eprintln!(
            "Ensure the i2c-dev kernel module is loaded and your user has access to /dev/i2c-* (e.g. the i2c group)."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_ddcutil_detect_v2_and_skips_invalid_displays() {
        let sample = "\
Invalid display
   I2C bus:  /dev/i2c-2
   DRM connector:           card1-eDP-1
   EDID synopsis:
      Mfg id:               AUO
      Model:                Laptop Panel
   DDC communication failed

Display 1
   I2C bus:  /dev/i2c-4
   DRM connector:           card1-DP-1
   EDID synopsis:
      Mfg id:               DEL - Dell Inc.
      Model:                DELL U2723QE
   VCP version:         2.1

Display 2
   I2C bus:  /dev/i2c-6
   EDID synopsis:
      Model:                LG UltraGear
";
        let mut drm_map = HashMap::new();
        drm_map.insert(6, "HDMI-A-1".to_owned());

        let displays = parse_ddcutil_detect(sample, &drm_map);
        assert_eq!(displays.len(), 2);
        assert_eq!(displays[0].id, DisplayId::ExternalBus(4));
        assert_eq!(displays[0].connector.as_deref(), Some("DP-1"));
        assert_eq!(displays[0].name, "DELL U2723QE");
        assert_eq!(displays[0].ddc_display, Some(1));

        assert_eq!(displays[1].id, DisplayId::ExternalBus(6));
        assert_eq!(displays[1].connector.as_deref(), Some("HDMI-A-1"));
        assert_eq!(displays[1].name, "LG UltraGear");
        assert_eq!(displays[1].ddc_display, Some(2));
    }

    #[test]
    fn parses_ddcutil_getvcp_brief_and_verbose() {
        assert_eq!(
            parse_ddcutil_getvcp("VCP 10 C 42 100\n"),
            Some(Level {
                current: 42,
                max: 100
            })
        );
        assert_eq!(
            parse_ddcutil_getvcp(
                "VCP code 0x10 (Brightness                    ): current value =   128, max value =   255\n"
            ),
            Some(Level {
                current: 128,
                max: 255
            })
        );
        assert_eq!(
            parse_brightnessctl_info("intel_backlight,backlight,48000,50%,96000\n"),
            Some(Level {
                current: 48000,
                max: 96000
            })
        );
    }

    #[test]
    fn selects_displays_by_all_kind_focused_and_specific_selectors() {
        let displays = vec![
            DisplayInfo {
                id: DisplayId::Internal("intel_backlight".into()),
                connector: Some("eDP-1".into()),
                name: "intel_backlight".into(),
                ddc_display: None,
                sysfs_path: None,
            },
            DisplayInfo {
                id: DisplayId::ExternalBus(4),
                connector: Some("DP-1".into()),
                name: "DELL U2723QE".into(),
                ddc_display: Some(1),
                sysfs_path: None,
            },
            DisplayInfo {
                id: DisplayId::ExternalBus(6),
                connector: Some("HDMI-A-1".into()),
                name: "LG UltraGear".into(),
                ddc_display: Some(2),
                sysfs_path: None,
            },
        ];

        assert_eq!(
            select_displays(&displays, &BrightnessTarget::All, None).len(),
            3
        );
        assert_eq!(
            select_displays(&displays, &BrightnessTarget::Internal, None)
                .into_iter()
                .map(|d| d.id)
                .collect::<Vec<_>>(),
            vec![DisplayId::Internal("intel_backlight".into())]
        );
        assert_eq!(
            select_displays(&displays, &BrightnessTarget::External, None).len(),
            2
        );
        assert_eq!(
            select_displays(&displays, &BrightnessTarget::Focused, Some("dp-1"))
                .into_iter()
                .map(|d| d.id)
                .collect::<Vec<_>>(),
            vec![DisplayId::ExternalBus(4)]
        );
        for (selector, expected) in [
            ("eDP-1", DisplayId::Internal("intel_backlight".into())),
            (
                "backlight:intel_backlight",
                DisplayId::Internal("intel_backlight".into()),
            ),
            ("HDMI-A-1", DisplayId::ExternalBus(6)),
            ("ddc:1", DisplayId::ExternalBus(4)),
            ("bus:6", DisplayId::ExternalBus(6)),
            ("ultragear", DisplayId::ExternalBus(6)),
        ] {
            let matched =
                select_displays(&displays, &BrightnessTarget::Display(selector.into()), None);
            assert_eq!(matched.len(), 1, "selector={selector}");
            assert_eq!(matched[0].id, expected, "selector={selector}");
        }
    }

    #[test]
    fn discovers_internal_backlight_and_drm_fingerprint_from_sysfs() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("bezel-bl-{}-{now}", std::process::id()));
        let bl = root.join("backlight/intel_backlight");
        let drm_edp = root.join("drm/card1-eDP-1");
        let drm_dp = root.join("drm/card1-DP-1");
        std::fs::create_dir_all(&bl).unwrap();
        std::fs::create_dir_all(&drm_edp).unwrap();
        std::fs::create_dir_all(&drm_dp).unwrap();
        std::fs::write(bl.join("brightness"), "500\n").unwrap();
        std::fs::write(bl.join("max_brightness"), "1000\n").unwrap();
        std::os::unix::fs::symlink(&drm_edp, bl.join("device")).unwrap();
        std::fs::write(drm_edp.join("status"), "connected\n").unwrap();
        std::fs::write(drm_dp.join("status"), "connected\n").unwrap();
        std::os::unix::fs::symlink("/sys/bus/i2c/devices/i2c-5", drm_dp.join("ddc")).unwrap();

        let internal = discover_internal_at(&root.join("backlight"));
        assert_eq!(internal.len(), 1);
        assert_eq!(internal[0].connector.as_deref(), Some("eDP-1"));
        assert_eq!(read_sysfs_level(&bl).unwrap().percent(), 50);

        let drm_map = drm_i2c_connectors_at(&root.join("drm"));
        assert_eq!(drm_map.get(&5).map(String::as_str), Some("DP-1"));

        let fp1 = drm_status_fingerprint_at(&root.join("drm"));
        std::fs::write(drm_dp.join("status"), "disconnected\n").unwrap();
        let fp2 = drm_status_fingerprint_at(&root.join("drm"));
        assert_ne!(fp1, fp2);

        let _ = std::fs::remove_dir_all(&root);
    }

    struct MockBackend {
        displays: Mutex<Vec<DisplayInfo>>,
        levels: Mutex<HashMap<DisplayId, u8>>,
        writes: Mutex<Vec<(DisplayId, u8)>>,
        in_flight: Mutex<HashMap<DisplayId, usize>>,
        max_concurrent_same_display: AtomicUsize,
        write_delay: Duration,
    }

    impl MockBackend {
        fn new(
            displays: Vec<DisplayInfo>,
            levels: HashMap<DisplayId, u8>,
            write_delay: Duration,
        ) -> Self {
            Self {
                displays: Mutex::new(displays),
                levels: Mutex::new(levels),
                writes: Mutex::new(Vec::new()),
                in_flight: Mutex::new(HashMap::new()),
                max_concurrent_same_display: AtomicUsize::new(0),
                write_delay,
            }
        }
    }

    impl BrightnessBackend for MockBackend {
        fn discover(&self) -> BoxFuture<'_, DiscoveryReport> {
            let displays = self.displays.lock().unwrap().clone();
            Box::pin(async move {
                DiscoveryReport {
                    displays,
                    ..Default::default()
                }
            })
        }

        fn drm_fingerprint(&self) -> Vec<(String, String)> {
            vec![("card1-eDP-1".into(), "connected".into())]
        }

        fn read_level<'a>(&'a self, display: &'a DisplayInfo) -> BoxFuture<'a, Result<Level>> {
            let current = *self.levels.lock().unwrap().get(&display.id).unwrap_or(&50) as u32;
            Box::pin(async move { Ok(Level { current, max: 100 }) })
        }

        fn write_percent<'a>(
            &'a self,
            display: &'a DisplayInfo,
            percent: u8,
            _max: u32,
        ) -> BoxFuture<'a, Result<()>> {
            let id = display.id.clone();
            let delay = self.write_delay;
            Box::pin(async move {
                {
                    let mut in_flight = self.in_flight.lock().unwrap();
                    let count = in_flight.entry(id.clone()).or_insert(0);
                    *count += 1;
                    self.max_concurrent_same_display
                        .fetch_max(*count, Ordering::SeqCst);
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                {
                    let mut levels = self.levels.lock().unwrap();
                    levels.insert(id.clone(), percent);
                    self.writes.lock().unwrap().push((id.clone(), percent));
                    let mut in_flight = self.in_flight.lock().unwrap();
                    if let Some(count) = in_flight.get_mut(&id) {
                        *count -= 1;
                    }
                }
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn coalesces_rapid_slides_and_serializes_per_display() {
        let internal = DisplayInfo {
            id: DisplayId::Internal("intel_backlight".into()),
            connector: Some("eDP-1".into()),
            name: "intel_backlight".into(),
            ddc_display: None,
            sysfs_path: None,
        };
        let external = DisplayInfo {
            id: DisplayId::ExternalBus(4),
            connector: Some("DP-1".into()),
            name: "DELL U2723QE".into(),
            ddc_display: Some(1),
            sysfs_path: None,
        };
        let mut levels = HashMap::new();
        levels.insert(internal.id.clone(), 40);
        levels.insert(external.id.clone(), 60);

        let backend = Arc::new(MockBackend::new(
            vec![internal.clone(), external.clone()],
            levels,
            Duration::from_millis(40),
        ));
        let controller = BrightnessController::with_backend(backend.clone());
        let bounds = BrightnessConfig { min: 5, max: 95 };

        // Prime discovery, then burst 5 slide steps of +5% to all displays.
        for _ in 0..5 {
            controller
                .apply(
                    BrightnessTarget::All,
                    BrightnessChange::Delta(5),
                    bounds,
                    None,
                )
                .await;
        }
        // Wait for workers to drain.
        tokio::time::sleep(Duration::from_millis(160)).await;

        assert_eq!(
            backend.max_concurrent_same_display.load(Ordering::SeqCst),
            1
        );
        let levels = backend.levels.lock().unwrap().clone();
        assert_eq!(levels[&internal.id], 65);
        assert_eq!(levels[&external.id], 85);

        // Fewer than 5 writes per display because rapid bursts coalesced while write #1 was in-flight.
        {
            let writes = backend.writes.lock().unwrap();
            let ext_writes = writes.iter().filter(|(id, _)| *id == external.id).count();
            assert!(
                ext_writes <= 2,
                "expected coalesced writes, got {ext_writes}: {writes:?}"
            );
        }

        // Set overrides and clamps to bounds.
        controller
            .apply(
                BrightnessTarget::Display("DP-1".into()),
                BrightnessChange::Set(100),
                bounds,
                None,
            )
            .await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(backend.levels.lock().unwrap()[&external.id], 95);
    }

    #[tokio::test]
    async fn syncs_monitors_to_reference_or_average_brightness() {
        let internal = DisplayInfo {
            id: DisplayId::Internal("intel_backlight".into()),
            connector: Some("eDP-1".into()),
            name: "intel_backlight".into(),
            ddc_display: None,
            sysfs_path: None,
        };
        let external = DisplayInfo {
            id: DisplayId::ExternalBus(2),
            connector: Some("HDMI-A-1".into()),
            name: "BenQ GW2790T".into(),
            ddc_display: Some(1),
            sysfs_path: None,
        };
        let mut levels = HashMap::new();
        levels.insert(internal.id.clone(), 30);
        levels.insert(external.id.clone(), 70);

        let backend = Arc::new(MockBackend::new(
            vec![internal.clone(), external.clone()],
            levels,
            Duration::from_millis(10),
        ));
        let controller = BrightnessController::with_backend(backend.clone());
        let bounds = BrightnessConfig::default();

        // Auto sync without compositor falls back to internal display (30%).
        controller
            .apply(
                BrightnessTarget::All,
                BrightnessChange::Sync(SyncSource::Auto),
                bounds,
                None,
            )
            .await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(backend.levels.lock().unwrap()[&internal.id], 30);
        assert_eq!(backend.levels.lock().unwrap()[&external.id], 30);

        // Set external to 80%, then sync using average -> (30 + 80) / 2 = 55%.
        backend
            .levels
            .lock()
            .unwrap()
            .insert(external.id.clone(), 80);
        controller
            .apply(
                BrightnessTarget::All,
                BrightnessChange::Sync(SyncSource::Average),
                bounds,
                None,
            )
            .await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(backend.levels.lock().unwrap()[&internal.id], 55);
        assert_eq!(backend.levels.lock().unwrap()[&external.id], 55);
    }
}
