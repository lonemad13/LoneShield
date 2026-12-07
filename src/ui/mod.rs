//! CPUI front end. The app owns its state (CPUI rule 1); slow work runs on the Tokio runtime and
//! reports back through a channel plus a `Waker` (CPUI guide, section 8).

mod pages;
mod tray;

use crate::commands::{self, LatencyResult, UpdateInfo};
use crate::ctx::AppCtx;
use crate::datasets::DatasetStatus;
use crate::model::{CustomRule, DayTraffic, Profile, RouteAction, RuleKind, Settings, Subscription};
use crate::shim::{AppHandle, Sink};
use crate::tunnel::TunnelStatus;
use cpui::{App, AppControl, BaseColor, Bitmap, Color, Options, Theme, Ui, Waker, Window};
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
                "tray" | "tunnel-status" | "profiles-changed" => {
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
    Servers,
    Rules,
    Logs,
    Settings,
}

/// Result of a background operation, delivered to `update`.
pub enum Done {
    Toast(String),
    Silent,
    Latencies(Vec<LatencyResult>),
    Latency(String, Result<u64, String>),
    Best(LatencyResult),
    PublicIp(Option<u64>, String),
    Update(UpdateInfo),
    SingBox(String),
}

pub struct OpResult {
    key: String,
    outcome: Result<Done, String>,
}

/// Everything a page needs, read once per frame from the shared context.
pub struct Snap {
    pub profiles: Vec<Profile>,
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
}

impl Snap {
    pub fn running(&self) -> bool {
        self.tunnel.state == "connected" || self.tunnel.state == "starting"
    }
}

