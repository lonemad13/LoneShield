//! CPUI front end. The app owns its state (CPUI rule 1); slow work runs on the Tokio runtime and
//! reports back through a channel plus a `Waker` (CPUI guide, section 8).

mod advanced;
mod bubble;
mod doctor_page;
mod insight_pages;
mod intel_page;
mod kit;
mod map;
mod nav;
mod pages;
mod i18n;
mod profiles_page;
mod quick;
mod sharing_page;
mod splash;
mod tray;

use crate::commands::{self, LatencyResult, UpdateInfo};
use crate::ctx::AppCtx;
use crate::datasets::DatasetStatus;
use crate::model::{CustomRule, DayTraffic, Profile, RouteAction, RuleKind, Settings, Subscription, UsageProfile};
use crate::shim::{AppHandle, Sink};
use crate::tunnel::TunnelStatus;
use cpui::{App, AppControl, Bitmap, Options, Theme, Ui, Waker, Window};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Events from the backend: wake the window, carry messages for toasts, mark the tray stale.
pub struct Bus {
    waker: Mutex<Option<Waker>>,
    messages: Mutex<Vec<String>>,
    tray_dirty: std::sync::atomic::AtomicBool,
}

impl Bus {
    pub fn new() -> Arc<Bus> {
        Arc::new(Bus {
            waker: Mutex::new(None),
            messages: Mutex::new(Vec::new()),
            tray_dirty: std::sync::atomic::AtomicBool::new(true),
        })
    }

    pub fn sink(self: &Arc<Self>) -> Sink {
        let bus = self.clone();
        Arc::new(move |event: &str, payload: String| {
            match event {
                "settings-effect" => {
                    let text = serde_json::from_str::<String>(&payload).unwrap_or(payload);
                    bus.messages.lock().unwrap().push(text);
                }
                // The tunnel reports its status every second while connected; the tray is
                // rebuilt only when what it shows changed (see `update`), not on every report.
                "tray" | "profiles-changed" => {
                    bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                _ => {}
            }
            bus.wake();
        })
    }

    pub fn wake(&self) {
        if let Some(w) = self.waker.lock().unwrap().as_ref() {
            w.wake();
        }
    }

    fn set_waker(&self, waker: Waker) {
        *self.waker.lock().unwrap() = Some(waker);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Profiles,
    Servers,
    Add,
    Groups,
    Intelligence,
    Sharing,
    Map,
    Rules,
    Packs,
    Simulator,
    Logs,
    Analytics,
    Doctor,
    Diagnostics,
    Health,
    Networks,
    Dns,
    Benchmark,
    Compat,
    Inspector,
    Timeline,
    Settings,
    Backup,
}

/// Result of a background operation, delivered to `update`.
pub enum Done {
    Toast(String),
    Added(String),
    Silent,
    Latencies(Vec<LatencyResult>),
    Latency(String, Result<u64, String>),
    Best(LatencyResult),
    PublicIp(Option<u64>, String),
    Update(UpdateInfo),
    SingBox(String),
    Programs(Vec<String>),
    /// Result of the update check made while the splash screen shows.
    StartupUpdate(Option<UpdateInfo>),
    ProfileApplied(crate::features::ApplyReport),
    Scan(crate::diagnostics::Report),
    DoctorScan(crate::diagnostics::Report, Vec<crate::doctor::Issue>),
    /// Issue key, what happened, whether the problem is gone.
    Fixed(String, String, bool),
    ReportText(String),
    Sim(crate::features::SimResult),
    Batch(Vec<(String, Result<crate::features::SimResult, String>)>),
    Inspect(Vec<crate::features::Finding>),
    /// A pack to show before installing, and where it came from.
    PackLoaded(crate::model::RulePack, Option<String>),
    BackupOpened(std::path::PathBuf, crate::backup::Header, serde_json::Value),
    Whoami(Result<Vec<std::net::IpAddr>, String>),
    DnsCache(usize),
    Bench(crate::bench::Result_),
    Compat(crate::compat::Report),
}

pub struct OpResult {
    key: String,
    generation: u64,
    outcome: Result<Done, String>,
}

/// Everything a page needs, read once per frame from the shared context.
pub struct Snap {
    pub profiles: Vec<Profile>,
    pub removed_profiles: Vec<String>,
    pub subscriptions: Vec<Subscription>,
    pub rules: Vec<CustomRule>,
    pub settings: Settings,
    pub active: Option<String>,
    pub tunnel: TunnelStatus,
    pub dataset: DatasetStatus,
    pub singbox: Option<String>,
    pub kill_switch_active: bool,
    pub traffic: Vec<DayTraffic>,
    pub elevated: bool,
    pub usage_profiles: Vec<UsageProfile>,
    pub active_usage: Option<String>,
    pub default_usage: Option<String>,
    pub recent_servers: Vec<String>,
    pub groups: Vec<crate::model::ServerGroup>,
    pub packs: Vec<crate::model::RulePack>,
    pub sources: Vec<crate::model::PackSource>,
}

impl Snap {
    pub fn running(&self) -> bool {
        matches!(self.tunnel.state.as_str(), "connected" | "starting" | "reconnecting")
    }

    pub fn active_usage_profile(&self) -> Option<&UsageProfile> {
        self.active_usage.as_ref().and_then(|id| self.usage_profiles.iter().find(|p| &p.id == id))
    }

    pub fn server_name(&self, id: &str) -> String {
        self.profiles.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| "A removed server".into())
    }
}

/// The parts of a snapshot that read files: refreshed every few seconds or after a change,
/// not on every frame (a frame runs on each pointer move).
#[derive(Clone)]
pub(crate) struct SlowState {
    at: std::time::Instant,
    singbox_path_setting: String,
    dataset: DatasetStatus,
    singbox: Option<String>,
    kill_switch_active: bool,
}

const SLOW_TTL: std::time::Duration = std::time::Duration::from_secs(3);

fn slow_state(ctx: &AppCtx, settings: &Settings, cache: &mut Option<SlowState>) -> SlowState {
    if let Some(c) = cache.as_ref() {
        if c.at.elapsed() < SLOW_TTL && c.singbox_path_setting == settings.singbox_path {
            return c.clone();
        }
    }
    let fresh = SlowState {
        at: std::time::Instant::now(),
        singbox_path_setting: settings.singbox_path.clone(),
        dataset: ctx.datasets.status(),
        singbox: crate::tunnel::find_singbox(ctx, settings).map(|p| p.to_string_lossy().into_owned()),
        kill_switch_active: ctx.dirs.runtime.join("killswitch.json").exists(),
    };
    *cache = Some(fresh.clone());
    fresh
}

fn snapshot(ctx: &AppCtx, cache: &mut Option<SlowState>) -> Snap {
    let d = ctx.data.lock().unwrap();
    let settings = d.settings.clone();
    let snap = Snap {
        profiles: d.profiles.clone(),
            removed_profiles: d.removed_profiles.clone(),
        subscriptions: d.subscriptions.clone(),
        rules: d.rules.clone(),
        active: d.active_profile_id.clone(),
        traffic: d.traffic_history.clone(),
        settings: settings.clone(),
        tunnel: ctx.tunnel.snapshot(),
        dataset: DatasetStatus::default(),
        singbox: None,
        kill_switch_active: false,
        elevated: ctx.elevated,
        usage_profiles: d.usage_profiles.clone(),
        active_usage: d.active_usage_profile.clone(),
        default_usage: d.default_usage_profile.clone(),
        recent_servers: d.recent_servers.clone(),
        groups: d.server_groups.clone(),
        packs: d.rule_packs.clone(),
        sources: d.pack_sources.clone(),
    };
    drop(d);
    let slow = slow_state(ctx, &settings, cache);
    Snap { dataset: slow.dataset, singbox: slow.singbox, kill_switch_active: slow.kill_switch_active, ..snap }
}

/// The start-up screen: checks for an update, offers it, or shows the download and install.
pub enum Splash {
    /// Checking GitHub since this moment.
    Checking(std::time::Instant),
    /// No update: stays a moment longer so the screen does not just flash, then leaves.
    Leaving(std::time::Instant),
    /// A newer release is available.
    Offer(UpdateInfo),
    /// Downloading and installing this release.
    Installing(UpdateInfo),
    /// The normal window.
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Err,
}

pub struct LoneShield {
    pub(crate) ctx: Arc<AppCtx>,
    pub(crate) app: AppHandle,
    pub(crate) rt: tokio::runtime::Runtime,
    bus: Arc<Bus>,
    start_hidden: bool,
    started: bool,
    waker: Option<Waker>,
    tray: Option<tray::Tray>,
    tray_tx: Sender<tray::TrayMsg>,
    tray_rx: Receiver<tray::TrayMsg>,
    results_tx: Sender<OpResult>,
    results_rx: Receiver<OpResult>,
    pub(crate) busy: HashSet<String>,
    tasks: HashMap<String, tokio::task::JoinHandle<()>>,
    operation_generation: HashMap<String, u64>,
    pub(crate) toasts: Vec<(String, ToastKind)>,

    // Navigation and page state (CPUI: the app owns all of it).
    pub(crate) page: Page,
    pub(crate) import_text: String,
    pub(crate) import_errors: Vec<String>,
    pub(crate) add_input: String,
    pub(crate) add_sub_name: String,
    pub(crate) add_success: Option<String>,
    pub(crate) add_auto_update: bool,
    pub(crate) sub_name: String,
    pub(crate) sub_url: String,
    pub(crate) subscription_rename_id: Option<String>,
    pub(crate) subscription_rename_name: String,
    pub(crate) server_search: String,
    pub(crate) removed_warning_dismissed: bool,
    pub(crate) latency: HashMap<String, Result<u64, String>>,
    pub(crate) public_ip: Option<(Option<u64>, String)>,
    pub(crate) edit: Option<Profile>,
    pub(crate) pending_delete: Option<Profile>,
    pub(crate) rules_draft: Option<Vec<CustomRule>>,
    pub(crate) new_rule_kind: RuleKind,
    pub(crate) new_rule_value: String,
    pub(crate) new_rule_action: RouteAction,
    /// Server for a new Proxy rule (`None`: the active server).
    pub(crate) new_rule_via: Option<crate::model::Via>,
    pub(crate) rules_import: String,
    pub(crate) settings_draft: Option<Settings>,
    pub(crate) log_route: Option<&'static str>,
    pub(crate) log_kind: Option<&'static str>,
    pub(crate) update_info: Option<UpdateInfo>,
    pub(crate) singbox_version: Option<String>,
    pub(crate) startup_warning: Option<String>,
    pub(crate) programs: Vec<String>,
    pub(crate) game_input: String,
    pub(crate) expanded_app: Option<String>,
    pub(crate) splash: Splash,
    pub(crate) splash_started: bool,
    pub(crate) download: Arc<commands::DownloadProgress>,
    pub(crate) logo: Option<Bitmap>,
    pub(crate) slow: Option<SlowState>,
    /// Log entries shown on the Logs page, with the filter and time they were read.
    pub(crate) logs_cache: Option<(std::time::Instant, Option<&'static str>, Option<&'static str>, Arc<Vec<crate::logs::LogEntry>>)>,

    // Profiles
    pub(crate) new_profile_name: String,
    pub(crate) new_profile_kind: crate::model::ProfileKind,
    pub(crate) pending_profile_switch: Option<String>,
    pub(crate) pending_profile_delete: Option<UsageProfile>,
    pub(crate) profile_edit: Option<(String, String, String)>,
    pub(crate) profile_import: String,
    // Intelligence
    pub(crate) scenario: Option<crate::intel::Scenario>,
    pub(crate) history_server: Option<String>,
    // Doctor and diagnostics
    pub(crate) doctor: Option<(crate::diagnostics::Report, Vec<crate::doctor::Issue>)>,
    pub(crate) pending_fix: Option<(crate::doctor::Issue, crate::doctor::FixOption)>,
    pub(crate) fix_results: HashMap<String, (String, bool)>,
    pub(crate) report_text: Option<String>,
    /// Report text waiting for the save dialog's answer.
    pub(crate) pending_report: Option<String>,
    // Live Network Map
    pub(crate) map: map::MapState,
    // Quick Actions
    pub(crate) pending: quick::Pending,
    pub(crate) palette_search: String,
    pub(crate) hotkeys: Option<Arc<crate::hotkeys::Hotkeys>>,
    pub(crate) recording: Option<usize>,
    pub(crate) nav_search: String,
    pub(crate) adv: advanced::AdvState,
    pub(crate) ins: insight_pages::InsState,
    pub(crate) bubble: bubble::BubbleState,
    /// What the tray menu showed last (state, server, latency).
    tray_signature: (String, Option<String>, Option<u64>),
    /// For animations (the map's moving traffic).
    pub(crate) started_at: std::time::Instant,
}

pub fn theme() -> Theme {
    kit::theme()
}

/// Options shared by every window (theme, fonts). The window itself opens from `update`.
pub fn shared_options() -> Options {
    Options::new("LoneShield").theme(theme())
}

fn window_options() -> Options {
    let mut options = Options::new("LoneShield").size(1120, 740).min_size(920, 620).theme(theme());
    if let Ok(icon) = Bitmap::from_png(include_bytes!("../../assets/window.png")) {
        options = options.icon(icon);
    }
    options
}

impl LoneShield {
    pub fn new(
        ctx: Arc<AppCtx>,
        app: AppHandle,
        rt: tokio::runtime::Runtime,
        bus: Arc<Bus>,
        start_hidden: bool,
        startup_warning: Option<String>,
    ) -> LoneShield {
        let (tray_tx, tray_rx) = channel();
        let (results_tx, results_rx) = channel();
        LoneShield {
            ctx,
            app,
            rt,
            bus,
            start_hidden,
            started: false,
            waker: None,
            tray: None,
            tray_tx,
            tray_rx,
            results_tx,
            results_rx,
            busy: HashSet::new(),
            tasks: HashMap::new(),
            operation_generation: HashMap::new(),
            toasts: Vec::new(),
            page: Page::Dashboard,
            import_text: String::new(),
            import_errors: Vec::new(),
            add_input: String::new(),
            add_sub_name: String::new(),
            add_success: None,
            add_auto_update: true,
            sub_name: String::new(),
            sub_url: String::new(),
            subscription_rename_id: None,
            subscription_rename_name: String::new(),
            server_search: String::new(),
            removed_warning_dismissed: false,
            latency: HashMap::new(),
            public_ip: None,
            edit: None,
            pending_delete: None,
            rules_draft: None,
            new_rule_kind: RuleKind::DomainSuffix,
            new_rule_value: String::new(),
            new_rule_action: RouteAction::Direct,
            new_rule_via: None,
            rules_import: String::new(),
            settings_draft: None,
            log_route: None,
            log_kind: Some("connection"),
            update_info: None,
            singbox_version: None,
            startup_warning,
            programs: Vec::new(),
            game_input: String::new(),
            expanded_app: None,
            splash: Splash::Hidden,
            splash_started: false,
            download: Arc::new(commands::DownloadProgress::default()),
            logo: Bitmap::from_png(include_bytes!("../../assets/window.png")).ok(),
            slow: None,
            logs_cache: None,
            new_profile_name: String::new(),
            new_profile_kind: crate::model::ProfileKind::Custom,
            pending_profile_switch: None,
            pending_profile_delete: None,
            profile_edit: None,
            profile_import: String::new(),
            scenario: None,
            history_server: None,
            doctor: None,
            pending_fix: None,
            fix_results: HashMap::new(),
            report_text: None,
            pending_report: None,
            map: map::MapState::default(),
            pending: quick::Pending::default(),
            palette_search: String::new(),
            hotkeys: None,
            recording: None,
            nav_search: String::new(),
            adv: advanced::AdvState { sim_resolve: true, sim_port: 443, ..Default::default() },
            ins: insight_pages::InsState::default(),
            bubble: bubble::BubbleState::default(),
            tray_signature: Default::default(),
            started_at: std::time::Instant::now(),
        }
    }