fn snapshot(ctx: &AppCtx) -> Snap {
    let d = ctx.data.lock().unwrap();
    let settings = d.settings.clone();
    let snap = Snap {
        profiles: d.profiles.clone(),
        subscriptions: d.subscriptions.clone(),
        rules: d.rules.clone(),
        active: d.active_profile_id.clone(),
        traffic: d.traffic_history.clone(),
        settings: settings.clone(),
        tunnel: ctx.tunnel.snapshot(),
        dataset: ctx.datasets.status(),
        singbox: None,
        kill_switch_active: ctx.dirs.runtime.join("killswitch.json").exists(),
        elevated: ctx.elevated,
    };
    drop(d);
    Snap {
        singbox: crate::tunnel::find_singbox(ctx, &settings).map(|p| p.to_string_lossy().into_owned()),
        ..snap
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Err,
}

pub struct RouteX {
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
    pub(crate) toasts: Vec<(String, ToastKind)>,

    // Navigation and page state (CPUI: the app owns all of it).
    pub(crate) page: Page,
    pub(crate) import_text: String,
    pub(crate) import_errors: Vec<String>,
    pub(crate) sub_name: String,
    pub(crate) sub_url: String,
    pub(crate) latency: HashMap<String, Result<u64, String>>,
    pub(crate) public_ip: Option<(Option<u64>, String)>,
    pub(crate) edit: Option<Profile>,
    pub(crate) pending_delete: Option<Profile>,
    pub(crate) rules_draft: Option<Vec<CustomRule>>,
    pub(crate) new_rule_kind: RuleKind,
    pub(crate) new_rule_value: String,
    pub(crate) new_rule_action: RouteAction,
    pub(crate) rules_import: String,
    pub(crate) settings_draft: Option<Settings>,
    pub(crate) log_route: Option<&'static str>,
    pub(crate) log_kind: Option<&'static str>,
    pub(crate) update_info: Option<UpdateInfo>,
    pub(crate) singbox_version: Option<String>,
    pub(crate) startup_warning: Option<String>,
}

pub fn theme() -> Theme {
    Theme::dark()
        .with_base_color(BaseColor::Slate)
        .with_accent(Color::hex(0x10b981))
        .with_radius(8.0)
}

/// Options shared by every window (theme, fonts). The window itself opens from `update`.
pub fn shared_options() -> Options {
    Options::new("RouteX").theme(theme())
}

fn window_options() -> Options {
    let mut options = Options::new("RouteX").size(1120, 740).min_size(920, 620).theme(theme());
    if let Ok(icon) = Bitmap::from_png(include_bytes!("../../assets/window.png")) {
        options = options.icon(icon);
    }
    options
}

impl RouteX {
    pub fn new(
        ctx: Arc<AppCtx>,
        app: AppHandle,
        rt: tokio::runtime::Runtime,
        bus: Arc<Bus>,
        start_hidden: bool,
        startup_warning: Option<String>,
    ) -> RouteX {
        let (tray_tx, tray_rx) = channel();
        let (results_tx, results_rx) = channel();
        RouteX {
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
            toasts: Vec::new(),
            page: Page::Dashboard,
            import_text: String::new(),
            import_errors: Vec::new(),
            sub_name: String::new(),
            sub_url: String::new(),
            latency: HashMap::new(),
            public_ip: None,
            edit: None,
            pending_delete: None,
            rules_draft: None,
            new_rule_kind: RuleKind::DomainSuffix,
            new_rule_value: String::new(),
            new_rule_action: RouteAction::Direct,
            rules_import: String::new(),
            settings_draft: None,
            log_route: None,
            log_kind: Some("connection"),
            update_info: None,
            singbox_version: None,
            startup_warning,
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
        let tx = self.results_tx.clone();
        let bus = self.bus.clone();
        let key = key.to_string();
        self.rt.spawn(async move {
            let outcome = fut.await;
            let _ = tx.send(OpResult { key, outcome });
            bus.wake();
        });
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
            self.busy.remove(&r.key);
            match r.outcome {
                Err(e) => self.toast_err(e),
                Ok(Done::Silent) => {}
                Ok(Done::Toast(t)) => self.toast_ok(t),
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

    fn quit_now(&mut self) {
        let state = self.ctx.tunnel.snapshot().state;
        if state == "connected" || state == "starting" || state == "error" {
            let ctx = self.ctx.clone();
            let app = self.app.clone();
            let _ = self.rt.block_on(async move { commands::disconnect(&ctx, app).await });
        }
    }
}

/// Development aid: renders every page with CPUI's `Offscreen` target and writes PNG files, so
/// the design can be checked without a window (`routex --screenshots <dir>`).
pub fn screenshots(mut app: RouteX, dir: &std::path::Path) -> Result<(), String> {
    use cpui::{Context, Offscreen};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let pages = [
        (Page::Dashboard, "dashboard"),
        (Page::Servers, "servers"),
        (Page::Rules, "rules"),
        (Page::Logs, "logs"),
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
    for (page, name) in pages {
        app.page = page;
        let mut target = Offscreen::new(1120.0, 740.0, 1.0).map_err(|e| format!("{e:?}"))?;
        let mut cx = Context::new(theme());
        // A few frames let layout and transitions settle.
        for _ in 0..4 {
            cx.frame(&mut target, &mut app);
        }
        let snap = target.snapshot();
        let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
        for p in &snap.pixels {
            rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        }
        let file = std::fs::File::create(dir.join(format!("{name}.png"))).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), snap.width, snap.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl App for RouteX {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        for (text, kind) in std::mem::take(&mut self.toasts) {
            match kind {
                ToastKind::Ok => ui.toast(text).success(),
                ToastKind::Err => ui.toast(text).danger(),
            };
        }
        let snap = snapshot(&self.ctx);
        self.maybe_fetch_ip(&snap);
        if snap.tunnel.state == "connected" {
            // Live speeds and app usage change every second while connected.
            ui.request_repaint_after(std::time::Duration::from_secs(1));
        }
        ui.row().fill().items_stretch().children(|ui| {
            self.sidebar(ui, &snap);
            ui.column().fill().children(|ui| match self.page {
                Page::Dashboard => self.dashboard(ui, &snap),
                Page::Servers => self.servers(ui, &snap),
                Page::Rules => self.rules(ui, &snap),
                Page::Logs => self.logs_page(ui, &snap),
                Page::Settings => self.settings_page(ui, &snap),
            });
        });
        if !self.toasts.is_empty() {
            // A page action queued a message; show it on the next frame.
            ui.request_repaint();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        // Closing the window keeps RouteX running in the tray; Quit is in the tray menu.
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.waker.is_none() {
            let w = app.waker();
            self.bus.set_waker(w.clone());
            self.waker = Some(w);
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
            if let Some(w) = self.startup_warning.take() {
                self.toast_err(w);
            }
            if !self.start_hidden {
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
                tray::TrayMsg::Quit => {
                    self.quit_now();
                    app.quit();
                    return;
                }
            }
        }

        self.drain_results();

        if self.bus.tray_dirty.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if let Some(t) = &self.tray {
                let snap = snapshot(&self.ctx);
                t.refresh(&snap);
            }
        }
        // Without a quit here, closing the window keeps the app running in the tray.
    }
}