    pub(crate) fn is_busy(&self, key: &str) -> bool {
        self.busy.contains(key)
    }

    /// Runs `fut` on the runtime; its result reaches `update` and wakes the window.
    pub(crate) fn spawn<F>(&mut self, key: &str, fut: F)
    where
        F: Future<Output = Result<Done, String>> + Send + 'static,
    {
        self.busy.insert(key.to_string());
        let task_key = key.to_string();
        let generation = self.operation_generation.entry(task_key.clone()).or_default();
        *generation = generation.wrapping_add(1);
        let generation = *generation;
        let tx = self.results_tx.clone();
        let bus = self.bus.clone();
        let result_key = task_key.clone();
        let handle = self.rt.spawn(async move {
            let outcome = fut.await;
            let _ = tx.send(OpResult { key: result_key, generation, outcome });
            bus.wake();
        });
        self.tasks.insert(task_key, handle);
    }

    pub(crate) fn cancel(&mut self, key: &str) {
        if let Some(task) = self.tasks.remove(key) {
            task.abort();
        }
        self.busy.remove(key);
        let generation = self.operation_generation.entry(key.to_string()).or_default();
        *generation = generation.wrapping_add(1);
    }

    /// Runs a quick operation to completion on this thread and reports an error as a toast.
    pub(crate) fn run<T, F>(&mut self, fut: F) -> Option<T>
    where
        F: Future<Output = Result<T, String>>,
    {
        match self.rt.block_on(fut) {
            Ok(v) => Some(v),
            Err(e) => {
                self.toast_err(e);
                None
            }
        }
    }

    pub(crate) fn toast_ok(&mut self, text: impl Into<String>) {
        self.toasts.push((text.into(), ToastKind::Ok));
    }

    pub(crate) fn toast_err(&mut self, text: impl Into<String>) {
        self.toasts.push((text.into(), ToastKind::Err));
    }

    /// Applies `change` to the saved settings and stores them. Returns whether it worked.
    pub(crate) fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) -> bool {
        let mut s = self.ctx.data.lock().unwrap().settings.clone();
        change(&mut s);
        let ctx = self.ctx.clone();
        let app = self.app.clone();
        let ok = self.run(async move { commands::save_settings(&ctx, app, s).await }).is_some();
        self.slow = None;
        if ok {
            self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        ok
    }

    /// Lists programs with a window, for choosing games, in the background.
    pub(crate) fn load_programs(&mut self) {
        if !self.is_busy("programs") {
            self.spawn("programs", async move {
                tokio::task::spawn_blocking(crate::system::running_programs)
                    .await
                    .map(Done::Programs)
                    .map_err(|e| e.to_string())
            });
        }
    }

    /// Shows the splash screen and asks GitHub for a newer release in the background.
    fn begin_startup_check(&mut self) {
        self.splash = Splash::Checking(std::time::Instant::now());
        let ctx = self.ctx.clone();
        self.spawn("startup-update", async move {
            // An offline start must not fail loudly: no answer simply means "no update".
            let info = tokio::time::timeout(std::time::Duration::from_secs(8), commands::check_update(&ctx))
                .await
                .ok()
                .and_then(|r| r.ok());
            Ok(Done::StartupUpdate(info))
        });
    }

    /// Downloads and installs `info`'s installer, showing progress on the splash screen.
    pub(crate) fn start_install(&mut self, info: UpdateInfo) {
        let Some(url) = info.installer_url.clone() else {
            self.toast_err("This release has no Windows installer");
            return;
        };
        if self.is_busy("install") {
            return;
        }
        self.splash = Splash::Installing(info);
        self.download = Arc::new(commands::DownloadProgress::default());
        let progress = self.download.clone();
        let ctx = self.ctx.clone();
        let app = self.app.clone();
        self.spawn("install", async move {
            commands::install_update(&ctx, app, url, progress).await.map(|_| Done::Silent)
        });
    }

    pub(crate) fn toggle_tunnel(&mut self, running: bool) {
        let ctx = self.ctx.clone();
        let app = self.app.clone();
        if running {
            self.spawn("tunnel", async move {
                commands::disconnect(&ctx, app).await.map(|_| Done::Toast("Disconnected; routes restored".into()))
            });
        } else {
            self.spawn("tunnel", async move {
                commands::connect(&ctx, app).await.map(|_| Done::Toast("Connected".into()))
            });
        }
    }

    fn drain_results(&mut self) {
        while let Ok(r) = self.results_rx.try_recv() {
            if self.operation_generation.get(&r.key).copied() != Some(r.generation) {
                continue;
            }
            self.tasks.remove(&r.key);
            self.busy.remove(&r.key);
            // Files may have changed (rule-set, sing-box, firewall state).
            self.slow = None;
            if r.key == "install" && r.outcome.is_err() && matches!(self.splash, Splash::Installing(_)) {
                // The update failed: go on to the app and say why.
                self.splash = Splash::Hidden;
            }
            match r.outcome {
                Err(e) => self.toast_err(e),
                Ok(Done::Silent) => {}
                Ok(Done::Toast(t)) => self.toast_ok(t),
                Ok(Done::Added(message)) => {
                    self.add_success = Some(message);
                    self.add_input.clear();
                    self.add_sub_name.clear();
                    self.page = Page::Add;
                }
                Ok(Done::Latencies(list)) => {
                    for item in list {
                        let value = match (item.latency_ms, item.error) {
                            (Some(ms), _) => Ok(ms),
                            (None, e) => Err(e.unwrap_or_else(|| "No answer".into())),
                        };
                        self.latency.insert(item.profile_id, value);
                    }
                }
                Ok(Done::Latency(id, value)) => {
                    self.latency.insert(id, value);
                }
                Ok(Done::Best(best)) => {
                    if let Some(ms) = best.latency_ms {
                        self.latency.insert(best.profile_id.clone(), Ok(ms));
                    }
                    self.toast_ok("Fastest server selected");
                }
                Ok(Done::PublicIp(at, ip)) => self.public_ip = Some((at, ip)),
                Ok(Done::Update(info)) => self.update_info = Some(info),
                Ok(Done::SingBox(v)) => self.singbox_version = Some(v),
                Ok(Done::Programs(p)) => self.programs = p,
                Ok(Done::ProfileApplied(r)) => {
                    let mut text = format!("Profile \"{}\" is active{}", r.name, if r.reconnected { "; reconnected" } else { "" });
                    if let Some(n) = &r.note {
                        text.push_str(&format!(". {n}"));
                    }
                    if r.problems.is_empty() {
                        self.toast_ok(text);
                    } else {
                        self.toast_err(format!("{text}, but these settings were not applied: {}", r.problems.join(", ")));
                    }
                    self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                Ok(Done::Scan(report)) => {
                    self.toast_ok(format!(
                        "Scan finished: {} passed, {} warnings, {} failed",
                        report.count(crate::diagnostics::Status::Passed),
                        report.count(crate::diagnostics::Status::Warning),
                        report.count(crate::diagnostics::Status::Failed)
                    ));
                }
                Ok(Done::DoctorScan(report, issues)) => {
                    if issues.is_empty() {
                        self.toast_ok("LoneShield Doctor found no problems");
                    }
                    self.doctor = Some((report, issues));
                }
                Ok(Done::Fixed(key, text, gone)) => {
                    self.fix_results.insert(key.clone(), (text.clone(), gone));
                    if gone {
                        self.toast_ok(format!("Fixed: {text}"));
                    } else {
                        self.toast_ok(format!("{text}. The problem is still detected; see the details."));
                    }
                    if gone {
                        if let Some((_, issues)) = self.doctor.as_mut() {
                            issues.retain(|i| i.key != key);
                        }
                    }
                }
                Ok(Done::ReportText(t)) => self.report_text = Some(t),
                Ok(Done::Sim(r)) => self.adv.sim_result = Some(r),
                Ok(Done::Batch(b)) => self.adv.batch_results = b,
                Ok(Done::Inspect(f)) => self.adv.findings = Some(f),
                Ok(Done::PackLoaded(p, src)) => {
                    let pv = crate::packs::preview(&self.ctx.data.lock().unwrap(), &p);
                    self.adv.pack_preview = Some((p, pv, src));
                    self.adv.open_pack_preview = true;
                }
                Ok(Done::BackupOpened(path, header, payload)) => {
                    let cats: Vec<crate::backup::Category> = crate::backup::summary(&payload).into_iter().map(|(c, _)| c).collect();
                    self.adv.restore = advanced::Restore::Preview { path, header, payload, cats, replace: false };
                }
                Ok(Done::Whoami(r)) => self.ins.whoami = Some(r),
                Ok(Done::DnsCache(n)) => self.ins.dns_cache = Some(n),
                Ok(Done::Bench(r)) => {
                    self.ins.bench_cancel = None;
                    if let Some(e) = &r.error {
                        self.toast_err(format!("Benchmark failed: {e}"));
                    } else {
                        self.toast_ok(format!("Benchmark of {} finished", r.server_name));
                    }
                    self.ins.bench_last = Some(r);
                }
                Ok(Done::Compat(r)) => {
                    self.toast_ok(format!("{}: {}", r.profile, r.verdict.label()));
                    self.ins.compat_report = Some(r);
                }
                Ok(Done::StartupUpdate(info)) => {
                    let since = match self.splash {
                        Splash::Checking(t) => Some(t),
                        _ => None,
                    };
                    match info.filter(|i| i.update_available && i.installer_url.is_some()) {
                        Some(info) => {
                            self.update_info = Some(info.clone());
                            if since.is_some() {
                                if self.ctx.data.lock().unwrap().settings.auto_update {
                                    self.start_install(info);
                                } else {
                                    self.splash = Splash::Offer(info);
                                }
                            }
                        }
                        None => {
                            if let Some(t) = since {
                                self.splash = Splash::Leaving(t);
                            }
                        }
                    }
                }
            }
        }
        let messages: Vec<String> = std::mem::take(&mut *self.bus.messages.lock().unwrap());
        for m in messages {
            self.toast_err(m);
        }
    }

    /// Asks for the public IP once per connection (it goes through the tunnel).
    fn maybe_fetch_ip(&mut self, snap: &Snap) {
        if snap.tunnel.state != "connected" {
            self.public_ip = None;
            return;
        }
        let at = snap.tunnel.connected_at;
        let have = self.public_ip.as_ref().map(|(t, _)| *t == at).unwrap_or(false);
        if !have && !self.is_busy("ip") {
            let ctx = self.ctx.clone();
            self.spawn("ip", async move {
                match commands::get_public_ip(&ctx).await {
                    Ok(ip) => Ok(Done::PublicIp(at, ip)),
                    Err(_) => {
                        // Right after connecting the routes may not be ready yet: wait, then let
                        // the next frame ask again instead of remembering the failure.
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        Ok(Done::Silent)
                    }
                }
            });
        }
    }

    /// Restores the network and ends the process. Exits for certain: waiting for the event loop
    /// and the runtime to wind down could hang on background work (update checks, monitors).
    fn quit_now(&mut self) -> ! {
        let state = self.ctx.tunnel.snapshot().state;
        if state != "disconnected" {
            let ctx = self.ctx.clone();
            let app = self.app.clone();
            let _ = self.rt.block_on(async move {
                tokio::time::timeout(std::time::Duration::from_secs(10), commands::disconnect(&ctx, app)).await
            });
        }
        // Statistics and timeline events written since the last periodic save.
        self.ctx.analytics.flush(true);
        self.ctx.timeline.flush();
        // Removes the tray icon now; `exit` skips destructors.
        self.tray = None;
        std::process::exit(0);
    }

    /// Asks `update` to quit (from a page; only `update` may end the app).
    pub(crate) fn request_quit(&mut self) {
        let _ = self.tray_tx.send(tray::TrayMsg::Quit);
        if let Some(w) = &self.waker {
            w.wake();
        }
    }
}

/// Replaces the in-memory state with made-up servers and a connected session, for README images.
/// Nothing is saved: `screenshots` only renders and exits.
fn load_demo(app: &mut LoneShield) {
    use crate::model::{now_ms, DayTraffic, RouteAction, RuleKind, Subscription};
    use crate::tunnel::AppUsage;
    const ID: &str = "3f1c2a7e-5b4d-4e8a-9c1f-6a2b8d0e4f17";
    let links = [
        format!("vless://{ID}@de1.example.com:443?security=tls&type=ws&path=%2Fws#Germany 1"),
        format!("vless://{ID}@nl.example.com:443?security=reality&pbk=AbCdEf123&sid=ab&fp=chrome&type=tcp#Netherlands"),
        "trojan://secret@uk.example.net:443?sni=uk.example.net#United Kingdom".to_string(),
        format!("vless://{ID}@fi.example.org:8443?security=tls&type=grpc&serviceName=api#Finland"),
        "ss://YWVzLTI1Ni1nY206ZGVtb3Bhc3M@us.example.com:8388#United States".to_string(),
    ];
    let mut profiles: Vec<_> = links.iter().filter_map(|l| crate::parse::parse_link(l).ok()).collect();
    let sub_id = "demo-sub".to_string();
    for p in profiles.iter_mut().skip(3) {
        p.subscription_id = Some(sub_id.clone());
    }
    let latencies = [182u64, 214, 266, 301, 395];
    for (p, ms) in profiles.iter().zip(latencies) {
        app.latency.insert(p.id.clone(), Ok(ms));
    }
    let active = profiles.first().map(|p| p.id.clone());
    let now = now_ms();
    let traffic: Vec<DayTraffic> = (0..7)
        .map(|i| {
            let day = chrono::Local::now() - chrono::Duration::days(6 - i);
            let f = [0.6, 0.9, 0.4, 1.0, 0.7, 0.8, 0.5][i as usize];
            DayTraffic {
                day: day.format("%Y-%m-%d").to_string(),
                direct_up: (40e6 * f) as u64,
                direct_down: (620e6 * f) as u64,
                proxy_up: (60e6 * f) as u64,
                proxy_down: (900e6 * f) as u64,
            }
        })
        .collect();
    {
        let mut d = app.ctx.data.lock().unwrap();
        d.profiles = profiles;
        d.active_profile_id = active.clone();
        d.subscriptions = vec![Subscription {
            id: sub_id,
            name: "My provider".into(),
            url: "https://provider.example.com/sub".into(),
            last_updated: Some(now - 2 * 3600 * 1000),
            profile_count: 3,
            last_error: None,
            upload: Some(5_400_000_000),
            download: Some(27_000_000_000),
            total: Some(50_000_000_000),
            expire: Some(now / 1000 + 12 * 24 * 60 * 60),
            ..Default::default()
        }];
        d.rules = vec![
            CustomRule { id: "r1".into(), kind: RuleKind::DomainSuffix, value: "aparat.com".into(), action: RouteAction::Direct, enabled: true, program: None, via: None },
            CustomRule { id: "r2".into(), kind: RuleKind::ProcessName, value: "telegram.exe".into(), action: RouteAction::Proxy, enabled: true, program: None, via: None },
            CustomRule { id: "r3".into(), kind: RuleKind::Cidr, value: "10.20.0.0/16".into(), action: RouteAction::Direct, enabled: false, program: None, via: None },
            CustomRule { id: "r4".into(), kind: RuleKind::DomainSuffix, value: "youtube.com".into(), action: RouteAction::Proxy, enabled: true, program: Some("chrome.exe".into()), via: None },
        ];
        d.traffic_history = traffic;
        d.settings.kill_switch = true;
        d.settings.mode = crate::model::Mode::Gaming;
        d.settings.games = vec!["valorant.exe".into(), "cs2.exe".into(), "fortniteclient-win64-shipping.exe".into()];
    }
    let connected_at = Some(now - 47 * 60 * 1000);
    {
        let mut s = app.ctx.tunnel.status.lock().unwrap();
        s.state = "connected".into();
        s.profile_id = active;
        s.profile_name = Some("Germany 1".into());
        s.connected_at = connected_at;
        s.latency_ms = Some(182);
        s.upload_speed = 86_000;
        s.download_speed = 2_450_000;
        s.total_upload = 41_000_000;
        s.total_download = 912_000_000;
        s.direct_upload = 9_000_000;
        s.direct_download = 318_000_000;
        s.proxy_upload = 32_000_000;
        s.proxy_download = 594_000_000;
        s.active_connections = 23;
        let host = |host: &str, route: &str, down: u64, open: u32| crate::tunnel::HostUsage {
            host: host.into(),
            route: route.into(),
            up: down / 20,
            down,
            open,
        };
        s.apps = vec![
            AppUsage {
                name: "chrome.exe".into(),
                route: "MIXED".into(),
                up: 21_000_000,
                down: 466_000_000,
                direct: 6,
                proxy: 9,
                hosts: vec![
                    host("www.youtube.com", "PROXY", 212_000_000, 3),
                    host("www.digikala.com", "DIRECT", 96_000_000, 2),
                    host("www.aparat.com", "DIRECT", 61_000_000, 2),
                    host("github.com", "PROXY", 38_000_000, 2),
                    host("www.google.com", "PROXY", 22_000_000, 2),
                    host("fonts.gstatic.com", "PROXY", 4_800_000, 0),
                    host("185.143.233.120", "DIRECT", 2_100_000, 1),
                ],
                down_speed: 1_900_000,
                up_speed: 60_000,
                outbound: Some("proxy".into()),
            },
            AppUsage { name: "telegram.exe".into(), route: "PROXY".into(), up: 9_400_000, down: 188_000_000, direct: 0, proxy: 4, ..Default::default() },
            AppUsage { name: "spotify.exe".into(), route: "PROXY".into(), up: 1_100_000, down: 96_000_000, direct: 0, proxy: 2, ..Default::default() },
            AppUsage { name: "steam.exe".into(), route: "DIRECT".into(), up: 600_000, down: 74_000_000, direct: 2, proxy: 0, ..Default::default() },
        ];
    }
    {
        // Sample measurements for the Intelligence page (kept in memory; never saved).
        let ids: Vec<String> = app.ctx.data.lock().unwrap().profiles.iter().map(|p| p.id.clone()).collect();
        let samples: [&[u32]; 5] = [&[180, 185, 179, 190, 182], &[120, 260, 115, 310, 130], &[260, 270, 262, 268, 265], &[300, 0, 305, 0, 298], &[390, 400, 395, 410, 388]];
        for (id, lat) in ids.iter().zip(samples) {
            for _ in 0..3 {
                app.ctx.intel.record_round(id, crate::intel::Source::Test, 5, lat.iter().copied().filter(|v| *v > 0).collect());
            }
        }
        let mut d = app.ctx.data.lock().unwrap();
        d.usage_profiles.clear();
        crate::profiles::seed(&mut d);
        d.server_groups = vec![crate::model::ServerGroup {
            id: "demo-g".into(),
            name: "Gaming".into(),
            description: "Low-latency servers".into(),
            members: ids.iter().take(3).cloned().collect(),
            strategy: crate::model::GroupStrategy::Failover,
            preferred: ids.first().cloned(),
            enabled: true,
            check_secs: 60,
            fail_threshold: 3,
            recover_threshold: 3,
        }];
        let mut packs = crate::packs::builtin();
        for p in packs.iter_mut() {
            p.installed_at = 1;
        }
        let mut ai = packs.remove(1);
        ai.via = Some(crate::model::Via::Group("demo-g".into()));
        d.rule_packs = vec![packs.remove(0), ai];
        if let Some(r) = d.rules.get_mut(1) {
            r.via = Some(crate::model::Via::Group("demo-g".into()));
        }
        drop(d);
        // Sample traffic for the analytics page (this process only).
        let now = now_ms();
        let settings = crate::model::AnalyticsSettings::default();
        for i in 0..3600u64 {
            let t = now - 3_600_000 + i * 1000;
            let mut m = std::collections::HashMap::new();
            let wave = ((i as f64 / 300.0).sin() + 1.3) as u64;
            m.insert("chrome.exe".to_string(), crate::analytics::Tick { down_proxy: 90_000 * wave, up_proxy: 6_000, down_direct: 40_000, up_direct: 3_000 });
            m.insert("telegram.exe".to_string(), crate::analytics::Tick { down_proxy: 30_000, up_proxy: 4_000, ..Default::default() });
            if i % 3 == 0 {
                m.insert("steam.exe".to_string(), crate::analytics::Tick { down_direct: 120_000, up_direct: 2_000, ..Default::default() });
            }
            app.ctx.analytics.add_second(&m, &settings, t);
        }
    }
    load_demo_insight(app, now);
    app.public_ip = Some((connected_at, "203.0.113.24".into()));
    app.singbox_version = Some("sing-box version 1.14.8".into());
    app.expanded_app = Some("chrome.exe".into());
}

/// Sample data for the network insight pages. Written straight into memory: nothing reaches the
/// history files (no `record`, `add` or error-level timeline events, which would save).
fn load_demo_insight(app: &mut LoneShield, now: u64) {
    use crate::health::{HealthPoint, HealthReport, HealthStatus, Probe, RegionResult};
    let probe = |host: &str, dns, tcp, tls, ttfb| Probe { host: host.into(), dns_ms: Some(dns), tcp_ms: Some(tcp), tls_ms: Some(tls), ttfb_ms: Some(ttfb), status: Some(200), bytes: 40_000, ..Default::default() };
    let mut slow = probe("www.apple.com", 31, 0, 0, 0);
    slow.tcp_ms = Some(212);
    slow.tls_ms = None;
    slow.ttfb_ms = None;
    slow.status = None;
    slow.failed_at = Some(crate::health::Stage::Tls);
    slow.error = Some("connection reset by peer".into());
    let domestic = RegionResult { probes: vec![probe("www.aparat.com", 12, 18, 41, 88), probe("www.digikala.com", 14, 21, 44, 120), probe("snapp.ir", 11, 19, 38, 95)], stability: Some((0, 6, Some(64), Some(9))) };
    let mut intl = RegionResult { probes: vec![probe("www.gstatic.com", 28, 182, 371, 190), probe("www.cloudflare.com", 30, 176, 360, 201), slow], stability: Some((1, 6, Some(560), Some(48))) };
    intl.probes[1].rate = Some(1_150_000);
    let (conditions, status, diagnosis) = crate::health::classify(Some(true), Some(true), &domestic, &intl);
    let net_key = "a1b2c3d4e5f60718".to_string();
    *app.ctx.health.last.lock().unwrap() = Some(HealthReport { ts: now - 90_000, full: true, path: "through LoneShield".into(), adapter_up: Some(true), gateway: Some(("192.168.1.1".into(), true)), domestic, international: intl, conditions, status, diagnosis, net: Some(net_key.clone()) });
    {
        let mut pts = app.ctx.health.points.lock().unwrap();
        for i in 0..72u64 {
            let st = match i {
                20..=22 => HealthStatus::Unstable,
                41 => HealthStatus::Critical,
                55..=57 => HealthStatus::Degraded,
                _ if i % 5 == 0 => HealthStatus::Good,
                _ => HealthStatus::Excellent,
            };
            let ok = if st == HealthStatus::Critical { 3 } else if st >= HealthStatus::Good { 6 } else { 5 };
            pts.push_back(HealthPoint { ts: now - (72 - i) * 600_000, status: st, domestic_ms: Some(20 + i % 7), international_ms: Some(170 + (i * 13) % 60), dns_ms: Some(25), ok, total: 6, net: Some(net_key.clone()) });
        }
    }
    let id = crate::netid::Identity { key: net_key.clone(), name: "HomeNet".into(), adapter: "Wi-Fi".into(), description: "Intel(R) Wi-Fi 6 AX201".into(), media: "Native 802.11".into(), link_speed: "866.7 Mbps".into(), category: "Private".into(), gateway: "192.168.1.1".into(), ipv6: false, ip: "192.168.1.34".into() };
    *app.ctx.network.lock().unwrap() = Some(id.clone());
    {
        let mut d = app.ctx.data.lock().unwrap();
        let mut home = crate::netid::NetworkProfile { key: net_key.clone(), name: "HomeNet".into(), kind: crate::netid::NetKind::Home, isp: Some("Mobin Net".into()), asn: Some("AS50810".into()), isp_from_lookup: true, first_seen: now - 40 * 86_400_000, last_seen: now, usage_profile: None, identity: id };
        home.usage_profile = d.usage_profiles.first().map(|p| p.id.clone());
        let mut phone = home.clone();
        phone.key = "ffee001122334455".into();
        phone.name = "My phone".into();
        phone.kind = crate::netid::NetKind::Mobile;
        phone.isp = Some("MCI".into());
        phone.usage_profile = None;
        phone.last_seen = now - 3 * 86_400_000;
        phone.identity.gateway = "172.20.10.1".into();
        d.networks = vec![home, phone];
    }
    {
        let h = |id: &str, ms: u64, filtered: bool, ir: bool| crate::dnsintel::Health { id: id.into(), ts: now - 300_000, asked: 4, answered: 4, median_ms: Some(ms), filtered, iranian_ok: Some(ir), ipv6: Some(!ir), answers: vec![("www.google.com".into(), vec![if filtered { "10.10.34.35".into() } else { "142.250.185.68".into() }])], error: None, path: if ir { "direct".into() } else { "through Germany 1".into() } };
        *app.ctx.dns_health.lock().unwrap() = vec![h("tci", 18, true, true), h("shecan", 24, false, true), h("electro", 31, true, true), h("cf", 96, false, false), h("google", 88, false, false), crate::dnsintel::Health { id: "quad9".into(), ts: now - 300_000, asked: 4, answered: 0, error: Some("port 853 did not answer".into()), ..Default::default() }];
        *app.ctx.dns_in_use.lock().unwrap() = Some("178.22.122.100".into());
    }
    {
        let servers: Vec<(String, String)> = app.ctx.data.lock().unwrap().profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        let mut list = Vec::new();
        for (k, (sid, name)) in servers.iter().take(3).enumerate() {
            let mut r = crate::bench::Result_ { id: format!("b{k}"), ts: now - (k as u64 + 1) * 3_600_000, server_id: Some(sid.clone()), server_name: name.clone(), mode: Some(crate::bench::Mode::Full), net: Some(net_key.clone()), connect_ms: Some(190 + k as u64 * 40), tls_ms: Some(205), ttfb_ms: Some(240), latency_ms: Some(182 + k as u64 * 35), jitter_ms: Some(12 + k as u64 * 20), loss: Some(0.0), initial_down: Some(3_100_000), sustained_down: Some(if k == 1 { 420_000 } else { 2_300_000 }), upload: Some(610_000), attempts: 15, successes: 15 - k as u32, ..Default::default() };
            r.notes = crate::bench::notes(&r);
            list.push(r);
        }
        *app.ctx.bench.list.lock().unwrap() = list;
    }
    {
        use crate::tunnel::ConnInfo;
        let c = |app_: &str, host: &str, ip: &str, route: &str, rule: &str, payload: &str, chain: &str, down: u64, speed: u64| ConnInfo { id: host.into(), app: app_.into(), process_path: format!("C:\\Program Files\\{app_}"), inbound: "tun/tun-in".into(), source: "172.19.0.1:52144".into(), dest_ip: ip.into(), dest_port: "443".into(), host: host.into(), network: "tcp".into(), route: route.into(), rule: rule.into(), rule_payload: payload.into(), chains: vec![chain.into()], start: now - 42_000, up: down / 30, down, up_speed: speed / 25, down_speed: speed, closed: None };
        *app.ctx.tunnel.conns.lock().unwrap() = vec![
            c("chrome.exe", "www.youtube.com", "142.250.185.110", "PROXY", "final", "", "proxy", 212_000_000, 1_400_000),
            c("chrome.exe", "www.digikala.com", "185.147.178.11", "DIRECT", "rule_set", "geosite-ir", "direct", 96_000_000, 220_000),
            c("telegram.exe", "", "149.154.167.51", "PROXY", "process_name", "telegram.exe", "proxy", 18_000_000, 64_000),
            c("steam.exe", "store.steampowered.com", "23.45.12.9", "DIRECT", "process_name", "steam.exe", "direct", 7_400_000, 0),
            c("chrome.exe", "www.aparat.com", "185.143.233.120", "DIRECT", "rule_set", "geoip-ir", "direct", 61_000_000, 0),
        ];
    }
    {
        use crate::timeline::{Cat, Level};
        let tl = &app.ctx.timeline;
        tl.add(Cat::Network, Level::Info, "Joined HomeNet (Wi-Fi)", Some("Mobin Net".into()), None);
        tl.add(Cat::Connection, Level::Info, "Tunnel connected via \"Germany 1\"", None, None);
        tl.add(Cat::Dns, Level::Info, "Tested 6 DNS resolvers: 5 answered", None, None);
        tl.add(Cat::Dns, Level::Warning, "DNS resolver Quad9 does not answer", None, Some("port 853 did not answer".into()));
        tl.add(Cat::Health, Level::Warning, "Internet health changed to Unstable: 3 of 6 international test requests failed", None, Some("through LoneShield".into()));
        tl.add(Cat::Server, Level::Warning, "Group Gaming switched to Netherlands: Germany 1 failed 3 checks", None, None);
        tl.add(Cat::Health, Level::Info, "Internet health changed to Excellent: Domestic and international sites load normally.", None, None);
        tl.add(Cat::Benchmark, Level::Info, "Full benchmark of Germany 1: latency 182 ms, download 18.4 Mbit/s", Some("Germany 1".into()), None);
    }
    let discord = crate::compat::builtin().remove(1);
    let tr = |i: usize, route: &str, ok: bool, ms: u64, fail: Option<&str>| crate::compat::TargetResult { target: discord.targets[i].clone(), route: route.into(), rule: "Final rule: through the proxy".into(), dns_ms: Some(30), ok, ms: ok.then_some(ms), failed: fail.map(str::to_string), reproducible: (!ok).then_some(true), verified: true };
    app.ins.compat_profile = "discord".into();
    app.ins.compat_program = "discord.exe".into();
    app.ins.compat_report = Some(crate::compat::Report {
        ts: now - 120_000,
        profile: discord.name.clone(),
        program: "discord.exe".into(),
        results: vec![tr(0, "Germany 1", true, 412, None), tr(1, "Germany 1", true, 455, None), tr(2, "Germany 1", false, 0, Some("UDP: no reply (the server or its protocol may not carry UDP)"))],
        seen_tcp: 14,
        seen_udp: 0,
        empty_closed: 1,
        verdict: crate::compat::Verdict::PartiallyCompatible,
        explanation: vec!["UDP to stun.l.google.com:19302 (voice (UDP)) via Germany 1: UDP: no reply; failed again on a second try".into(), "UDP through this server failed while TCP may work: the server or its protocol may not relay UDP. Voice, video calls and many games need it. Try another server, or send this program Direct if it is not blocked.".into()],
        untested: vec!["IPv6 (LoneShield's tunnel carries IPv4 only)".into()],
    });
    app.ins.whoami = Some(Ok(vec!["78.39.20.13".parse().unwrap()]));
    {
        let mut d = app.ctx.data.lock().unwrap();
        d.settings.lan_share = true;
        d.settings.lan_password = "k7m3qx9pzt".into();
    }
    app.ctx.tunnel.lan_open.store(10809, std::sync::atomic::Ordering::SeqCst);
    let phone = crate::tunnel::ConnInfo { id: "lan1".into(), inbound: "mixed/lan-in".into(), source: "192.168.1.52:40122".into(), dest_ip: "142.250.185.110".into(), dest_port: "443".into(), host: "www.instagram.com".into(), network: "tcp".into(), route: "PROXY".into(), rule: "final".into(), chains: vec!["proxy".into()], start: now - 300_000, up: 2_100_000, down: 84_000_000, down_speed: 310_000, ..Default::default() };
    app.ctx.tunnel.conns.lock().unwrap().push(phone);
}

/// Development aid: renders every page with CPUI's `Offscreen` target and writes PNG files, so
/// the design can be checked without a window (`loneshield --screenshots <dir>`).
pub fn screenshots(mut app: LoneShield, dir: &std::path::Path, demo: bool) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if demo {
        load_demo(&mut app);
    }
    let pages = [
        (Page::Dashboard, "dashboard"),
        (Page::Profiles, "profiles"),
        (Page::Servers, "servers"),
        (Page::Add, "add"),
        (Page::Groups, "groups"),
        (Page::Packs, "packs"),
        (Page::Simulator, "simulator"),
        (Page::Analytics, "analytics"),
        (Page::Backup, "backup"),
        (Page::Intelligence, "intelligence"),
        (Page::Map, "map"),
        (Page::Rules, "rules"),
        (Page::Logs, "logs"),
        (Page::Doctor, "doctor"),
        (Page::Diagnostics, "diagnostics"),
        (Page::Health, "health"),
        (Page::Networks, "networks"),
        (Page::Dns, "dns"),
        (Page::Benchmark, "benchmark"),
        (Page::Compat, "compat"),
        (Page::Inspector, "inspector"),
        (Page::Timeline, "timeline"),
        (Page::Sharing, "sharing"),
        (Page::Settings, "settings"),
    ];
    // Preview only: a few entries so the log layout can be checked without a live tunnel.
    let now = crate::model::now_ms();
    let samples = [
        ("connection", "www.google.com", "PROXY", "TCP/443", "active", None, ""),
        ("connection", "digikala.com", "DIRECT", "TCP/443", "closed", Some(12_400), ""),
        ("connection", "149.154.167.51", "PROXY", "TCP/443", "closed", Some(95_000), ""),
        ("system", "", "", "", "info", None, "Tunnel connected via \"UK\""),
        ("system", "", "", "", "error", None, "Automatic dataset update failed: timeout"),
    ];
    for (i, (kind, host, route, protocol, status, duration, message)) in samples.iter().enumerate() {
        app.ctx.logs.push(crate::logs::LogEntry {
            id: 0,
            ts: now - (samples.len() - i) as u64 * 7_000,
            kind: kind.to_string(),
            host: host.to_string(),
            route: route.to_string(),
            protocol: protocol.to_string(),
            status: status.to_string(),
            duration_ms: *duration,
            message: message.to_string(),
        });
    }
    // Preview only: a scan result, so the Doctor and Diagnostics layouts can be checked.
    {
        use crate::diagnostics::{Category, CheckResult, Report, Status};
        let c = |id: &'static str, category, name: &'static str, status, result: &str, expl: &str, detail: &str, ms| CheckResult { id, category, name, status, result: result.into(), explanation: expl.into(), detail: detail.into(), duration_ms: ms };
        let report = Report {
            started_at: now - 24_000,
            finished_at: now,
            tunnel_state: "connected".into(),
            mode: crate::model::Mode::Vpn,
            checks: vec![
                c("net.adapter", Category::Connectivity, "Network adapter", Status::Passed, "1 connected", "Your network adapter is connected.", "Wi-Fi (Intel Wi-Fi 6)", None),
                c("net.internet", Category::Connectivity, "External connectivity", Status::Passed, "Reached in 41 ms (through LoneShield)", "The internet is reachable.", "", Some(41)),
                c("dns.system", Category::Dns, "DNS resolution", Status::Passed, "Resolved in 38 ms", "Website names are found quickly.", "", Some(38)),
                c("dns.proxy", Category::Dns, "DNS through the proxy", Status::Failed, "Answered with the filter's address", "Blocked sites resolve to the filter (10.10.34.x) instead of their real address, so they will not open.", "www.youtube.com → 10.10.34.35", Some(90)),
                c("proxy.relay", Category::Proxy, "Connection through the server", Status::Warning, "1 of 3 requests lost", "The server works but drops some requests.", "3 requests: 182 ms, no answer, 190 ms", Some(182)),
                c("tun.adapter", Category::Tun, "TUN interface", Status::Passed, "Up", "The LoneShield adapter is running.", "", None),
                c("route.live", Category::Routing, "Direct / Proxy classification", Status::Passed, "Iranian direct, foreign through the proxy", "Traffic takes the route it should.", "", None),
                c("ip.v6", Category::Ip, "IPv6 connectivity", Status::NotApplicable, "No IPv6 address", "Your network does not use IPv6.", "", None),
            ],
        };
        let issues = crate::features::doctor_issues(&app.ctx, &report);
        *app.ctx.last_report.lock().unwrap() = Some(report.clone());
        app.doctor = Some((report, issues));
    }
    for (page, name) in pages {
        app.page = page;
        app.splash = Splash::Hidden;
        render_png(&mut app, &dir.join(format!("{name}.png")))?;
    }

    // The whole dashboard, for the sections below the fold.
    app.page = Page::Dashboard;
    render_png_sized(&mut app, &dir.join("dashboard-full.png"), 1700.0)?;
    app.page = Page::Settings;
    render_png_sized(&mut app, &dir.join("settings-full.png"), 2600.0)?;

    // The floating bubble: closed, open, and open with the pointer on an action.
    for (state, name, w, h) in [((false, None), "bubble-closed", 64.0, 64.0), ((true, None), "bubble-open", 180.0, 264.0), ((true, Some(2)), "bubble-hover", 180.0, 264.0)] {
        app.bubble.preview = Some(state);
        render_png_at(&mut app, &dir.join(format!("{name}.png")), w, h)?;
    }
    app.bubble.preview = None;

    // The start-up screen in its three states.
    let info = UpdateInfo {
        current: env!("CARGO_PKG_VERSION").into(),
        latest: "1.2.0".into(),
        url: "https://github.com/lonemad13/LoneShield/releases".into(),
        update_available: true,
        installer_url: Some("https://github.com/lonemad13/LoneShield/releases/download/v1.2.0/LoneShield_1.2.0_x64-setup.exe".into()),
    };
    let states = [
        (Splash::Checking(std::time::Instant::now()), "splash-checking"),
        (Splash::Offer(info.clone()), "splash-update"),
        (Splash::Installing(info), "splash-download"),
    ];
    for (state, name) in states {
        app.splash = state;
        app.splash_started = false;
        app.download.done.store(9_600_000, std::sync::atomic::Ordering::SeqCst);
        app.download.total.store(25_700_000, std::sync::atomic::Ordering::SeqCst);
        render_png(&mut app, &dir.join(format!("{name}.png")))?;
    }
    Ok(())
}

/// Draws `app` into a 1120×740 offscreen target and writes it as a PNG file.
fn render_png(app: &mut LoneShield, file: &std::path::Path) -> Result<(), String> {
    render_png_sized(app, file, 740.0)
}

fn render_png_sized(app: &mut LoneShield, file: &std::path::Path, height: f32) -> Result<(), String> {
    render_png_at(app, file, 1120.0, height)
}

fn render_png_at(app: &mut LoneShield, file: &std::path::Path, width: f32, height: f32) -> Result<(), String> {
    use cpui::{Context, Offscreen};
    let mut target = Offscreen::new(width, height, 1.0).map_err(|e| format!("{e:?}"))?;
    let mut cx = Context::new(theme());
    // Several frames, spaced out, let layout settle and transitions finish.
    for _ in 0..8 {
        cx.frame(&mut target, app);
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let snap = target.snapshot();
    let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
    for p in &snap.pixels {
        rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
    }
    let out = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(out), snap.width, snap.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgba).map_err(|e| e.to_string())
}

impl LoneShield {
    fn page_content(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        nav::set_crumb(self.page);
        ui.column().fill().children(|ui| match self.page {
            Page::Dashboard => self.dashboard(ui, snap),
            Page::Profiles => self.profiles_page(ui, snap),
            Page::Servers => self.servers(ui, snap),
            Page::Add => self.add_page(ui, snap),
            Page::Groups => self.groups_page(ui, snap),
            Page::Intelligence => self.intel_page(ui, snap),
            Page::Sharing => self.sharing_page(ui, snap),
            Page::Map => self.map_page(ui, snap),
            Page::Rules => self.rules(ui, snap),
            Page::Packs => self.packs_page(ui, snap),
            Page::Simulator => self.simulator_page(ui, snap),
            Page::Logs => self.logs_page(ui, snap),
            Page::Analytics => self.analytics_page(ui, snap),
            Page::Doctor => self.doctor_page(ui, snap),
            Page::Diagnostics => self.diagnostics_page(ui, snap),
            Page::Health => self.health_page(ui, snap),
            Page::Networks => self.networks_page(ui, snap),
            Page::Dns => self.dns_page(ui, snap),
            Page::Benchmark => self.bench_page(ui, snap),
            Page::Compat => self.compat_page(ui, snap),
            Page::Inspector => self.inspector_page(ui, snap),
            Page::Timeline => self.timeline_page(ui, snap),
            Page::Settings => self.settings_page(ui, snap),
            Page::Backup => self.backup_page(ui, snap),
        });
    }
}

impl App for LoneShield {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let snap = snapshot(&self.ctx, &mut self.slow);
        let language = if snap.settings.language == "fa" { "fa" } else { "en" };
        if i18n::sync_language(language) {
            ui.set_locale(i18n::framework_locale(language));
            self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if i18n::take_language_toggle_request() {
            let next = if language == "fa" { "en" } else { "fa" };
            let saved = next.to_string();
            if self.update_settings(|settings| settings.language = saved.clone()) {
                if let Some(draft) = &mut self.settings_draft {
                    draft.language = saved;
                }
                i18n::set_language(next);
                ui.set_locale(i18n::framework_locale(next));
                self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
                ui.request_repaint();
            }
        }
        for (text, kind) in std::mem::take(&mut self.toasts) {
            let text = i18n::tr_dynamic(&text);
            match kind {
                ToastKind::Ok => ui.toast(text).success(),
                ToastKind::Err => ui.toast(text).danger(),
            };
        }
        if ui.window() == bubble::window() || self.bubble.preview.is_some() {
            self.bubble_ui(ui, &snap);
            return;
        }
        if ui.window() == quick::mini_window() {
            if snap.tunnel.state == "connected" {
                ui.request_repaint_after(std::time::Duration::from_secs(1));
            }
            self.mini_ui(ui, &snap);
            return;
        }
        if self.splash_page(ui) {
            return;
        }
        if snap.settings.interface_mode == crate::model::InterfaceMode::Simple
            && !matches!(self.page, Page::Dashboard | Page::Servers | Page::Settings)
        {
            self.page = Page::Dashboard;
        }
        self.maybe_fetch_ip(&snap);
        if snap.tunnel.state == "connected" {
            // Live speeds and app usage change every second while connected.
            ui.request_repaint_after(std::time::Duration::from_secs(1));
        }
        ui.row().fill().items_stretch().children(|ui| {
            if i18n::is_persian() {
                self.page_content(ui, &snap);
                self.sidebar(ui, &snap);
            } else {
                self.sidebar(ui, &snap);
                self.page_content(ui, &snap);
            }
        });
        self.palette(ui, &snap);
        if self.is_busy("scan") || self.is_busy("doctor") {
            ui.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if !self.toasts.is_empty() {
            // A page action queued a message; show it on the next frame.
            ui.request_repaint();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        let keep_in_tray = self.ctx.data.lock().unwrap().settings.minimize_to_tray;
        if !keep_in_tray {
            self.request_quit();
        }
        // Closing the window keeps LoneShield running in the tray when enabled.
        keep_in_tray
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.waker.is_none() {
            let w = app.waker();
            self.bus.set_waker(w.clone());
            self.waker = Some(w.clone());
            // A second launch of LoneShield asks this one to show its window.
            let tx = self.tray_tx.clone();
            crate::single::listen(move || {
                let _ = tx.send(tray::TrayMsg::Show);
                w.wake();
            });
        }
        if self.hotkeys.is_none() {
            if let Some(w) = self.waker.clone() {
                let tx = self.tray_tx.clone();
                let list = self.ctx.data.lock().unwrap().settings.hotkeys.clone();
                self.hotkeys = Some(crate::hotkeys::Hotkeys::start(list, move |a| {
                    let _ = tx.send(tray::TrayMsg::Quick(a));
                    w.wake();
                }));
            }
        }
        if self.tray.is_none() {
            if let Some(w) = self.waker.clone() {
                match tray::Tray::build(w, self.tray_tx.clone()) {
                    Ok(t) => self.tray = Some(t),
                    Err(e) => self.toast_err(format!("Tray icon unavailable: {e}")),
                }
            }
        }
        if !self.started {
            self.started = true;
            let dev = std::env::var("ROUTEX_DATA_DIR").map(|d| !d.trim().is_empty()).unwrap_or(false);
            if self.ctx.data.lock().unwrap().settings.bubble || (dev && std::env::var("ROUTEX_DEV_BUBBLE").as_deref() == Ok("1")) {
                self.pending.bubble = Some(true);
            }
            // Development and benchmarks only: a build with its own data folder can connect at
            // start without a click. Never honoured for the installed app's data.
            if std::env::var("ROUTEX_DATA_DIR").map(|d| !d.trim().is_empty()).unwrap_or(false) && std::env::var("ROUTEX_DEV_CONNECT").as_deref() == Ok("1") {
                self.toggle_tunnel(false);
            }
            if let Some(w) = self.startup_warning.take() {
                self.toast_err(w);
            }
            if self.start_hidden {
                // Started with Windows, in the tray: no splash; update quietly if enabled.
                let ctx = self.ctx.clone();
                let app_handle = self.app.clone();
                self.rt.spawn(crate::ctx::auto_update(ctx, app_handle));
            } else {
                self.begin_startup_check();
                app.open_window(Window::MAIN, window_options());
            }
        }

        while let Ok(msg) = self.tray_rx.try_recv() {
            match msg {
                tray::TrayMsg::Show => app.open_window(Window::MAIN, window_options()),
                tray::TrayMsg::Toggle => {
                    let running = {
                        let s = self.ctx.tunnel.snapshot().state;
                        s == "connected" || s == "starting"
                    };
                    self.toggle_tunnel(running);
                }
                tray::TrayMsg::Profile(id) => {
                    let ctx = self.ctx.clone();
                    if self.run(async move { commands::set_active_profile(&ctx, Some(id)).await }).is_some() {
                        self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                tray::TrayMsg::Mode(mode) => {
                    let s = self.ctx.tunnel.snapshot().state;
                    if s == "connected" || s == "starting" {
                        self.toast_err("Disconnect before changing the mode");
                    } else {
                        self.update_settings(|st| st.mode = mode);
                    }
                }
                tray::TrayMsg::Quick(a) => self.quick(a),
                tray::TrayMsg::UsageProfile(id) => self.activate_profile(id),
                tray::TrayMsg::Server(id) => self.switch_server(id),
                tray::TrayMsg::Quit => {
                    app.quit();
                    self.quit_now();
                }
            }
        }
        if std::mem::take(&mut self.pending.show) {
            app.open_window(Window::MAIN, window_options());
        }
        if let Some(on) = self.pending.bubble.take() {
            if on {
                let pos = self.ctx.data.lock().unwrap().settings.bubble_pos;
                self.bubble = bubble::BubbleState::default();
                app.open_window(bubble::window(), bubble::options(pos));
            } else {
                app.close_window(bubble::window());
            }
        }
        if std::mem::take(&mut self.pending.mini) {
            app.open_window(quick::mini_window(), quick::mini_options());
        }
        if let Some(err) = crate::notify::take_failure() {
            self.ctx.logs.push(crate::logs::system(format!("Windows did not show a notification: {err}"), "error"));
        }

        self.drain_results();

        let signature = self.ctx.tunnel.tray_signature();
        if signature != self.tray_signature {
            self.tray_signature = signature;
            self.bus.tray_dirty.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if self.bus.tray_dirty.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if let Some(t) = &self.tray {
                self.slow = None;
                let snap = snapshot(&self.ctx, &mut self.slow);
                t.refresh(&snap, crate::features::recommended(&self.ctx));
            }
        }
        // Without a quit here, closing the window keeps the app running in the tray.
    }
}
