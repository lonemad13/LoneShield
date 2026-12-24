//! Main CPUI 0.3.0 v2.0 application shell:
//! Modern floating Top Navigation Bar, unified effortless UX, dual Dark/Light Cosmic Violet theme,
//! real-time speed waveform sampling, desktop Tray submenus, Global Hotkey, and headless UI tests.

pub mod components;
pub mod dashboard;
pub mod diagnostics;
pub mod flags;
pub mod locale;
pub mod logs;
pub mod rules;
pub mod servers;
pub mod settings;
pub mod sharing;
pub mod splash;
pub mod theme;
pub mod world_map;

use crate::core::diagnostics::{CheckStatus, DiagnosticsReport};
#[cfg(debug_assertions)]
use crate::core::diagnostics::{DiagnosticCheck, DiagnosticDetail};
use crate::core::singbox::TUN_ADAPTER_NAME;
use crate::core::ConnectionState;
use crate::service::{AppController, AppSnapshot};
use crate::state::{AppSettings, Language, PingMode, RoutingMode, RuleAction, RuleKind, TunnelMode};
use crate::ui::components::{
    hairline, page_banner, pill, sidebar_nav_item, state_color, state_label, static_page,
    status_dot, tab_bar,
};
use crate::ui::flags::{clean_server_label, country_flag_canvas, extract_country_and_clean_name};
use crate::ui::locale::{country_search_keywords, normalize_search, rtl_right_align};
use crate::ui::logs::{LogFilterKind, LogRouteFilter};
use crate::ui::splash::{render_splash, SplashAction, SplashState};
use crate::platform::autostart;
use crate::platform::updater::{DownloadProgress, UpdateInfo};
use crate::platform::{RunningApp, SingleInstanceGuard};
#[cfg(debug_assertions)]
use cpui::{ClipboardImage, Context, Offscreen};
use cpui::{
    t, App, AppControl, Appearance, Bitmap, CursorIcon, IconName, Key, Options, Shortcut,
    ToastPosition, Ui, Window,
};
use cpui_desktop::{
    Event as HotkeyEvent, GlobalShortcuts, Tray, TrayEvent, TrayItem, TrayMenu,
};
use cpui_notify::{Notification, Notifications};
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const APP_INSTANCE_ID: &str = "com.loneshield.desktop";

const TRAY_PNG: &[u8] = include_bytes!("../../assets/tray.png");
const WINDOW_PNG: &[u8] = include_bytes!("../../assets/window.png");
const BRAND_MARK_PNG: &[u8] = include_bytes!("../../assets/loneshield-mark.png");
const SPARKLINE_POINTS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Servers,
    Add,
    Rules,
    Tools,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolTab {
    #[default]
    Sharing,
    Diagnostics,
    Logs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeTab {
    #[default]
    Apps,
    Stats,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerViewMode {
    #[default]
    Cards,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerSortMode {
    #[default]
    Default,
    FastestPing,
    Name,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerGroupFilter {
    #[default]
    All,
    Favorites,
    Manual,
    Subscription(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Protection,
    Network,
    Backup,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HotkeyState {
    #[default]
    Idle,
    Registered,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayIconKind {
    Idle,
    Connected,
    Pending,
    Error,
}

impl TrayIconKind {
    fn from_state(state: ConnectionState) -> Self {
        match state {
            ConnectionState::Connected => Self::Connected,
            ConnectionState::Starting | ConnectionState::Reconnecting | ConnectionState::Stopping => {
                Self::Pending
            }
            ConnectionState::Error => Self::Error,
            ConnectionState::Disconnected => Self::Idle,
        }
    }
}

struct TrayIconSet {
    idle: Bitmap,
    connected: Bitmap,
    pending: Bitmap,
    error: Bitmap,
}

impl TrayIconSet {
    fn build() -> Option<Self> {
        let idle = Bitmap::from_png(TRAY_PNG).ok()?;
        let connected = stamp_tray_status_dot(&idle, [34, 197, 94]); // Emerald
        let pending = stamp_tray_status_dot(&idle, [245, 158, 11]); // Amber
        let error = stamp_tray_status_dot(&idle, [239, 68, 68]); // Rose
        Some(Self {
            idle,
            connected,
            pending,
            error,
        })
    }

    fn get(&self, kind: TrayIconKind) -> &Bitmap {
        match kind {
            TrayIconKind::Idle => &self.idle,
            TrayIconKind::Connected => &self.connected,
            TrayIconKind::Pending => &self.pending,
            TrayIconKind::Error => &self.error,
        }
    }
}

/// Stamps a crisp antialiased circular status badge (with dark contrast halo) onto the
/// bottom-right corner of the tray bitmap so VPN status is unmistakable on both light & dark taskbars.
fn stamp_tray_status_dot(base: &Bitmap, fill: [u8; 3]) -> Bitmap {
    let (w, h) = base.size();
    let mut px = base.rgba().to_vec();
    let wf = w as f32;
    let hf = h as f32;
    let cx = wf * 0.76;
    let cy = hf * 0.76;
    let r_fill = (wf.min(hf) * 0.175).max(3.0);
    let r_ring = r_fill + (wf.min(hf) * 0.055).max(1.2);
    let ring_rgb = [15.0_f32, 23.0, 42.0];
    let fill_rgb = [fill[0] as f32, fill[1] as f32, fill[2] as f32];

    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r_ring + 1.0 {
                continue;
            }
            let outer_cov = (r_ring + 0.5 - dist).clamp(0.0, 1.0);
            if outer_cov <= 0.0 {
                continue;
            }
            let inner_cov = (r_fill + 0.5 - dist).clamp(0.0, 1.0);
            let sr = ring_rgb[0] * (1.0 - inner_cov) + fill_rgb[0] * inner_cov;
            let sg = ring_rgb[1] * (1.0 - inner_cov) + fill_rgb[1] * inner_cov;
            let sb = ring_rgb[2] * (1.0 - inner_cov) + fill_rgb[2] * inner_cov;

            let idx = ((y * w + x) * 4) as usize;
            let da = px[idx + 3] as f32 / 255.0;
            let out_a = outer_cov + da * (1.0 - outer_cov);
            if out_a > 0.0001 {
                let dr = px[idx] as f32;
                let dg = px[idx + 1] as f32;
                let db = px[idx + 2] as f32;
                px[idx] = ((sr * outer_cov + dr * da * (1.0 - outer_cov)) / out_a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                px[idx + 1] = ((sg * outer_cov + dg * da * (1.0 - outer_cov)) / out_a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                px[idx + 2] = ((sb * outer_cov + db * da * (1.0 - outer_cov)) / out_a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                px[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Bitmap::from_rgba(w, h, px).unwrap_or_else(|| base.clone())
}

enum BgResult {
    Connected(Result<(), String>),
    Disconnected(Result<(), String>),
    SwitchedServer(Result<(), String>),
    AutoSelectUpdated(Result<(), String>),
    Unlocked(Result<(), String>),
    DatasetsUpdated(Result<(), String>),
    SubAdded(Result<(String, usize), String>),
    SubRefreshed(Result<(usize, usize, usize), String>),
    SubsRefreshedAll(usize, usize),
    StartupSubsRefreshed(usize, usize),
    ServerTested(String, Result<u64, String>),
    AllTested(usize),
    AllTestedSilent(usize),
    SpeedTested(String, Result<(f64, f64), String>),
    FastestSelected(Result<(String, u64), String>),
    PublicIp(u64, Option<(String, Option<String>)>),
    LanIp(Option<String>),
    DiagnosticsDone(DiagnosticsReport),
    BackupExported(Result<(), String>),
    BackupRestored(Result<usize, String>),
    SingboxVersion(Option<String>, Result<String, String>),
    UpdateChecked {
        from_splash: bool,
        result: Result<UpdateInfo, String>,
    },
    UpdateInstalled(Result<(), String>),
}

pub struct LoneShieldApp {
    pub ctrl: Arc<AppController>,
    pub rt: tokio::runtime::Runtime,
    pub page: Page,
    pub add_return_page: Page,
    pub open_tool: ToolTab,
    pub home_tab: HomeTab,
    pub server_view: ServerViewMode,
    pub server_sort: ServerSortMode,
    pub settings_tab: SettingsTab,
    pub splash: SplashState,
    pub start_hidden: bool,
    window_open: bool,
    started: bool,
    startup_sync_done: bool,
    pending_startup_connect: bool,
    instance: Option<SingleInstanceGuard>,
    tray: Option<Tray>,
    tray_icons: Option<TrayIconSet>,
    tray_icon_kind: Option<TrayIconKind>,
    tray_key: Option<(u64, ConnectionState, bool, bool)>,
    tray_server_name: String,
    shortcuts: Option<GlobalShortcuts>,
    pub hotkey_state: HotkeyState,
    notifications: Option<Notifications>,
    brand_mark: Option<Bitmap>,
    tx: Sender<(String, BgResult)>,
    rx: Receiver<(String, BgResult)>,
    busy: HashSet<String>,
    pending_toasts: Vec<String>,
    language_synced: Option<Language>,
    theme_synced: Option<bool>,
    deferred_dark_mode: Option<bool>,
    deferred_language: Option<Language>,
    pending_quit_confirm: bool,

    // Live telemetry waveform ring buffers
    pub speed_down_history: VecDeque<u64>,
    pub speed_up_history: VecDeque<u64>,
    last_speed_sample: Option<Instant>,
    was_connected_for_sparkline: bool,
    last_sparkline_conn_at: Option<u64>,

    // Page-local UI states
    pub public_ip: Option<String>,
    pub public_ip_country: Option<String>,
    last_ip_fetch_key: Option<(ConnectionState, Option<u64>)>,
    ip_fetch_gen: u64,
    ip_in_flight_gen: Option<u64>,
    ip_retried_this_conn: bool,
    pub anim_origin: Instant,
    pub cmd_query: String,
    cmd_last_query: String,
    pub cmd_selected: usize,
    cmd_was_open: bool,
    pub expanded_app: Option<String>,
    pub running_apps: Vec<RunningApp>,
    pub new_game_input: String,

    pub server_search: String,
    pub server_proto_filter: String,
    pub server_group_filter: ServerGroupFilter,
    pub add_input: String,
    pub add_preview_cache: Option<(String, crate::parser::ImportReport)>,
    pub add_sub_name: String,
    pub add_sub_auto_update: bool,
    pub add_feedback: Option<String>,
    pub renaming_sub: Option<(String, String)>,
    pub edit_server_draft: Option<(String, String, String, u16)>,
    pub share_server_node: Option<(String, String)>,
    pub pending_delete_server: Option<String>,
    pub pending_delete_dead_ids: Vec<String>,
    pub pending_remove_sub: Option<String>,

    pub new_rule_kind: RuleKind,
    pub new_rule_value: String,
    pub new_rule_scope: String,
    pub new_rule_action: RuleAction,
    pub rule_error: Option<String>,
    pub import_rules_text: String,
    pub route_test_host: String,
    pub route_test_app: String,
    pub split_apps_catalog: Vec<RunningApp>,
    pub split_search: String,
    pub split_custom_exe: String,
    pub dismissed_home_notice: Option<String>,

    pub lan_ip: Option<String>,
    pub lan_ip_fetched: bool,
    pub lan_draft: Option<(u16, String, String)>,
    pub diag_report: Option<DiagnosticsReport>,

    pub log_kind: LogFilterKind,
    pub log_route: LogRouteFilter,

    pub settings_draft: Option<AppSettings>,
    pub backup_export_path: Option<std::path::PathBuf>,
    pub backup_restore_path: Option<std::path::PathBuf>,
    pub backup_pw: String,
    pub backup_pw_confirm: String,
    pub singbox_version_text: Option<String>,
    pub update_info: Option<UpdateInfo>,
    pending_quit: bool,
}

pub fn shared_options(dark: bool) -> Options {
    let mut opts = Options::new("LoneShield")
        .app_id(APP_INSTANCE_ID)
        .appearance(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        })
        .themes(theme::build_theme(false), theme::build_theme(true))
        .fonts(theme::font_set());
    if let Ok(icon) = Bitmap::from_png(WINDOW_PNG) {
        opts = opts.icon(icon);
    }
    opts
}

pub fn main_window_options(dark: bool) -> Options {
    shared_options(dark)
        .size(1160, 760)
        .min_size(1040, 680)
        .decorations(false)
        .centered()
}

impl LoneShieldApp {
    pub fn new(
        ctrl: Arc<AppController>,
        rt: tokio::runtime::Runtime,
        instance: Option<SingleInstanceGuard>,
        start_hidden: bool,
        startup_warning: Option<String>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut pending_toasts = Vec::new();
        if let Some(w) = startup_warning {
            pending_toasts.push(w);
        }
        let auto_update = ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .auto_update;
        let splash = if start_hidden || !auto_update {
            SplashState::Hidden
        } else {
            SplashState::Checking {
                started: Instant::now(),
            }
        };

        ctrl.supervisor
            .set_ui_visibility(!start_hidden, !start_hidden);

        Self {
            ctrl,
            rt,
            page: Page::Home,
            add_return_page: Page::Servers,
            open_tool: ToolTab::Sharing,
            home_tab: HomeTab::Apps,
            server_view: ServerViewMode::Cards,
            server_sort: ServerSortMode::Default,
            settings_tab: SettingsTab::General,
            splash,
            start_hidden,
            window_open: !start_hidden,
            started: false,
            startup_sync_done: false,
            pending_startup_connect: false,
            instance,
            tray: None,
            tray_icons: None,
            tray_icon_kind: None,
            tray_key: None,
            tray_server_name: String::new(),
            shortcuts: None,
            hotkey_state: HotkeyState::Idle,
            notifications: None,
            brand_mark: Bitmap::from_png(BRAND_MARK_PNG).ok(),
            tx,
            rx,
            busy: HashSet::new(),
            pending_toasts,
            language_synced: None,
            theme_synced: None,
            deferred_dark_mode: None,
            deferred_language: None,
            pending_quit_confirm: false,
            speed_down_history: VecDeque::from(vec![0u64; SPARKLINE_POINTS]),
            speed_up_history: VecDeque::from(vec![0u64; SPARKLINE_POINTS]),
            last_speed_sample: None,
            was_connected_for_sparkline: false,
            last_sparkline_conn_at: None,
            public_ip: None,
            public_ip_country: None,
            last_ip_fetch_key: None,
            ip_fetch_gen: 0,
            ip_in_flight_gen: None,
            ip_retried_this_conn: false,
            anim_origin: Instant::now(),
            cmd_query: String::new(),
            cmd_last_query: String::new(),
            cmd_selected: 0,
            cmd_was_open: false,
            expanded_app: None,
            running_apps: Vec::new(),
            new_game_input: String::new(),
            server_search: String::new(),
            server_proto_filter: String::new(),
            server_group_filter: ServerGroupFilter::All,
            add_input: String::new(),
            add_preview_cache: None,
            add_sub_name: String::new(),
            add_sub_auto_update: true,
            add_feedback: None,
            renaming_sub: None,
            edit_server_draft: None,
            share_server_node: None,
            pending_delete_server: None,
            pending_delete_dead_ids: Vec::new(),
            pending_remove_sub: None,
            new_rule_kind: RuleKind::DomainSuffix,
            new_rule_value: String::new(),
            new_rule_scope: String::new(),
            new_rule_action: RuleAction::Direct,
            rule_error: None,
            import_rules_text: String::new(),
            route_test_host: String::new(),
            route_test_app: String::new(),
            split_apps_catalog: Vec::new(),
            split_search: String::new(),
            split_custom_exe: String::new(),
            dismissed_home_notice: None,
            lan_ip: None,
            lan_ip_fetched: false,
            lan_draft: None,
            diag_report: None,
            log_kind: LogFilterKind::Connections,
            log_route: LogRouteFilter::Any,
            settings_draft: None,
            backup_export_path: None,
            backup_restore_path: None,
            backup_pw: String::new(),
            backup_pw_confirm: String::new(),
            singbox_version_text: None,
            update_info: None,
            pending_quit: false,
        }
    }

    pub fn is_busy(&self, key: &str) -> bool {
        if key == "public-ip" {
            return self.ip_in_flight_gen.is_some();
        }
        self.busy.contains(key)
    }

    /// Requests an immediate clean shutdown and wakes CPUI's event loop so `App::update()` runs
    /// right away even when idle/disconnected (prevents quit hangs on non-animating pages).
    fn request_quit(&mut self) {
        self.pending_quit = true;
        self.ctrl.wake_ui();
    }

    pub fn is_tunnel_busy(&self) -> bool {
        self.busy.contains("tunnel")
            || self.busy.contains("tunnel-stop")
            || self.busy.contains("fastest")
    }

    /// Continuous animation phase in `[0.0, ∞)` (starts at `0.38` so screenshots frame the
    /// traveling encrypted packet spark cleanly near the apex of the world-map trajectory).
    pub fn anim_phase(&self) -> f32 {
        0.38 + self.anim_origin.elapsed().as_secs_f32() * 0.28
    }

    pub fn open_add_page(&mut self, from: Page) {
        self.add_return_page = from;
        self.add_feedback = None;
        self.page = Page::Add;
    }

    fn spawn_job<F>(&mut self, key: impl Into<String>, fut: F)
    where
        F: std::future::Future<Output = BgResult> + Send + 'static,
    {
        let key_str = key.into();
        if !self.busy.insert(key_str.clone()) {
            return;
        }
        let tx = self.tx.clone();
        let ctrl = Arc::clone(&self.ctrl);
        self.rt.spawn(async move {
            let res = fut.await;
            let _ = tx.send((key_str, res));
            ctrl.wake_ui();
        });
    }

    pub fn update_settings(&mut self, mutate: impl FnOnce(&mut AppSettings)) -> bool {
        match self.ctrl.update_settings(mutate) {
            Ok(updated) => {
                if !updated.auto_connect_on_startup {
                    self.pending_startup_connect = false;
                }
                if let Some(d) = &mut self.settings_draft {
                    d.language = updated.language;
                    d.dark_mode = updated.dark_mode;
                    d.interface_mode = updated.interface_mode;
                    d.tunnel_mode = updated.tunnel_mode;
                    d.routing_mode = updated.routing_mode;
                    d.rule_priority = updated.rule_priority;
                    d.proxy_dns_protocol = updated.proxy_dns_protocol;
                    d.dns_private = updated.dns_private;
                    d.auto_update_datasets = updated.auto_update_datasets;
                    d.system_proxy = updated.system_proxy;
                    d.kill_switch = updated.kill_switch;
                    d.autostart = updated.autostart;
                    d.minimize_to_tray = updated.minimize_to_tray;
                    d.auto_update = updated.auto_update;
                    d.auto_failover = updated.auto_failover;
                    d.subscription_refresh = updated.subscription_refresh;
                    d.auto_refresh_on_startup = updated.auto_refresh_on_startup;
                    d.auto_connect_on_startup = updated.auto_connect_on_startup;
                    d.auto_reconnect_on_network_change = updated.auto_reconnect_on_network_change;
                    d.app_split_mode = updated.app_split_mode;
                    d.split_tunnel_apps = updated.split_tunnel_apps;
                    d.games = updated.games;
                    d.tls_fragment_default = updated.tls_fragment_default;
                    d.auto_select_fastest = updated.auto_select_fastest;
                    d.enabled_packs = updated.enabled_packs;
                    d.block_ipv6_leaks = updated.block_ipv6_leaks;
                    d.lan_share = updated.lan_share;
                    d.lan_port = updated.lan_port;
                    d.lan_auth = updated.lan_auth;
                    d.lan_user = updated.lan_user;
                    d.lan_password = updated.lan_password;
                    d.global_hotkey_enabled = updated.global_hotkey_enabled;
                    d.ping_mode = updated.ping_mode;
                    if d.singbox_path.trim() == updated.singbox_path {
                        d.singbox_path = updated.singbox_path.clone();
                    }
                }
                self.tray_key = None;
                true
            }
            Err(e) => {
                self.pending_toasts.push(e);
                false
            }
        }
    }

    /// Defers language switch to the end of the current frame to prevent 1-frame mixed-RTL split-brain.
    pub fn request_language(&mut self, lang: Language) {
        self.update_settings(|s| s.language = lang);
        self.deferred_language = Some(lang);
    }

    pub fn request_toggle_language(&mut self) {
        let cur = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .language;
        self.request_language(cur.toggle());
    }

    /// Defers theme switch to the end of the current frame to prevent 1-frame mixed Dark/Light rendering.
    pub fn request_dark_mode(&mut self, dark: bool) {
        self.update_settings(|s| s.dark_mode = dark);
        self.deferred_dark_mode = Some(dark);
    }

    pub fn request_toggle_dark_mode(&mut self) {
        let cur = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .dark_mode;
        self.request_dark_mode(!cur);
    }

    fn apply_language_now(&mut self, ui: &mut Ui<'_>, lang: Language) {
        locale::set_rtl_flag(lang.is_rtl());
        ui.set_language(lang.tag());
        ui.set_toast_position(if lang.is_rtl() {
            ToastPosition::BottomLeft
        } else {
            ToastPosition::BottomRight
        });
        self.language_synced = Some(lang);
        self.tray_key = None;
    }

    fn apply_theme_now(&mut self, ui: &mut Ui<'_>, dark: bool) {
        theme::set_dark_flag(dark);
        ui.set_theme(theme::build_theme(dark));
        ui.set_appearance(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        self.theme_synced = Some(dark);
    }

    pub fn refresh_running_apps(&mut self) {
        self.running_apps = autostart::running_programs();
    }

    pub fn refresh_split_apps(&mut self) {
        self.split_apps_catalog = autostart::discover_split_tunnel_apps();
    }

    pub fn trigger_connect(&mut self) {
        self.pending_startup_connect = false;
        if self.is_tunnel_busy() {
            return;
        }
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::Connected(ctrl.connect().await)
        });
    }

    pub fn trigger_disconnect(&mut self) {
        self.pending_startup_connect = false;
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel-stop", async move {
            BgResult::Disconnected(ctrl.disconnect().await)
        });
    }

    pub fn trigger_switch_server(&mut self, id: String) {
        self.pending_startup_connect = false;
        if self.is_tunnel_busy() {
            return;
        }
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::SwitchedServer(ctrl.switch_server(id).await)
        });
        self.tray_key = None;
    }

    pub fn trigger_set_auto_select(&mut self, enabled: bool) {
        self.pending_startup_connect = false;
        if self.is_tunnel_busy() {
            return;
        }
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::AutoSelectUpdated(ctrl.set_auto_select(enabled).await)
        });
        self.tray_key = None;
    }

    pub fn trigger_refresh_public_ip(&mut self) {
        // Generation-stamped IP fetch: newer calls always supersede any in-flight fetch on
        // rapid connect/disconnect transitions, and stale responses are dropped cleanly.
        self.ip_fetch_gen = self.ip_fetch_gen.wrapping_add(1);
        let gen = self.ip_fetch_gen;
        self.ip_in_flight_gen = Some(gen);
        let ctrl = Arc::clone(&self.ctrl);
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let res = ctrl.fetch_public_ip().await.ok();
            let _ = tx.send((format!("public-ip-{gen}"), BgResult::PublicIp(gen, res)));
            ctrl.wake_ui();
        });
    }

    pub fn trigger_refresh_lan_ip(&mut self) {
        self.lan_ip_fetched = true;
        self.spawn_job("lan-ip", async move {
            let ip =
                tokio::task::spawn_blocking(|| crate::platform::local_lan_ipv4(TUN_ADAPTER_NAME))
                .await
                .ok()
                .flatten();
            BgResult::LanIp(ip)
        });
    }

    pub fn trigger_run_diagnostics(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("diagnostics", async move {
            BgResult::DiagnosticsDone(ctrl.run_diagnostics().await)
        });
    }

    pub fn trigger_export_backup(&mut self, path: std::path::PathBuf, password: String) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("backup-export", async move {
            BgResult::BackupExported(ctrl.export_encrypted_backup(path, password).await)
        });
    }

    pub fn trigger_restore_backup(&mut self, path: std::path::PathBuf, password: String) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("backup-restore", async move {
            BgResult::BackupRestored(ctrl.restore_encrypted_backup(path, password).await)
        });
    }

    pub fn trigger_unlock_network(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("unlock", async move {
            BgResult::Unlocked(ctrl.unlock_network().await)
        });
    }

    pub fn trigger_update_datasets(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("datasets", async move {
            BgResult::DatasetsUpdated(ctrl.update_datasets().await.map(|_| ()))
        });
    }

    pub fn trigger_add_subscription(&mut self) {
        let url = self.add_input.trim().to_string();
        let name = self.add_sub_name.trim().to_string();
        let auto = self.add_sub_auto_update;
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("add-sub", async move {
            let res = ctrl
                .add_subscription(url, name, auto)
                .await
                .map(|(sub, sum)| (sub.name, sum.total_in_feed));
            BgResult::SubAdded(res)
        });
    }

    /// Adds a subscription URL directly (used by 1-click Clipboard Paste / `Ctrl+V`).
    pub fn trigger_add_subscription_url(&mut self, url: String) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("add-sub", async move {
            let res = ctrl
                .add_subscription(url, String::new(), true)
                .await
                .map(|(sub, sum)| (sub.name, sum.total_in_feed));
            BgResult::SubAdded(res)
        });
    }

    /// Reads clipboard text and immediately imports either a subscription URL or proxy links /
    /// Clash YAML / V2Ray JSON with instant toast feedback.
    pub fn trigger_paste_import(&mut self, ui: &mut Ui<'_>) {
        let Some(raw) = ui.clipboard_text() else {
            ui.toast(t!("toast-clipboard-empty"));
            return;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            ui.toast(t!("toast-clipboard-empty"));
            return;
        }
        if crate::parser::looks_like_subscription_url(trimmed) {
            self.trigger_add_subscription_url(trimmed.to_string());
        } else {
            match self.ctrl.import_links(trimmed) {
                Ok((added, skipped, _)) => {
                    ui.toast(t!(
                        "servers-import-summary",
                        added = added,
                        skipped = skipped
                    ));
                }
                Err(e) => {
                    ui.toast(e);
                }
            }
        }
    }

    pub fn trigger_refresh_sub(&mut self, id: String) {
        let ctrl = Arc::clone(&self.ctrl);
        let key = format!("sub-{id}");
        self.spawn_job(key, async move {
            let res = ctrl
                .refresh_subscription(&id)
                .await
                .map(|sum| (sum.total_in_feed, sum.added, sum.removed));
            BgResult::SubRefreshed(res)
        });
    }

    pub fn trigger_refresh_all_subs(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("refresh-all", async move {
            let (ok, fail) = ctrl.refresh_all_subscriptions().await;
            BgResult::SubsRefreshedAll(ok, fail)
        });
    }

    pub fn trigger_test_server(&mut self, id: String) {
        let ctrl = Arc::clone(&self.ctrl);
        let key = format!("test-{id}");
        let id_clone = id.clone();
        self.spawn_job(key, async move {
            let res = ctrl.test_server_latency(&id_clone).await;
            BgResult::ServerTested(id_clone, res)
        });
    }

    pub fn trigger_speed_test(&mut self, id: String) {
        let ctrl = Arc::clone(&self.ctrl);
        let key = format!("speed-{id}");
        let id_clone = id.clone();
        self.spawn_job(key, async move {
            let res = ctrl
                .test_server_speed(&id_clone)
                .await
                .map(|r| (r.download_mbps, r.upload_mbps));
            BgResult::SpeedTested(id_clone, res)
        });
    }

    pub fn trigger_test_all(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("test-all", async move {
            let ok = ctrl.test_all_servers().await;
            BgResult::AllTested(ok)
        });
    }

    /// Runs batch ping quietly in the background (used automatically on startup & after subscription refresh).
    pub fn trigger_test_all_silent(&mut self) {
        let has_servers = !self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .servers
            .is_empty();
        if !has_servers {
            return;
        }
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("test-all", async move {
            let ok = ctrl.test_all_servers().await;
            BgResult::AllTestedSilent(ok)
        });
    }

    /// Runs once when the app window opens: refreshes auto-update subscriptions first, then pings all servers,
    /// and optionally auto-connects to the fastest server when `auto_connect_on_startup` is enabled.
    fn trigger_startup_sync(&mut self, snap: &AppSnapshot) {
        let s = &snap.persisted.settings;
        let want_connect = s.auto_connect_on_startup
            && snap.singbox_found
            && !snap.tunnel.state.is_active()
            && !self.is_tunnel_busy();

        if !s.auto_refresh_on_startup {
            if want_connect && !snap.persisted.servers.is_empty() {
                self.trigger_connect();
            }
            return;
        }

        let has_auto_subs = snap.persisted.subscriptions.iter().any(|sub| sub.auto_update);
        if has_auto_subs {
            self.pending_startup_connect = want_connect;
            let ctrl = Arc::clone(&self.ctrl);
            self.spawn_job("refresh-all", async move {
                // Brief grace window so stale-session recovery settles before initial network calls.
                tokio::time::sleep(Duration::from_millis(350)).await;
                let (ok, fail) = ctrl.refresh_auto_subscriptions().await;
                BgResult::StartupSubsRefreshed(ok, fail)
            });
        } else if !snap.persisted.servers.is_empty() {
            self.pending_startup_connect = want_connect;
            let ctrl = Arc::clone(&self.ctrl);
            self.spawn_job("test-all", async move {
                tokio::time::sleep(Duration::from_millis(350)).await;
                let ok = ctrl.test_all_servers().await;
                BgResult::AllTestedSilent(ok)
            });
        }
    }

    fn finish_pending_startup_connect(&mut self) {
        if !self.pending_startup_connect {
            return;
        }
        self.pending_startup_connect = false;
        let snap = self.ctrl.snapshot();
        if !snap.persisted.settings.auto_connect_on_startup
            || snap.tunnel.state.is_active()
            || self.is_tunnel_busy()
            || !snap.singbox_found
            || snap.persisted.servers.is_empty()
        {
            return;
        }
        if snap.persisted.settings.auto_select_fastest {
            self.trigger_connect();
            return;
        }
        if let Some(best_id) = self.ctrl.fastest_cached_server_id() {
            let _ = self.ctrl.set_active_server(best_id);
        }
        self.trigger_connect();
    }

    pub fn trigger_select_fastest(&mut self) {
        self.pending_startup_connect = false;
        if self.is_tunnel_busy() {
            return;
        }
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("fastest", async move {
            BgResult::FastestSelected(ctrl.select_fastest_server().await)
        });
    }

    pub fn trigger_check_singbox(&mut self, custom_path: Option<String>) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("check-core", async move {
            let res = ctrl.check_singbox_version(custom_path.as_deref()).await;
            BgResult::SingboxVersion(custom_path, res)
        });
    }

    pub fn trigger_check_update(&mut self, from_splash: bool) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("check-update", async move {
            BgResult::UpdateChecked {
                from_splash,
                result: ctrl.check_update().await,
            }
        });
    }

    pub fn trigger_install_update(&mut self, info: UpdateInfo) {
        let progress = Arc::new(DownloadProgress::default());
        self.splash = SplashState::Installing {
            info: info.clone(),
            progress: Arc::clone(&progress),
        };
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("install-update", async move {
            BgResult::UpdateInstalled(ctrl.install_update(info, progress).await)
        });
    }

    fn record_speed_sample(&mut self, snap: &AppSnapshot) {
        let is_connected = snap.tunnel.state == ConnectionState::Connected;
        let conn_changed = is_connected && snap.tunnel.connected_at_ms != self.last_sparkline_conn_at;
        // Reset sparkline history on disconnect OR whenever a new connection session starts
        // (catches tray disconnect -> reconnect cycles that happen while the window is hidden).
        if (!is_connected && self.was_connected_for_sparkline) || conn_changed {
            self.speed_down_history = VecDeque::from(vec![0u64; SPARKLINE_POINTS]);
            self.speed_up_history = VecDeque::from(vec![0u64; SPARKLINE_POINTS]);
            self.last_speed_sample = None;
            self.was_connected_for_sparkline = is_connected;
            self.last_sparkline_conn_at = if is_connected {
                snap.tunnel.connected_at_ms
            } else {
                None
            };
            if !is_connected {
                return;
            }
        }
        self.was_connected_for_sparkline = is_connected;
        if !is_connected {
            return;
        }

        let should_push = self
            .last_speed_sample
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if !should_push {
            return;
        }
        self.last_speed_sample = Some(Instant::now());
        let (down, up) = (snap.tunnel.down_speed_bps, snap.tunnel.up_speed_bps);
        if self.speed_down_history.len() >= SPARKLINE_POINTS {
            self.speed_down_history.pop_front();
        }
        self.speed_down_history.push_back(down);
        if self.speed_up_history.len() >= SPARKLINE_POINTS {
            self.speed_up_history.pop_front();
        }
        self.speed_up_history.push_back(up);
    }

    fn drain_results(&mut self) {
        for err in self.ctrl.take_pending_errors() {
            self.pending_toasts.push(err);
        }
        while let Ok((key, res)) = self.rx.try_recv() {
            self.busy.remove(&key);
            match res {
                BgResult::Connected(Ok(())) => {
                    self.send_desktop_notification(
                        "conn",
                        "LoneShield",
                        &t!("state-connected").to_string(),
                    );
                }
                BgResult::Connected(Err(e)) => self.pending_toasts.push(e),
                BgResult::Disconnected(Err(e)) => self.pending_toasts.push(e),
                BgResult::Disconnected(Ok(())) => {}
                BgResult::SwitchedServer(Ok(())) => self.tray_key = None,
                BgResult::SwitchedServer(Err(e)) => self.pending_toasts.push(e),
                BgResult::AutoSelectUpdated(Ok(())) => self.tray_key = None,
                BgResult::AutoSelectUpdated(Err(e)) => self.pending_toasts.push(e),
                BgResult::LanIp(ip) => {
                    self.lan_ip = ip;
                    self.lan_ip_fetched = true;
                }
                BgResult::DiagnosticsDone(report) => {
                    if let Some(ip) = &report.public_ip {
                        self.public_ip = Some(ip.clone());
                        self.public_ip_country = report.public_ip_country.clone();
                    }
                    self.diag_report = Some(report);
                }
                BgResult::BackupExported(Ok(())) => {
                    self.pending_toasts.push(t!("toast-backup-saved").to_string());
                }
                BgResult::BackupExported(Err(e)) => self.pending_toasts.push(e),
                BgResult::BackupRestored(Ok(count)) => {
                    self.settings_draft = None;
                    self.lan_draft = None;
                    self.language_synced = None;
                    self.theme_synced = None;
                    self.tray_key = None;
                    // Immediately update global Fluent language + RTL flag so System Tray rebuilds
                    // in the restored backup's language even if the main window is minimized!
                    let restored_lang = self
                        .ctrl
                        .data
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .settings
                        .language;
                    locale::install_translations(restored_lang);
                    self.pending_toasts
                        .push(t!("toast-backup-restored", count = count).to_string());
                }
                BgResult::BackupRestored(Err(e)) => self.pending_toasts.push(e),
                BgResult::Unlocked(Ok(())) => {
                    self.pending_toasts
                        .push(t!("toast-network-unlocked").to_string());
                }
                BgResult::Unlocked(Err(e)) => self.pending_toasts.push(e),
                BgResult::DatasetsUpdated(Ok(())) => {
                    self.pending_toasts
                        .push(t!("toast-datasets-updated").to_string());
                }
                BgResult::DatasetsUpdated(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubAdded(Ok((name, count))) => {
                    let msg =
                        t!("servers-sub-added", name = name.as_str(), count = count).to_string();
                    if self.page == Page::Add {
                        self.add_input.clear();
                        self.add_sub_name.clear();
                        self.add_feedback = Some(msg);
                    } else {
                        self.pending_toasts.push(msg);
                    }
                    if count > 0 {
                        self.trigger_test_all_silent();
                    }
                }
                BgResult::SubAdded(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubRefreshed(Ok((total, added, removed))) => {
                    self.pending_toasts.push(
                        t!(
                            "servers-sub-updated",
                            total = total,
                            added = added,
                            removed = removed
                        )
                        .to_string(),
                    );
                    if total > 0 {
                        self.trigger_test_all_silent();
                    }
                }
                BgResult::SubRefreshed(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubsRefreshedAll(ok, fail) => {
                    self.pending_toasts
                        .push(t!("toast-subs-refreshed", ok = ok, fail = fail).to_string());
                    if ok > 0 {
                        self.trigger_test_all_silent();
                    }
                }
                BgResult::StartupSubsRefreshed(_ok, _fail) => {
                    let has_servers = !self
                        .ctrl
                        .data
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .servers
                        .is_empty();
                    if has_servers {
                        self.trigger_test_all_silent();
                    } else {
                        self.pending_startup_connect = false;
                    }
                }
                BgResult::ServerTested(_id, Ok(ms)) => {
                    self.pending_toasts
                        .push(t!("toast-relay-delay", ms = ms).to_string());
                }
                BgResult::ServerTested(_id, Err(e)) => self.pending_toasts.push(e),
                BgResult::AllTested(ok) => {
                    self.pending_toasts
                        .push(t!("toast-all-tested", count = ok).to_string());
                    self.finish_pending_startup_connect();
                }
                BgResult::AllTestedSilent(_ok) => {
                    self.finish_pending_startup_connect();
                }
                BgResult::SpeedTested(_id, Ok((dl, ul))) => {
                    let dl_s = format!("{dl:.1}");
                    let ul_s = format!("{ul:.1}");
                    self.pending_toasts.push(
                        t!(
                            "toast-speed-result",
                            dl = dl_s.as_str(),
                            ul = ul_s.as_str()
                        )
                        .to_string(),
                    );
                }
                BgResult::SpeedTested(_id, Err(e)) => self.pending_toasts.push(e),
                BgResult::FastestSelected(Ok((_id, ms))) => {
                    self.pending_toasts
                        .push(t!("toast-fastest-selected", ms = ms).to_string());
                }
                BgResult::FastestSelected(Err(e)) => self.pending_toasts.push(e),
                BgResult::PublicIp(gen, info) => {
                    if gen != self.ip_fetch_gen {
                        continue;
                    }
                    if self.ip_in_flight_gen == Some(gen) {
                        self.ip_in_flight_gen = None;
                    }
                    if let Some((ip, cc)) = info {
                        self.public_ip = Some(ip);
                        self.public_ip_country = cc;
                    } else {
                        self.public_ip = None;
                        self.public_ip_country = None;
                        if self.ctrl.supervisor.snapshot().state == ConnectionState::Connected
                            && !self.ip_retried_this_conn
                        {
                            self.ip_retried_this_conn = true;
                            self.ip_fetch_gen = self.ip_fetch_gen.wrapping_add(1);
                            let retry_gen = self.ip_fetch_gen;
                            self.ip_in_flight_gen = Some(retry_gen);
                            let ctrl = Arc::clone(&self.ctrl);
                            let tx = self.tx.clone();
                            self.rt.spawn(async move {
                                tokio::time::sleep(Duration::from_secs(3)).await;
                                let res = ctrl.fetch_public_ip().await.ok();
                                let _ = tx.send((
                                    format!("public-ip-{retry_gen}"),
                                    BgResult::PublicIp(retry_gen, res),
                                ));
                                ctrl.wake_ui();
                            });
                        }
                    }
                }
                BgResult::SingboxVersion(verified_path, Ok(v)) => {
                    self.singbox_version_text = Some(v);
                    // Unlock Connect immediately if the user verified a valid custom sing-box.exe path.
                    if let Some(vp) = verified_path {
                        let trimmed = vp.trim().to_string();
                        let saved = self
                            .ctrl
                            .data
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings
                            .singbox_path
                            .trim()
                            .to_string();
                        if !trimmed.is_empty() && trimmed != saved {
                            self.update_settings(|s| s.singbox_path = trimmed);
                        }
                    }
                }
                BgResult::SingboxVersion(_, Err(e)) => {
                    self.singbox_version_text = None;
                    self.pending_toasts.push(e);
                }
                BgResult::UpdateChecked {
                    from_splash,
                    result,
                } => match result {
                    Ok(info) => {
                        let auto_update = self
                            .ctrl
                            .data
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings
                            .auto_update;
                        if from_splash && self.splash.is_visible() {
                            if info.update_available {
                                if auto_update && info.installer_url.is_some() {
                                    self.trigger_install_update(info.clone());
                                } else {
                                    self.splash = SplashState::Offer(info.clone());
                                }
                            } else {
                                self.splash = SplashState::Hidden;
                            }
                        }
                        self.update_info = Some(info);
                    }
                    Err(e) => {
                        if from_splash {
                            if self.splash.is_visible() {
                                self.splash = SplashState::Hidden;
                            }
                        } else {
                            self.pending_toasts.push(e);
                        }
                    }
                },
                BgResult::UpdateInstalled(Ok(())) => self.request_quit(),
                BgResult::UpdateInstalled(Err(e)) => {
                    self.splash = SplashState::Hidden;
                    if e.eq_ignore_ascii_case("Update cancelled") {
                        self.pending_toasts
                            .push(t!("toast-update-cancelled").to_string());
                    } else {
                        self.pending_toasts.push(e);
                    }
                }
            }
        }
    }

    fn send_desktop_notification(&self, key: &str, title: &str, body: &str) {
        if let Some(n) = &self.notifications {
            let _ = n.send(key, Notification::new(title).body(body));
        }
    }

    fn maybe_refresh_ip(&mut self, state: ConnectionState, connected_at_ms: Option<u64>) {
        let key = (state, connected_at_ms);
        if self.last_ip_fetch_key == Some(key) {
            return;
        }
        if matches!(state, ConnectionState::Connected | ConnectionState::Disconnected) {
            self.last_ip_fetch_key = Some(key);
            self.ip_retried_this_conn = false;
            self.trigger_refresh_public_ip();
        }
    }

    /// Registers/unregisters `Ctrl+Alt+L` cleanly without retrying every frame when taken by another app.
    fn sync_hotkey(&mut self, enabled: bool) {
        let Some(shortcuts) = &self.shortcuts else {
            return;
        };
        let Some(combo) = Shortcut::parse("ctrl-alt-l") else {
            return;
        };
        if enabled {
            if matches!(self.hotkey_state, HotkeyState::Idle) {
                match shortcuts.register(combo, "Toggle LoneShield VPN") {
                    Ok(()) => self.hotkey_state = HotkeyState::Registered,
                    Err(e) => self.hotkey_state = HotkeyState::Failed(e.to_string()),
                }
            }
        } else {
            if matches!(self.hotkey_state, HotkeyState::Registered) {
                shortcuts.unregister(combo);
            }
            self.hotkey_state = HotkeyState::Idle;
        }
    }

    fn sync_tray(&mut self, snap: &AppSnapshot) {
        let Some(tray) = &self.tray else {
            return;
        };
        let s = &snap.persisted.settings;
        let key = (
            snap.tray_rev,
            snap.tunnel.state,
            snap.tunnel.auto_select_active,
            snap.singbox_found,
        );
        if self.tray_key == Some(key) && self.tray_server_name == snap.tunnel.server_name {
            return;
        }
        self.tray_key = Some(key);
        self.tray_server_name.clear();
        self.tray_server_name.push_str(&snap.tunnel.server_name);

        let active = snap.tunnel.state.is_active();
        let stopping = snap.tunnel.state == ConnectionState::Stopping;
        let transitioning = matches!(
            snap.tunnel.state,
            ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
        );
        let can_connect = snap.singbox_found && !snap.persisted.servers.is_empty();

        let active_title = if snap.tunnel.auto_select_active {
            t!("tray-auto-fastest").to_string()
        } else {
            clean_server_label(&snap.tunnel.server_name)
        };
        let status_text = if active && !active_title.is_empty() {
            format!("{} — {active_title}", state_label(snap.tunnel.state))
        } else {
            state_label(snap.tunnel.state)
        };
        let desired_icon = TrayIconKind::from_state(snap.tunnel.state);
        if self.tray_icon_kind != Some(desired_icon) {
            if let Some(icons) = &self.tray_icons {
                tray.set_icon(icons.get(desired_icon));
                self.tray_icon_kind = Some(desired_icon);
            }
        }
        tray.set_tooltip(&format!("LoneShield: {status_text}"));

        let toggle_id = if active { "disconnect" } else { "connect" };
        let toggle_label = if active {
            t!("tray-disconnect").to_string()
        } else {
            t!("tray-connect").to_string()
        };
        let toggle_disabled = if active { stopping } else { !can_connect };

        let mode_menu = TrayMenu::new()
            .item(
                TrayItem::new("mode:vpn", t!("mode-vpn").to_string())
                    .checked(s.tunnel_mode == TunnelMode::Vpn)
                    .disabled(active),
            )
            .item(
                TrayItem::new("mode:gaming", t!("mode-gaming").to_string())
                    .checked(s.tunnel_mode == TunnelMode::Gaming)
                    .disabled(active),
            )
            .item(
                TrayItem::new("mode:proxy", t!("mode-proxy").to_string())
                    .checked(s.tunnel_mode == TunnelMode::Proxy)
                    .disabled(active),
            );

        let mut menu = TrayMenu::new()
            .item(TrayItem::new("status", status_text).disabled(true))
            .separator()
            .item(TrayItem::new("open", t!("tray-open").to_string()))
            .item(TrayItem::new(toggle_id, toggle_label).disabled(toggle_disabled))
            .separator()
            .submenu(t!("tray-mode").to_string(), mode_menu);

        if !snap.persisted.servers.is_empty() {
            let mut srv_menu = TrayMenu::new();
            if snap.persisted.servers.len() >= 2 {
                srv_menu = srv_menu
                    .item(
                        TrayItem::new("srv:auto", t!("tray-auto-fastest").to_string())
                            .checked(s.auto_select_fastest)
                            .disabled(transitioning),
                    )
                    .separator();
            }
            let active_id = snap.persisted.active_server_id.as_deref();
            let mut ordered: Vec<&crate::state::ServerNode> =
                snap.persisted.servers.iter().collect();
            ordered.sort_by_key(|n| !n.favorite);
            let mut shown: Vec<&crate::state::ServerNode> = ordered.into_iter().take(12).collect();
            if let Some(aid) = active_id {
                if !shown.iter().any(|n| n.id == aid) {
                    if let Some(act_node) = snap.persisted.servers.iter().find(|n| n.id == aid) {
                        if shown.len() == 12 {
                            shown.pop();
                        }
                        shown.push(act_node);
                    }
                }
            }
            for node in shown {
                let is_sel = !s.auto_select_fastest && active_id == Some(node.id.as_str());
                let star = if node.favorite { "★ " } else { "" };
                srv_menu = srv_menu.item(
                    TrayItem::new(
                        format!("srv:{}", node.id),
                        format!(
                            "{star}{} ({})",
                            clean_server_label(&node.name),
                            node.protocol.protocol_label()
                        ),
                    )
                    .checked(is_sel)
                    .disabled(transitioning),
                );
            }
            if snap.persisted.servers.len() > 12 {
                srv_menu = srv_menu
                    .separator()
                    .item(TrayItem::new("open-servers", t!("tray-more-servers").to_string()));
            }
            menu = menu.submenu(t!("tray-servers").to_string(), srv_menu);
        }

        menu = menu
            .separator()
            .item(TrayItem::new("quit", t!("tray-quit").to_string()));
        tray.set_menu(&menu);
    }

    /// Flagship Persistent Vertical Sidebar Rail (Right in Persian RTL, Left in English LTR):
    /// Brand lockup, 5 RTL-mirrored navigation items with glowing leading accent bar,
    /// persistent mini live connection status card with 1-click connect/disconnect toggle,
    /// and compact Theme / Language / Quit utility footer.
    fn render_sidebar(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        let pal = theme::palette();
        let rtl = locale::is_rtl();
        let dark = snap.persisted.settings.dark_mode;
        let lang = snap.persisted.settings.language;
        let active_nav = if self.page == Page::Add {
            Page::Servers
        } else {
            self.page
        };
        let tun = &snap.tunnel;
        let connected = tun.state == ConnectionState::Connected;
        let running = tun.state.is_active();
        let active_server = snap
            .persisted
            .active_server_id
            .as_ref()
            .and_then(|id| snap.persisted.servers.iter().find(|s| &s.id == id));
        let can_connect = snap.singbox_found
            && (active_server.is_some()
                || (snap.persisted.settings.auto_select_fastest
                    && !snap.persisted.servers.is_empty()));
        let can_toggle = match tun.state {
            ConnectionState::Connected | ConnectionState::Starting | ConnectionState::Reconnecting => {
                true
            }
            ConnectionState::Stopping => false,
            ConnectionState::Disconnected | ConnectionState::Error => can_connect,
        };

        let mut nav_target: Option<Page> = None;
        let mut toggle_tunnel = false;
        let mut toggle_lang = false;
        let mut toggle_theme = false;
        let mut ask_quit = false;

        let server_count = snap.persisted.servers.len();
        let srv_count_str = server_count.to_string();
        let lan_active = snap.persisted.settings.lan_share;

        ui.column()
            .w(208)
            .h_fill()
            .px(12)
            .py(16)
            .gap(12)
            .bg(pal.topbar)
            .items_stretch()
            .children(|ui| {
                // 1. Brand Lockup
                ui.row()
                    .w_fill()
                    .px(4)
                    .items_center()
                    .gap(10)
                    .children(|ui| {
                        let draw_logo = |ui: &mut Ui<'_>| {
                            if let Some(icon) = self.brand_mark.as_ref() {
                                ui.image(icon).w(30).h(30);
                            }
                        };
                        let draw_titles = |ui: &mut Ui<'_>| {
                            let col = ui.column().w_fill().gap(1);
                            let col = if rtl { col.items_end() } else { col.items_start() };
                            col.children(|ui| {
                                ui.heading("LoneShield").text_size(16).font_bold();
                                ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .text_size(11)
                                    .muted();
                            });
                        };
                        if rtl {
                            draw_titles(ui);
                            draw_logo(ui);
                        } else {
                            draw_logo(ui);
                            draw_titles(ui);
                        }
                    });

                hairline(ui);

                // 2. Primary Vertical Navigation
                ui.column().w_fill().gap(3).items_stretch().children(|ui| {
                    if sidebar_nav_item(
                        ui,
                        active_nav == Page::Home,
                        IconName::Home,
                        &t!("nav-home").to_string(),
                        None,
                    ) {
                        nav_target = Some(Page::Home);
                    }
                    if sidebar_nav_item(
                        ui,
                        active_nav == Page::Servers,
                        IconName::Server,
                        &t!("nav-servers").to_string(),
                        (server_count > 0).then_some((srv_count_str.as_str(), pal.text_faint)),
                    ) {
                        nav_target = Some(Page::Servers);
                    }
                    if sidebar_nav_item(
                        ui,
                        active_nav == Page::Rules,
                        IconName::GitBranch,
                        &t!("nav-rules").to_string(),
                        None,
                    ) {
                        nav_target = Some(Page::Rules);
                    }
                    if sidebar_nav_item(
                        ui,
                        active_nav == Page::Tools,
                        IconName::Wrench,
                        &t!("nav-tools").to_string(),
                        lan_active.then_some(("", pal.success)),
                    ) {
                        nav_target = Some(Page::Tools);
                    }
                    if sidebar_nav_item(
                        ui,
                        active_nav == Page::Settings,
                        IconName::Settings,
                        &t!("nav-settings").to_string(),
                        None,
                    ) {
                        nav_target = Some(Page::Settings);
                    }
                });

                // Flexible spacer anchors persistent connection card + utilities at bottom
                ui.column().fill().children(|_| {});

                // 3. Persistent Mini Connection Status Card (always visible across all pages!)
                let status_col = state_color(tun.state);
                let raw_name = if running {
                    if tun.auto_select_active {
                        None
                    } else {
                        Some(tun.server_name.as_str())
                    }
                } else if snap.persisted.settings.auto_select_fastest && server_count >= 2 {
                    None
                } else {
                    active_server.map(|s| s.name.as_str())
                };
                let (flag_code, srv_label) = match raw_name {
                    Some(raw) => extract_country_and_clean_name(raw),
                    None if (running && tun.auto_select_active)
                        || (snap.persisted.settings.auto_select_fastest && server_count >= 2) =>
                    {
                        (None, t!("tray-auto-fastest").to_string())
                    }
                    None => (None, t!("dash-no-servers-short").to_string()),
                };

                let card_bg = if connected {
                    pal.success.alpha(if dark { 0.11 } else { 0.09 })
                } else {
                    pal.surface_elevated
                };
                ui.column()
                    .w_fill()
                    .p(11)
                    .gap(8)
                    .bg(card_bg)
                    .border(
                        1,
                        if connected {
                            pal.success.alpha(0.28)
                        } else {
                            pal.border
                        },
                    )
                    .rounded(12)
                    .items_stretch()
                    .children(|ui| {
                        // Top status + ping
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let draw_st = |ui: &mut Ui<'_>| {
                                    ui.row().items_center().gap(6).children(|ui| {
                                        if rtl {
                                            ui.text(state_label(tun.state))
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(status_col);
                                            status_dot(ui, status_col);
                                        } else {
                                            status_dot(ui, status_col);
                                            ui.text(state_label(tun.state))
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(status_col);
                                        }
                                    });
                                };
                                let draw_ms = |ui: &mut Ui<'_>| {
                                    if connected {
                                        if let Some(ms) = tun.latency_ms {
                                            ui.text(format!("{ms} ms"))
                                                .text_sm()
                                                .font_medium()
                                                .text_color(theme::latency_color(ms))
                                                .tabular_nums(true);
                                        }
                                    }
                                };
                                if rtl {
                                    draw_ms(ui);
                                    draw_st(ui);
                                } else {
                                    draw_st(ui);
                                    draw_ms(ui);
                                }
                            });

                        // Active server flag + name + quick 1-click power button
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(6)
                            .children(|ui| {
                                let draw_srv = |ui: &mut Ui<'_>| {
                                    let r = ui.row().w_fill().items_center().gap(6);
                                    let r = if rtl { r.justify_end() } else { r };
                                    r.children(|ui| {
                                        if rtl {
                                            ui.text(&srv_label).text_sm().muted().truncate();
                                            if let Some(cc) = &flag_code {
                                                country_flag_canvas(ui, cc);
                                            }
                                        } else {
                                            if let Some(cc) = &flag_code {
                                                country_flag_canvas(ui, cc);
                                            }
                                            ui.text(&srv_label).text_sm().muted().truncate();
                                        }
                                    });
                                };
                                let mut draw_pwr = |ui: &mut Ui<'_>| {
                                    let tip = if running {
                                        t!("action-disconnect").to_string()
                                    } else {
                                        t!("action-connect").to_string()
                                    };
                                    let btn = ui
                                        .button(&tip)
                                        .icon(if connected {
                                            IconName::Power
                                        } else {
                                            IconName::ShieldCheck
                                        })
                                        .icon_only()
                                        .small()
                                        .disabled(!can_toggle)
                                        .tooltip(&tip);
                                    let resp = if connected {
                                        btn.danger()
                                    } else {
                                        btn.primary()
                                    };
                                    if resp.clicked() && can_toggle {
                                        toggle_tunnel = true;
                                    }
                                };
                                if rtl {
                                    draw_pwr(ui);
                                    draw_srv(ui);
                                } else {
                                    draw_srv(ui);
                                    draw_pwr(ui);
                                }
                            });
                    });

                hairline(ui);

                // 4. Compact Utility Footer (Theme | EN/FA | Quit)
                ui.row()
                    .w_fill()
                    .items_center()
                    .justify_between()
                    .gap(4)
                    .children(|ui| {
                        let lang_lbl = match lang {
                            Language::En => "فارسی",
                            Language::Fa => "EN",
                        };
                        if ui
                            .button(t!("theme-switch-tooltip"))
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(t!("theme-switch-tooltip"))
                            .clicked()
                        {
                            toggle_theme = true;
                        }
                        if ui
                            .button(lang_lbl)
                            .icon(IconName::Globe)
                            .ghost()
                            .small()
                            .tooltip(t!("lang-switch-tooltip"))
                            .clicked()
                        {
                            toggle_lang = true;
                        }
                        if ui
                            .button(t!("nav-quit"))
                            .icon(IconName::LogOut)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(t!("nav-quit"))
                            .clicked()
                        {
                            ask_quit = true;
                        }
                    });
            });

        if let Some(target) = nav_target {
            self.page = target;
        }
        if toggle_tunnel {
            match tun.state {
                ConnectionState::Connected
                | ConnectionState::Starting
                | ConnectionState::Reconnecting => self.trigger_disconnect(),
                ConnectionState::Disconnected | ConnectionState::Error => self.trigger_connect(),
                ConnectionState::Stopping => {}
            }
        }
        if toggle_theme {
            self.request_toggle_dark_mode();
        }
        if toggle_lang {
            self.request_toggle_language();
        }
        if ask_quit || self.pending_quit_confirm {
            self.pending_quit_confirm = false;
            if snap.tunnel.state.is_active() {
                ui.open_dialog("quit-confirm");
            } else {
                self.request_quit();
            }
        }

        if ui
            .alert_dialog("quit-confirm", t!("nav-quit-confirm-title"))
            .description(t!("nav-quit-confirm-desc"))
            .confirm(t!("nav-quit-confirm-btn"))
            .danger()
            .confirmed()
        {
            self.request_quit();
        }
    }

    /// Clean 3-Tab Static Network Tools Workspace:
    /// LAN Sharing, Quick Diagnostics & DNS Leak Test, and Live Connection & System Logs.
    fn render_tools_hub(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        let pal = theme::palette();
        let log_total = self.ctrl.log_count();
        let diag_badge = self.diag_report.as_ref().map(|r| {
            let pass = r.checks.iter().filter(|c| c.status == CheckStatus::Pass).count();
            let fail = r.checks.iter().filter(|c| c.status == CheckStatus::Fail).count();
            if fail > 0 {
                (format!("{}: {fail}", t!("diag-status-fail")), pal.danger)
            } else {
                (format!("{}: {pass}", t!("diag-status-pass")), pal.success)
            }
        });
        let lan_on = snap.persisted.settings.lan_share;
        let lan_port = snap.persisted.settings.lan_port;
        let running_diag = self.is_busy("diagnostics");
        let active_tab = self.open_tool;

        static_page(ui, |ui| {
            page_banner(
                ui,
                t!("tools-title").to_string(),
                t!("tools-subtitle").to_string(),
                |ui| match active_tab {
                    ToolTab::Sharing => {
                        if ui
                            .button(t!("action-refresh"))
                            .icon(IconName::Refresh)
                            .outline()
                            .small()
                            .loading(self.is_busy("lan-ip"))
                            .clicked()
                        {
                            self.trigger_refresh_lan_ip();
                        }
                    }
                    ToolTab::Diagnostics => {
                        let lbl = if running_diag {
                            t!("diag-running")
                        } else {
                            t!("diag-run")
                        };
                        if ui
                            .button(lbl)
                            .icon(IconName::Zap)
                            .primary()
                            .small()
                            .loading(running_diag)
                            .clicked()
                        {
                            self.trigger_run_diagnostics();
                        }
                    }
                    ToolTab::Logs => {
                        if ui
                            .button(t!("action-clear"))
                            .icon(IconName::Trash)
                            .outline()
                            .small()
                            .clicked()
                        {
                            self.ctrl.clear_logs();
                        }
                    }
                },
            );

            let tabs = [
                (
                    ToolTab::Sharing,
                    IconName::Wifi,
                    t!("sharing-title").to_string(),
                    lan_on.then(|| (format!("{}:{lan_port}", t!("dash-lan-on")), pal.success)),
                ),
                (
                    ToolTab::Diagnostics,
                    IconName::Zap,
                    t!("nav-diagnostics").to_string(),
                    diag_badge,
                ),
                (
                    ToolTab::Logs,
                    IconName::FileText,
                    t!("nav-logs").to_string(),
                    (log_total > 0).then(|| (log_total.to_string(), pal.route_proxy)),
                ),
            ];
            tab_bar(ui, &mut self.open_tool, &tabs);

            ui.column().fill().items_stretch().children(|ui| match self.open_tool {
                ToolTab::Sharing => sharing::render_sharing_body(ui, self, snap),
                ToolTab::Diagnostics => diagnostics::render_diagnostics_body(ui, self, snap),
                ToolTab::Logs => logs::render_logs_body(ui, self, snap),
            });
        });
    }

    /// Whisper-Clean Integrated Frameless Custom Titlebar (`h = 36px`):
    /// Removes redundant logo/ping duplication (already displayed cleanly in the persistent Sidebar),
    /// keeping only balanced drag regions, a centered `Ctrl+K` Command Palette pill, and native
    /// Windows 11 Snap Layout window controls.
    fn render_titlebar(&mut self, ui: &mut Ui<'_>, _snap: &AppSnapshot) {
        let pal = theme::palette();
        let rtl = locale::is_rtl();
        let maximized = ui.window_maximized();
        let mut open_palette = false;
        let mut do_min = false;
        let mut do_max = false;
        let mut do_close = false;

        ui.row()
            .w_fill()
            .h(36)
            .px(10)
            .gap(10)
            .bg(pal.topbar)
            .items_center()
            .justify_between()
            .drag_window()
            .children(|ui| {
                // Balanced left drag spacer (keeps Ctrl+K search pill dead-center without duplicating sidebar brand)
                ui.row().w_fill().h_fill().drag_window().children(|_| {});

                // Center clickable Command Palette trigger pill (`Ctrl+K`)
                let (_, pal_resp) = ui
                    .row()
                    .w(320)
                    .h(25)
                    .px(10)
                    .gap(8)
                    .bg(pal.surface)
                    .border(1, pal.border)
                    .rounded(8)
                    .items_center()
                    .justify_between()
                    .hover(|s| s.border(1, pal.border_strong).bg(pal.surface_elevated))
                    .children_with_response(|ui| {
                        let draw_hint = |ui: &mut Ui<'_>| {
                            ui.row().items_center().gap(6).children(|ui| {
                                if rtl {
                                    ui.text(t!("cmd-trigger")).text_size(11.5).muted().truncate();
                                    ui.icon(IconName::Search).text_color(pal.text_faint);
                                } else {
                                    ui.icon(IconName::Search).text_color(pal.text_faint);
                                    ui.text(t!("cmd-trigger")).text_size(11.5).muted().truncate();
                                }
                            });
                        };
                        let draw_kbd = |ui: &mut Ui<'_>| {
                            ui.row()
                                .px(6)
                                .py(1)
                                .bg(pal.surface_elevated)
                                .border(1, pal.border)
                                .rounded(5)
                                .items_center()
                                .children(|ui| {
                                    ui.text("Ctrl+K").text_size(10.5).mono().muted();
                                });
                        };
                        if rtl {
                            draw_kbd(ui);
                            draw_hint(ui);
                        } else {
                            draw_hint(ui);
                            draw_kbd(ui);
                        }
                    });
                if pal_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if pal_resp.clicked() {
                    open_palette = true;
                }

                // Right drag spacer + Native Windows-style frameless window controls
                ui.row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_end()
                    .gap(2)
                    .children(|ui| {
                        ui.row().w_fill().h_fill().drag_window().children(|_| {});

                        let min_lbl = t!("win-minimize").to_string();
                        if ui
                            .button(&min_lbl)
                            .icon(IconName::Minus)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(&min_lbl)
                            .clicked()
                        {
                            do_min = true;
                        }

                        let max_lbl = if maximized {
                            t!("win-restore").to_string()
                        } else {
                            t!("win-maximize").to_string()
                        };
                        if ui
                            .button(&max_lbl)
                            .icon(if maximized {
                                IconName::WindowRestore
                            } else {
                                IconName::WindowMaximize
                            })
                            .icon_only()
                            .ghost()
                            .small()
                            .maximize_button()
                            .tooltip(&max_lbl)
                            .clicked()
                        {
                            do_max = true;
                        }

                        let close_lbl = t!("win-close").to_string();
                        if ui
                            .button(&close_lbl)
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(&close_lbl)
                            .clicked()
                        {
                            do_close = true;
                        }
                    });
            });

        hairline(ui);

        if open_palette && !any_blocking_modal_open(ui) {
            self.cmd_query.clear();
            self.cmd_last_query.clear();
            self.cmd_selected = 0;
            ui.open_dialog("command-palette");
        }
        if do_min {
            ui.minimize_window();
        }
        if do_max {
            ui.set_window_maximized(!maximized);
        }
        if do_close {
            ui.request_close();
        }
    }

    /// Raycast / Linear-style `Ctrl+K` Quick Command Palette for instant server switching & actions.
    fn render_command_palette(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        if !ui.is_dialog_open("command-palette") {
            if self.cmd_was_open {
                self.cmd_query.clear();
                self.cmd_last_query.clear();
                self.cmd_selected = 0;
                self.cmd_was_open = false;
            }
            return;
        }
        self.cmd_was_open = true;

        let pal = theme::palette();
        let dark = theme::is_dark();
        let rtl = locale::is_rtl();
        let running = snap.tunnel.state.is_active();
        let s = &snap.persisted.settings;
        let latencies = self.ctrl.latencies_snapshot();
        let transitioning = self.is_tunnel_busy()
            || matches!(
                snap.tunnel.state,
                ConnectionState::Starting | ConnectionState::Stopping | ConnectionState::Reconnecting
            );
        let active_server = snap
            .persisted
            .active_server_id
            .as_ref()
            .and_then(|id| snap.persisted.servers.iter().find(|n| &n.id == id));
        let can_connect = snap.singbox_found
            && (active_server.is_some()
                || (s.auto_select_fastest && !snap.persisted.servers.is_empty()));
        let can_toggle = match snap.tunnel.state {
            ConnectionState::Connected | ConnectionState::Starting | ConnectionState::Reconnecting => {
                true
            }
            ConnectionState::Stopping => false,
            ConnectionState::Disconnected | ConnectionState::Error => can_connect,
        };

        #[derive(Clone)]
        enum CmdAction {
            ToggleConnect,
            PasteClipboard,
            TestAll,
            UseFastest,
            TogglePingMode,
            ToggleRouting,
            ToggleKillSwitch,
            ToggleTheme,
            ToggleLang,
            GoPage(Page),
            GoTool(ToolTab),
            SwitchServer(String),
        }

        let mut triggered: Option<CmdAction> = None;

        ui.dialog("command-palette")
            .title(t!("cmd-title"))
            .children(|ui| {
                ui.column().w(464).gap(10).items_stretch().children(|ui| {
                    // Intercept Up/Down BEFORE the autofocused text_input claims KeySet::EDITING,
                    // so keyboard navigation works seamlessly while typing in the search bar.
                    let nav_down = ui.take_key(Key::Down);
                    let nav_up = ui.take_key(Key::Up);

                    let input_submitted = ui
                        .text_input(&mut self.cmd_query)
                        .placeholder(t!("cmd-placeholder"))
                        .autofocus()
                        .w_fill()
                        .submitted();

                    if self.cmd_query != self.cmd_last_query {
                        self.cmd_selected = 0;
                        self.cmd_last_query = self.cmd_query.clone();
                    }

                    let q = normalize_search(&self.cmd_query);

                    let mut actions: Vec<(IconName, String, String, CmdAction)> = Vec::new();
                    if can_toggle {
                        actions.push((
                            if running {
                                IconName::Power
                            } else {
                                IconName::ShieldCheck
                            },
                            if running {
                                t!("action-disconnect").to_string()
                            } else {
                                t!("action-connect").to_string()
                            },
                            "Ctrl+Alt+L".into(),
                            CmdAction::ToggleConnect,
                        ));
                    }
                    if !snap.persisted.servers.is_empty() && !transitioning {
                        actions.push((
                            IconName::Zap,
                            t!("servers-test-all").to_string(),
                            match s.ping_mode {
                                PingMode::RealDelay => "HTTP".into(),
                                PingMode::Tcp => "TCP".into(),
                            },
                            CmdAction::TestAll,
                        ));
                        actions.push((
                            IconName::Sparkle,
                            t!("servers-use-fastest").to_string(),
                            String::new(),
                            CmdAction::UseFastest,
                        ));
                    }
                    actions.push((
                        IconName::Zap,
                        format!(
                            "{} ({} → {})",
                            t!("servers-col-ping"),
                            match s.ping_mode {
                                PingMode::RealDelay => "HTTP",
                                PingMode::Tcp => "TCP",
                            },
                            match s.ping_mode {
                                PingMode::RealDelay => "TCP",
                                PingMode::Tcp => "HTTP",
                            }
                        ),
                        String::new(),
                        CmdAction::TogglePingMode,
                    ));
                    if !running {
                        actions.push((
                            IconName::GitBranch,
                            if s.routing_mode == RoutingMode::Smart {
                                t!("routing-global").to_string()
                            } else {
                                t!("routing-smart").to_string()
                            },
                            String::new(),
                            CmdAction::ToggleRouting,
                        ));
                    }
                    if snap.can_kill_switch {
                        actions.push((
                            IconName::Shield,
                            t!("dash-kill-switch-short").to_string(),
                            if s.kill_switch {
                                t!("state-on").to_string()
                            } else {
                                t!("state-off").to_string()
                            },
                            CmdAction::ToggleKillSwitch,
                        ));
                    }
                    actions.extend([
                        (
                            if s.dark_mode {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            },
                            t!("theme-switch-tooltip").to_string(),
                            String::new(),
                            CmdAction::ToggleTheme,
                        ),
                        (
                            IconName::Globe,
                            t!("lang-switch-tooltip").to_string(),
                            String::new(),
                            CmdAction::ToggleLang,
                        ),
                        (
                            IconName::Clipboard,
                            t!("cmd-paste-import").to_string(),
                            "Ctrl+V".into(),
                            CmdAction::PasteClipboard,
                        ),
                        (
                            IconName::Plus,
                            t!("nav-add-connection").to_string(),
                            String::new(),
                            CmdAction::GoPage(Page::Add),
                        ),
                        (
                            IconName::Wifi,
                            t!("sharing-title").to_string(),
                            String::new(),
                            CmdAction::GoTool(ToolTab::Sharing),
                        ),
                        (
                            IconName::Zap,
                            t!("nav-diagnostics").to_string(),
                            String::new(),
                            CmdAction::GoTool(ToolTab::Diagnostics),
                        ),
                        (
                            IconName::FileText,
                            t!("nav-logs").to_string(),
                            String::new(),
                            CmdAction::GoTool(ToolTab::Logs),
                        ),
                        (
                            IconName::Settings,
                            t!("nav-settings").to_string(),
                            String::new(),
                            CmdAction::GoPage(Page::Settings),
                        ),
                    ]);

                    let matched_actions: Vec<_> = actions
                        .into_iter()
                        .filter(|(_, label, hint, _)| {
                            q.is_empty()
                                || normalize_search(label).contains(&q)
                                || normalize_search(hint).contains(&q)
                        })
                        .collect();

                    let mut matched_servers: Vec<_> = if transitioning {
                        Vec::new()
                    } else {
                        snap.persisted
                            .servers
                            .iter()
                            .filter(|srv| {
                                if q.is_empty() {
                                    return true;
                                }
                                let (cc, clean) = extract_country_and_clean_name(&srv.name);
                                normalize_search(&srv.name).contains(&q)
                                    || normalize_search(&clean).contains(&q)
                                    || normalize_search(&srv.server).contains(&q)
                                    || normalize_search(srv.protocol.protocol_label()).contains(&q)
                                    || cc
                                        .as_deref()
                                        .map(country_search_keywords)
                                        .is_some_and(|kw| normalize_search(kw).contains(&q))
                            })
                            .collect()
                    };
                    matched_servers.sort_by_key(|srv| !srv.favorite);

                    let total_items = matched_actions.len() + matched_servers.len();
                    if total_items > 0 {
                        self.cmd_selected = self.cmd_selected.min(total_items - 1);
                        if nav_down {
                            self.cmd_selected = (self.cmd_selected + 1) % total_items;
                        } else if nav_up {
                            self.cmd_selected = (self.cmd_selected + total_items - 1) % total_items;
                        }
                        if input_submitted || ui.key_pressed(Key::Enter) {
                            if self.cmd_selected < matched_actions.len() {
                                triggered = Some(matched_actions[self.cmd_selected].3.clone());
                            } else {
                                let srv_idx = self.cmd_selected - matched_actions.len();
                                if let Some(srv) = matched_servers.get(srv_idx) {
                                    triggered = Some(CmdAction::SwitchServer(srv.id.clone()));
                                }
                            }
                        }
                    } else {
                        self.cmd_selected = 0;
                    }

                    let sel_bg = pal.primary.alpha(if dark { 0.18 } else { 0.12 });
                    let sel_border = pal.primary.alpha(0.38);

                    ui.scroll().w_fill().h(320).children(|ui| {
                        ui.column().w_fill().gap(4).items_stretch().children(|ui| {
                            if matched_actions.is_empty() && matched_servers.is_empty() {
                                ui.column()
                                    .w_fill()
                                    .py(36)
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(t!("cmd-empty")).text_sm().muted();
                                    });
                                return;
                            }

                            if !matched_actions.is_empty() {
                                {
                                    let hdr_txt = t!("cmd-section-actions").to_string();
                                    let hdr = ui
                                        .text(&hdr_txt)
                                        .text_size(11)
                                        .font_semibold()
                                        .muted();
                                    if rtl {
                                        hdr.text_align(rtl_right_align(&hdr_txt));
                                    }
                                }
                                for (idx, (icon, label, hint, act)) in
                                    matched_actions.iter().enumerate()
                                {
                                    let is_sel = idx == self.cmd_selected;
                                    let row = ui
                                        .row()
                                        .w_fill()
                                        .h(34)
                                        .px(10)
                                        .gap(8)
                                        .rounded(8)
                                        .items_center()
                                        .justify_between()
                                        .hover(|st| st.bg(pal.surface_elevated));
                                    let row = if is_sel {
                                        row.bg(sel_bg).border(1, sel_border)
                                    } else {
                                        row
                                    };
                                    let (_, r) = row.children_with_response(|ui| {
                                        let draw_lbl = |ui: &mut Ui<'_>| {
                                            let lr = ui.row().w_fill().items_center().gap(8);
                                            let lr = if rtl { lr.justify_end() } else { lr };
                                            lr.children(|ui| {
                                                if rtl {
                                                    ui.text(label)
                                                        .text_sm()
                                                        .font_medium()
                                                        .truncate();
                                                    ui.icon(*icon).text_color(pal.primary_hover);
                                                } else {
                                                    ui.icon(*icon).text_color(pal.primary_hover);
                                                    ui.text(label)
                                                        .text_sm()
                                                        .font_medium()
                                                        .truncate();
                                                }
                                            });
                                        };
                                        let draw_hint = |ui: &mut Ui<'_>| {
                                            if !hint.is_empty() {
                                                ui.text(hint).text_size(11).mono().muted();
                                            }
                                        };
                                        if rtl {
                                            draw_hint(ui);
                                            draw_lbl(ui);
                                        } else {
                                            draw_lbl(ui);
                                            draw_hint(ui);
                                        }
                                    });
                                    if r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if r.clicked() {
                                        triggered = Some(act.clone());
                                    }
                                }
                            }

                            if !matched_servers.is_empty() {
                                if !matched_actions.is_empty() {
                                    hairline(ui);
                                }
                                {
                                    let hdr_txt = t!("cmd-section-servers").to_string();
                                    let hdr = ui
                                        .text(&hdr_txt)
                                        .text_size(11)
                                        .font_semibold()
                                        .muted();
                                    if rtl {
                                        hdr.text_align(rtl_right_align(&hdr_txt));
                                    }
                                }
                                for (s_idx, srv) in matched_servers.iter().enumerate() {
                                    let flat_idx = matched_actions.len() + s_idx;
                                    let is_sel = flat_idx == self.cmd_selected;
                                    let (cc, clean) = extract_country_and_clean_name(&srv.name);
                                    let lat = latencies.get(&srv.id).copied().flatten();
                                    let row = ui
                                        .row()
                                        .w_fill()
                                        .h(34)
                                        .px(10)
                                        .gap(8)
                                        .rounded(8)
                                        .items_center()
                                        .justify_between()
                                        .hover(|st| st.bg(pal.surface_elevated));
                                    let row = if is_sel {
                                        row.bg(sel_bg).border(1, sel_border)
                                    } else {
                                        row
                                    };
                                    let (_, r) = row.children_with_response(|ui| {
                                        let draw_srv = |ui: &mut Ui<'_>| {
                                            let sr = ui.row().w_fill().items_center().gap(7);
                                            let sr = if rtl { sr.justify_end() } else { sr };
                                            sr.children(|ui| {
                                                if rtl {
                                                    ui.text(srv.protocol.protocol_label())
                                                        .text_size(11)
                                                        .text_color(pal.route_proxy);
                                                    ui.text(&clean)
                                                        .text_sm()
                                                        .font_medium()
                                                        .truncate();
                                                    if let Some(c) = &cc {
                                                        country_flag_canvas(ui, c);
                                                    }
                                                    if srv.favorite {
                                                        ui.icon(IconName::Star)
                                                            .text_color(pal.warning);
                                                    }
                                                } else {
                                                    if srv.favorite {
                                                        ui.icon(IconName::Star)
                                                            .text_color(pal.warning);
                                                    }
                                                    if let Some(c) = &cc {
                                                        country_flag_canvas(ui, c);
                                                    }
                                                    ui.text(&clean)
                                                        .text_sm()
                                                        .font_medium()
                                                        .truncate();
                                                    ui.text(srv.protocol.protocol_label())
                                                        .text_size(11)
                                                        .text_color(pal.route_proxy);
                                                }
                                            });
                                        };
                                        let draw_ms = |ui: &mut Ui<'_>| {
                                            if let Some(ms) = lat {
                                                pill(
                                                    ui,
                                                    format!("{ms} ms"),
                                                    theme::latency_color(ms),
                                                );
                                            }
                                        };
                                        if rtl {
                                            draw_ms(ui);
                                            draw_srv(ui);
                                        } else {
                                            draw_srv(ui);
                                            draw_ms(ui);
                                        }
                                    });
                                    if r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if r.clicked() {
                                        triggered = Some(CmdAction::SwitchServer(srv.id.clone()));
                                    }
                                }
                            }
                        });
                    });
                });
            });

        if ui.dialog_dismissed("command-palette") {
            self.cmd_query.clear();
            self.cmd_last_query.clear();
            self.cmd_selected = 0;
        }

        if let Some(act) = triggered {
            self.cmd_query.clear();
            self.cmd_last_query.clear();
            self.cmd_selected = 0;
            ui.close_dialog("command-palette");
            match act {
                CmdAction::ToggleConnect => {
                    if running {
                        self.trigger_disconnect();
                    } else {
                        self.trigger_connect();
                    }
                }
                CmdAction::PasteClipboard => self.trigger_paste_import(ui),
                CmdAction::TestAll => self.trigger_test_all(),
                CmdAction::UseFastest => self.trigger_select_fastest(),
                CmdAction::TogglePingMode => {
                    let next = match s.ping_mode {
                        PingMode::RealDelay => PingMode::Tcp,
                        PingMode::Tcp => PingMode::RealDelay,
                    };
                    self.update_settings(|cfg| cfg.ping_mode = next);
                }
                CmdAction::ToggleRouting => {
                    if !running {
                        let next = if s.routing_mode == RoutingMode::Smart {
                            RoutingMode::Global
                        } else {
                            RoutingMode::Smart
                        };
                        self.update_settings(|cfg| cfg.routing_mode = next);
                    }
                }
                CmdAction::ToggleKillSwitch => {
                    if snap.can_kill_switch {
                        let next = !s.kill_switch;
                        self.update_settings(|cfg| cfg.kill_switch = next);
                    }
                }
                CmdAction::ToggleTheme => self.request_toggle_dark_mode(),
                CmdAction::ToggleLang => self.request_toggle_language(),
                CmdAction::GoPage(Page::Add) => self.open_add_page(self.page),
                CmdAction::GoPage(p) => self.page = p,
                CmdAction::GoTool(t) => {
                    self.open_tool = t;
                    self.page = Page::Tools;
                }
                CmdAction::SwitchServer(id) => self.trigger_switch_server(id),
            }
        }
    }

    fn render_active_page(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        ui.column().fill().children(|ui| match self.page {
            Page::Home => dashboard::render_home(ui, self, snap),
            Page::Servers => servers::render_servers(ui, self, snap),
            Page::Add => servers::render_add_connection(ui, self, snap),
            Page::Rules => rules::render_rules(ui, self, snap),
            Page::Tools => self.render_tools_hub(ui, snap),
            Page::Settings => settings::render_settings(ui, self, snap),
        });
    }
}

fn any_blocking_modal_open(ui: &Ui<'_>) -> bool {
    ui.is_dialog_open("quit-confirm")
        || ui.is_dialog_open("edit-server")
        || ui.is_dialog_open("delete-server")
        || ui.is_dialog_open("delete-dead-servers")
        || ui.is_dialog_open("remove-sub")
        || ui.is_dialog_open("share-server")
        || ui.is_dialog_open("add-game")
        || ui.is_dialog_open("split-tunnel")
        || ui.is_dialog_open("import-rules")
        || ui.is_dialog_open("backup-export-pw")
        || ui.is_dialog_open("backup-restore-pw")
}

impl App for LoneShieldApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_results();
        for msg in self.pending_toasts.drain(..) {
            ui.toast(msg);
        }

        let snap = self.ctrl.snapshot();

        // Sync Fluent language, RTL flag & toast alignment BEFORE rendering frame
        let desired_lang = snap.persisted.settings.language;
        if self.language_synced != Some(desired_lang) {
            self.apply_language_now(ui, desired_lang);
        }

        // Sync Dark/Light theme dynamically BEFORE rendering frame
        let desired_dark = snap.persisted.settings.dark_mode;
        if self.theme_synced != Some(desired_dark) {
            self.apply_theme_now(ui, desired_dark);
        }

        // Splash screen
        if self.splash.is_visible() {
            match render_splash(ui, &mut self.splash, self.brand_mark.as_ref()) {
                SplashAction::None => return,
                SplashAction::Skip => {
                    if let SplashState::Installing { progress, .. } = &self.splash {
                        progress.cancel();
                    }
                    self.splash = SplashState::Hidden;
                    self.ctrl.wake_ui();
                    // Fall straight through to render main UI on this same frame (no blank frame!).
                }
                SplashAction::Install(info) => {
                    self.trigger_install_update(info);
                    return;
                }
            }
        }

        self.window_open = true;
        self.ctrl
            .supervisor
            .set_ui_visibility(true, matches!(self.page, Page::Home | Page::Tools));

        self.maybe_refresh_ip(snap.tunnel.state, snap.tunnel.connected_at_ms);
        self.record_speed_sample(&snap);

        // Event-driven software rendering: only animate continuously during brief Starting/Reconnecting
        // transitions! While Connected, ClashMonitor wakes the UI once per second on Home/Tools
        // (0 FPS on Servers/Rules/Settings & 0 FPS in System Tray) for minimal CPU usage.
        if self.page == Page::Home
            && ui.window_focused()
            && matches!(
                snap.tunnel.state,
                ConnectionState::Starting | ConnectionState::Reconnecting
            )
        {
            ui.request_repaint_after(Duration::from_millis(66));
        }

        // Global Ctrl+K Command Palette toggle shortcut (suppressed while another modal dialog is open)
        if let Some(sc) = Shortcut::parse("ctrl-k") {
            if ui.shortcut_pressed(sc) && !any_blocking_modal_open(ui) {
                self.cmd_query.clear();
                self.cmd_last_query.clear();
                self.cmd_selected = 0;
                if ui.is_dialog_open("command-palette") {
                    ui.close_dialog("command-palette");
                } else {
                    ui.open_dialog("command-palette");
                }
            }
        }

        let pal = theme::palette();
        let rtl = locale::is_rtl();
        ui.column().fill().items_stretch().children(|ui| {
            self.render_titlebar(ui, &snap);
            ui.row().fill().items_stretch().children(|ui| {
                if rtl {
                    self.render_active_page(ui, &snap);
                    ui.column().w(1).h_fill().bg(pal.border).children(|_| {});
                    self.render_sidebar(ui, &snap);
                } else {
                    self.render_sidebar(ui, &snap);
                    ui.column().w(1).h_fill().bg(pal.border).children(|_| {});
                    self.render_active_page(ui, &snap);
                }
            });
        });

        self.render_command_palette(ui, &snap);

        // 1-click Ctrl+V direct clipboard import on Home & Servers (automatically suppressed when
        // any text input has focus via CPUI's shortcut_claimed() or when a modal dialog is open).
        if matches!(self.page, Page::Home | Page::Servers)
            && !ui.is_dialog_open("command-palette")
            && !any_blocking_modal_open(ui)
        {
            if let Some(sc) = Shortcut::parse("ctrl-v") {
                if ui.shortcut_pressed(sc) {
                    self.trigger_paste_import(ui);
                }
            }
        }

        // Apply deferred theme/language toggles at end of frame so the entire next frame renders consistently!
        if let Some(dark) = self.deferred_dark_mode.take() {
            self.apply_theme_now(ui, dark);
        }
        if let Some(lang) = self.deferred_language.take() {
            self.apply_language_now(ui, lang);
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window != Window::MAIN {
            return true;
        }
        let keep_in_tray = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .minimize_to_tray;
        if !keep_in_tray {
            if self.ctrl.supervisor.snapshot().state.is_active() {
                self.pending_quit_confirm = true;
                self.ctrl.wake_ui();
            } else {
                self.request_quit();
            }
            return false;
        }
        self.window_open = false;
        self.ctrl.supervisor.set_ui_visibility(false, false);
        crate::platform::trim_working_set();
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.drain_results();

        let initial_dark = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .dark_mode;

        if !self.started {
            self.started = true;
            let waker = app.waker();
            self.ctrl.set_waker(waker.clone());

            if let Ok(notif) = Notifications::new("LoneShield", waker.clone()) {
                self.notifications = Some(notif);
            }
            if let Some(icons) = TrayIconSet::build() {
                if let Ok(tray) = Tray::new(APP_INSTANCE_ID, &icons.idle) {
                    tray.wake_with(waker.clone());
                    self.tray = Some(tray);
                    self.tray_icons = Some(icons);
                    self.tray_icon_kind = Some(TrayIconKind::Idle);
                }
            }
            if let Ok(sc) = GlobalShortcuts::new(APP_INSTANCE_ID) {
                sc.wake_with(waker);
                self.shortcuts = Some(sc);
            }

            if !self.start_hidden {
                self.window_open = true;
                self.ctrl
                    .supervisor
                    .set_ui_visibility(true, matches!(self.page, Page::Home | Page::Tools));
                app.open_window(Window::MAIN, main_window_options(initial_dark));
                if self.splash.is_visible() {
                    self.trigger_check_update(true);
                }
            } else {
                self.window_open = false;
                self.ctrl.supervisor.set_ui_visibility(false, false);
                crate::platform::trim_working_set();
            }
        }

        let mut focus_main = false;
        if let Some(inst) = &self.instance {
            if inst.take_activation_request() {
                focus_main = true;
            }
        }
        if let Some(notif) = &self.notifications {
            for _clicked in notif.clicked() {
                focus_main = true;
            }
        }

        let snap_pre = self.ctrl.snapshot();

        // Global shortcut (Ctrl+Alt+L toggles connect/disconnect safely)
        let hotkey_pressed = self
            .shortcuts
            .iter()
            .flat_map(GlobalShortcuts::events)
            .any(|ev| matches!(ev, HotkeyEvent::Pressed(_)));
        if hotkey_pressed {
            match snap_pre.tunnel.state {
                ConnectionState::Connected
                | ConnectionState::Starting
                | ConnectionState::Reconnecting => self.trigger_disconnect(),
                ConnectionState::Disconnected | ConnectionState::Error => {
                    if snap_pre.singbox_found && !snap_pre.persisted.servers.is_empty() {
                        self.trigger_connect();
                    }
                }
                ConnectionState::Stopping => {}
            }
        }

        let tray_events: Vec<TrayEvent> = self
            .tray
            .iter()
            .flat_map(Tray::events)
            .collect();
        for ev in tray_events {
            match ev {
                TrayEvent::Clicked => focus_main = true,
                TrayEvent::Menu(id) if id == "open" => focus_main = true,
                TrayEvent::Menu(id) if id == "open-servers" => {
                    self.page = Page::Servers;
                    focus_main = true;
                }
                TrayEvent::Menu(id) if id == "connect" => self.trigger_connect(),
                TrayEvent::Menu(id) if id == "disconnect" => self.trigger_disconnect(),
                TrayEvent::Menu(id) if id == "mode:vpn" => {
                    self.update_settings(|s| s.tunnel_mode = TunnelMode::Vpn);
                }
                TrayEvent::Menu(id) if id == "mode:gaming" => {
                    self.update_settings(|s| s.tunnel_mode = TunnelMode::Gaming);
                }
                TrayEvent::Menu(id) if id == "mode:proxy" => {
                    self.update_settings(|s| s.tunnel_mode = TunnelMode::Proxy);
                }
                TrayEvent::Menu(id) if id == "srv:auto" => self.trigger_set_auto_select(true),
                TrayEvent::Menu(id) if id.starts_with("srv:") => {
                    let srv_id = id["srv:".len()..].to_string();
                    self.trigger_switch_server(srv_id);
                }
                TrayEvent::Menu(id) if id == "quit" => self.request_quit(),
                _ => {}
            }
        }

        if focus_main {
            // Re-sync language/toast position and theme on the newly opened main window.
            self.window_open = true;
            self.ctrl
                .supervisor
                .set_ui_visibility(true, matches!(self.page, Page::Home | Page::Tools));
            self.language_synced = None;
            self.theme_synced = None;
            app.open_window(Window::MAIN, main_window_options(initial_dark));
            app.focus_window(Window::MAIN);
        }

        let snap = self.ctrl.snapshot();
        // Run startup subscription sync & auto-connect even when launched with `--minimized` in tray!
        if !self.splash.is_visible() && !self.startup_sync_done {
            self.startup_sync_done = true;
            self.trigger_startup_sync(&snap);
        }
        self.sync_hotkey(snap.persisted.settings.global_hotkey_enabled);
        self.sync_tray(&snap);

        if self.pending_quit {
            self.pending_quit = false;
            self.ctrl.flush_traffic();
            let has_stale_markers = snap.kill_switch_file_present
                || snap.tunnel.kill_switch_engaged
                || self.ctrl.paths.sysproxy_file().exists()
                || self.ctrl.paths.lan_firewall_file().exists();
            if snap.tunnel.state.is_active() {
                let ctrl = Arc::clone(&self.ctrl);
                let _ = self.rt.block_on(ctrl.disconnect());
            } else if has_stale_markers {
                // Ensure a crashed session's firewall or proxy markers are never left behind on quit!
                let ctrl = Arc::clone(&self.ctrl);
                let _ = self.rt.block_on(ctrl.unlock_network());
            }
            if let Some(n) = &self.notifications {
                n.clear();
            }
            self.shortcuts = None;
            self.tray = None;
            self.instance = None;
            app.quit();
        }
    }
}

/// Renders offscreen PNG screenshots of LoneShield (Dark + Light, EN + FA) for docs & visual QA.
#[cfg(debug_assertions)]
pub fn render_screenshots(
    mut app: LoneShieldApp,
    out_dir: &std::path::Path,
    demo: bool,
    narrow: bool,
    wide: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    app.splash = SplashState::Hidden;

    if demo {
        let _ = app.ctrl.import_links(
            "vless://11111111-2222-3333-4444-555555555555@de1.loneshield.example:443?security=reality&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sni=www.cloudflare.com#%F0%9F%87%A9%F0%9F%87%AADE%C2%B9%20REALITY\n\
             hy2://demopass@nl1.loneshield.example:8443?sni=nl1.loneshield.example#%F0%9F%87%B3%F0%9F%87%B1NL%20Hysteria2\n\
             tuic://22222222-3333-4444-5555-666666666666:demopw@se1.loneshield.example:443?sni=se1.loneshield.example#%F0%9F%87%B8%F0%9F%87%AASE%20TUIC\n\
             vless://33333333-4444-5555-6666-777777777777@uk1.loneshield.example:443?security=reality&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sni=www.cloudflare.com#%F0%9F%87%AC%F0%9F%87%A7UK%20Edge\n\
             vless://44444444-5555-6666-7777-888888888888@us1.loneshield.example:443?security=reality&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sni=www.cloudflare.com#%F0%9F%87%BA%F0%9F%87%B8USA%20West\n\
             trojan://demosecret@tr1.loneshield.example:443?sni=tr1.loneshield.example#%F0%9F%87%B9%F0%9F%87%B7TR%20Trojan\n\
             vless://55555555-6666-7777-8888-999999999999@at1.loneshield.example:443?security=reality&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sni=www.cloudflare.com#%F0%9F%87%A6%F0%9F%87%B9AT%20Vienna\n\
             hy2://demopass2@fi1.loneshield.example:8443?sni=fi1.loneshield.example#%F0%9F%87%AB%F0%9F%87%AEFI%20Helsinki",
        );
        {
            let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.enabled_packs = vec![
                "iran_apps".into(),
                "adblock".into(),
                "ai".into(),
                "dev".into(),
            ];
            g.settings.lan_share = true;
            g.settings.lan_port = 10809;
            g.settings.lan_auth = true;
            g.settings.lan_user = "loneshield".into();
            g.settings.lan_password = "LS92kX7mPq".into();
            g.subscriptions.push(crate::state::Subscription {
                id: "demo-sub".into(),
                name: "LoneShield Global".into(),
                url: "https://sub.loneshield.example/feed".into(),
                profile_count: 6,
                upload: Some(4 * 1024 * 1024 * 1024),
                download: Some(28 * 1024 * 1024 * 1024),
                total: Some(100 * 1024 * 1024 * 1024),
                info_notices: vec![
                    "v1.0.0 | نسخه اشتراک".into(),
                    "68.0 GB / 100.0 GB - 25d".into(),
                    "نام سرویس: LoneShield_Global".into(),
                ],
                ..Default::default()
            });
            for (idx, srv) in g.servers.iter_mut().enumerate() {
                if idx < 6 {
                    srv.subscription_id = Some("demo-sub".into());
                }
                if idx < 2 {
                    srv.favorite = true;
                }
            }
            g.traffic_history = vec![
                crate::state::DayTraffic { day: "2026-12-10".into(), direct_up: 90_000_000, direct_down: 410_000_000, proxy_up: 140_000_000, proxy_down: 980_000_000 },
                crate::state::DayTraffic { day: "2026-12-11".into(), direct_up: 70_000_000, direct_down: 350_000_000, proxy_up: 120_000_000, proxy_down: 820_000_000 },
                crate::state::DayTraffic { day: "2026-12-12".into(), direct_up: 110_000_000, direct_down: 620_000_000, proxy_up: 210_000_000, proxy_down: 1_400_000_000 },
                crate::state::DayTraffic { day: "2026-12-13".into(), direct_up: 65_000_000, direct_down: 290_000_000, proxy_up: 95_000_000, proxy_down: 640_000_000 },
                crate::state::DayTraffic { day: "2026-12-14".into(), direct_up: 130_000_000, direct_down: 710_000_000, proxy_up: 250_000_000, proxy_down: 1_750_000_000 },
                crate::state::DayTraffic { day: "2026-12-15".into(), direct_up: 85_000_000, direct_down: 480_000_000, proxy_up: 180_000_000, proxy_down: 1_180_000_000 },
                crate::state::DayTraffic { day: "2026-12-16".into(), direct_up: 95_000_000, direct_down: 520_000_000, proxy_up: 195_000_000, proxy_down: 1_310_000_000 },
            ];
        }
        app.ctrl.refresh_state_cache();
        let down_wave: Vec<u64> = [
            1800, 2400, 3100, 2900, 4200, 5600, 4900, 6200, 7400, 6800, 8100, 7600, 5900, 6400,
            7900, 9200, 8600, 7100, 6800, 8400, 9600, 10200, 8900, 7800, 8200, 9100, 8700, 9400,
            8800, 8300, 8900, 8600,
        ]
        .into_iter()
        .map(|k| k * 1024)
        .collect();
        let up_wave: Vec<u64> = [
            420, 510, 480, 690, 820, 760, 940, 1120, 980, 860, 1240, 1380, 1100, 950, 1050, 1420,
            1280, 1160, 980, 1320, 1480, 1620, 1340, 1180, 1240, 1390, 1260, 1440, 1320, 1210,
            1350, 1280,
        ]
        .into_iter()
        .map(|k| k * 1024)
        .collect();
        app.speed_down_history = VecDeque::from(down_wave);
        app.speed_up_history = VecDeque::from(up_wave);
        app.last_speed_sample = Some(Instant::now());
        app.was_connected_for_sparkline = true;

        let connected_ts = crate::state::now_ms().saturating_sub(5_055_000);
        app.last_sparkline_conn_at = Some(connected_ts);
        app.public_ip = Some("185.199.110.153".into());
        app.public_ip_country = Some("DE".into());
        app.last_ip_fetch_key = Some((ConnectionState::Connected, Some(connected_ts)));
        app.lan_ip = Some("192.168.1.42".into());
        app.lan_ip_fetched = true;
        app.route_test_host = "api.openai.com".into();

        let server_ids: Vec<String> = app
            .ctrl
            .snapshot()
            .persisted
            .servers
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let demo_metrics = [
            (
                Some(118u64),
                Some(crate::core::probe::SpeedResult {
                    latency_ms: 118,
                    download_mbps: 94.6,
                    upload_mbps: 31.2,
                }),
            ),
            (
                Some(132u64),
                Some(crate::core::probe::SpeedResult {
                    latency_ms: 132,
                    download_mbps: 76.4,
                    upload_mbps: 24.8,
                }),
            ),
            (Some(130u64), None),
            (Some(211u64), None),
            (Some(190u64), None),
            (Some(490u64), None),
            (Some(248u64), None),
            (Some(142u64), None),
        ];
        for (id, (lat, spd)) in server_ids.iter().zip(demo_metrics) {
            app.ctrl.set_demo_metrics(id, lat, spd);
        }
        app.diag_report = Some(DiagnosticsReport {
            ran_at_ms: crate::state::now_ms(),
            public_ip: Some("185.199.110.153".into()),
            public_ip_country: Some("DE".into()),
            checks: vec![
                DiagnosticCheck {
                    id: "domestic",
                    status: CheckStatus::Pass,
                    latency_ms: Some(34),
                    detail: DiagnosticDetail::Http { code: 200, ms: 34 },
                },
                DiagnosticCheck {
                    id: "international",
                    status: CheckStatus::Pass,
                    latency_ms: Some(118),
                    detail: DiagnosticDetail::Http { code: 204, ms: 118 },
                },
                DiagnosticCheck {
                    id: "dns_integrity",
                    status: CheckStatus::Pass,
                    latency_ms: Some(42),
                    detail: DiagnosticDetail::DnsClean {
                        ip: "142.250.185.46".into(),
                        exit_ip: Some("185.199.110.153".into()),
                    },
                },
                DiagnosticCheck {
                    id: "active_server",
                    status: CheckStatus::Pass,
                    latency_ms: Some(112),
                    detail: DiagnosticDetail::ActiveTunnel {
                        server_name: "DE¹ REALITY".into(),
                        auto_select: false,
                        urltest_count: 0,
                        ms: 112,
                    },
                },
                DiagnosticCheck {
                    id: "system_core",
                    status: CheckStatus::Pass,
                    latency_ms: None,
                    detail: DiagnosticDetail::SystemSummary {
                        has_core: true,
                        datasets_ready: true,
                        admin: true,
                        kill_switch: false,
                    },
                },
            ],
        });
        let snap_now = app.ctrl.snapshot();
        let lan_sig = snap_now.persisted.settings.lan_config_signature();
        let active_srv = snap_now
            .persisted
            .active_server_id
            .as_ref()
            .and_then(|id| snap_now.persisted.servers.iter().find(|s| &s.id == id));
        let ds_sig = snap_now
            .datasets
            .active_meta
            .as_ref()
            .map(|m| format!("{}:{}", m.sha256_geoip, m.sha256_geosite));
        let cfg_fp = crate::core::compute_config_fingerprint(
            &snap_now.persisted.settings,
            &snap_now.persisted.rules,
            active_srv,
            &snap_now.persisted.servers,
            ds_sig.as_deref(),
        );
        app.ctrl.supervisor.update_snapshot(|s| {
            s.state = ConnectionState::Connected;
            s.server_name = "🇩🇪DE¹ REALITY".into();
            s.server_address = "de1.loneshield.example:443".into();
            s.connected_at_ms = Some(connected_ts);
            s.latency_ms = Some(118);
            s.up_speed_bps = 1280 * 1024;
            s.down_speed_bps = 8_600 * 1024;
            s.direct_up_total = 48 * 1024 * 1024;
            s.direct_down_total = 312 * 1024 * 1024;
            s.proxy_up_total = 86 * 1024 * 1024;
            s.proxy_down_total = 790 * 1024 * 1024;
            s.open_connections = 24;
            s.apps = Arc::new(vec![
                crate::core::clash_api::AppStats {
                    process: "chrome.exe".into(),
                    direct_bytes: 215 * 1024 * 1024,
                    proxy_bytes: 612 * 1024 * 1024,
                    open_conns: 8,
                    hosts: vec![
                        crate::core::clash_api::HostStats {
                            host: "youtube.com".into(),
                            direct_bytes: 0,
                            proxy_bytes: 420 * 1024 * 1024,
                            open_conns: 5,
                        },
                        crate::core::clash_api::HostStats {
                            host: "digikala.com".into(),
                            direct_bytes: 148 * 1024 * 1024,
                            proxy_bytes: 0,
                            open_conns: 3,
                        },
                    ],
                },
                crate::core::clash_api::AppStats {
                    process: "spotify.exe".into(),
                    direct_bytes: 0,
                    proxy_bytes: 142 * 1024 * 1024,
                    open_conns: 6,
                    hosts: vec![],
                },
                crate::core::clash_api::AppStats {
                    process: "code.exe".into(),
                    direct_bytes: 12 * 1024 * 1024,
                    proxy_bytes: 168 * 1024 * 1024,
                    open_conns: 4,
                    hosts: vec![crate::core::clash_api::HostStats {
                        host: "api.github.com".into(),
                        direct_bytes: 0,
                        proxy_bytes: 168 * 1024 * 1024,
                        open_conns: 4,
                    }],
                },
                crate::core::clash_api::AppStats {
                    process: "telegram.exe".into(),
                    direct_bytes: 0,
                    proxy_bytes: 96 * 1024 * 1024,
                    open_conns: 2,
                    hosts: vec![],
                },
                crate::core::clash_api::AppStats {
                    process: "discord.exe".into(),
                    direct_bytes: 0,
                    proxy_bytes: 64 * 1024 * 1024,
                    open_conns: 4,
                    hosts: vec![],
                },
            ]);
            s.lan_config_signature = lan_sig;
            s.lan_firewall_open = true;
            s.config_fingerprint = Some(cfg_fp);
        });
    }

    let (w, h) = if wide {
        (1920.0, 1080.0)
    } else if narrow {
        (1040.0, 680.0)
    } else {
        (1160.0, 760.0)
    };

    let shots: &[(&str, Page, ToolTab, ServerViewMode, SettingsTab, Language, bool)] = &[
        ("dashboard-en.png", Page::Home, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::En, true),
        ("dashboard-fa.png", Page::Home, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::Fa, true),
        ("dashboard-light-en.png", Page::Home, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::En, false),
        ("servers-en.png", Page::Servers, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::En, true),
        ("servers-fa.png", Page::Servers, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::Fa, true),
        ("servers-list-fa.png", Page::Servers, ToolTab::Sharing, ServerViewMode::List, SettingsTab::General, Language::Fa, true),
        ("rules-en.png", Page::Rules, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::En, true),
        ("rules-fa.png", Page::Rules, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::Fa, true),
        ("sharing-en.png", Page::Tools, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::General, Language::En, true),
        ("diagnostics-fa.png", Page::Tools, ToolTab::Diagnostics, ServerViewMode::Cards, SettingsTab::General, Language::Fa, true),
        ("settings-fa.png", Page::Settings, ToolTab::Sharing, ServerViewMode::Cards, SettingsTab::Network, Language::Fa, true),
    ];

    for &(filename, page, tool_tab, srv_view, set_tab, lang, dark) in shots {
        if demo {
            {
                let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(sub) = g.subscriptions.iter_mut().find(|s| s.id == "demo-sub") {
                    sub.info_notices = if lang == Language::Fa {
                        vec![
                            "v1.0.0 | نسخه اشتراک".into(),
                            "68.0 GB / 100.0 GB - 25d".into(),
                            "نام سرویس: LoneShield_Global".into(),
                        ]
                    } else {
                        vec![
                            "v1.0.0 | Active Subscription".into(),
                            "68.0 GB / 100.0 GB - 25d".into(),
                            "Plan: LoneShield_Global".into(),
                        ]
                    };
                }
            }
            app.ctrl.refresh_state_cache();
        }
        app.page = page;
        app.open_tool = tool_tab;
        app.server_view = srv_view;
        app.settings_tab = set_tab;
        app.language_synced = None;
        app.theme_synced = None;
        {
            let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.language = lang;
            g.settings.dark_mode = dark;
        }
        app.ctrl.refresh_state_cache();
        locale::set_rtl_flag(lang.is_rtl());
        theme::set_dark_flag(dark);

        let mut target = Offscreen::with_fonts(w, h, 1.0, &theme::font_set())
            .map_err(|e| format!("Offscreen init error: {e:?}"))?;
        let mut ctx = Context::new(theme::build_theme(dark));
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        let snap = target.snapshot();
        let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
        for &px in &snap.pixels {
            rgba.push(((px >> 16) & 0xff) as u8);
            rgba.push(((px >> 8) & 0xff) as u8);
            rgba.push((px & 0xff) as u8);
            rgba.push(((px >> 24) & 0xff) as u8);
        }
        let bmp = Bitmap::from_rgba(snap.width, snap.height, rgba)
            .ok_or_else(|| "Failed to build screenshot bitmap".to_string())?;
        let png = ClipboardImage::from_bitmap(&bmp)
            .ok_or_else(|| "Failed to encode screenshot PNG".to_string())?
            .into_png();
        std::fs::write(out_dir.join(filename), png).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) static UI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role, Setup};

    fn make_test_app(dir: &std::path::Path) -> LoneShieldApp {
        locale::install_translations(Language::En);
        theme::set_dark_flag(true);
        let ctrl = AppController::for_test(dir);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut app = LoneShieldApp::new(ctrl, rt, None, true, None);
        app.splash = SplashState::Hidden;
        app.language_synced = None;
        app.theme_synced = None;
        app
    }

    #[test]
    fn home_can_reach_add_connection_page_and_return_home() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        let mut harness = Harness::with(
            Setup::new().size(1160, 760).theme(theme::build_theme(true)),
            app,
        );
        harness.click(Role::Button, "Add connection");
        assert_eq!(harness.app.page, Page::Add);
        assert_eq!(harness.app.add_return_page, Page::Home);
        harness.frame();
        harness.click(Role::Button, "Back");
        assert_eq!(harness.app.page, Page::Home);
    }

    #[test]
    fn language_toggle_switches_to_persian_and_rtl() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        let mut harness = Harness::with(
            Setup::new()
                .size(1160, 760)
                .theme(theme::build_theme(true))
                .fonts(theme::font_set()),
            app,
        );
        harness.click(Role::Button, "فارسی");
        harness.frame();
        assert_eq!(
            harness.app.ctrl.snapshot().persisted.settings.language,
            Language::Fa
        );
        assert!(locale::is_rtl());
    }

    #[test]
    fn unified_navigation_dark_light_and_min_size_render_cleanly() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        app.ctrl
            .import_links(
                "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?security=reality&pbk=PubKey123&sni=www.cloudflare.com#Germany%20Edge\n\
                 hy2://pw123@nl.example.com:8443?sni=nl.example.com#Netherlands%20HY2",
            )
            .unwrap();

        // Render every page at min_size 1040x680 (both Dark and Light) without any panic or missing tooltip!
        let mut harness = Harness::with(
            Setup::new()
                .size(1040, 680)
                .theme(theme::build_theme(true))
                .fonts(theme::font_set()),
            app,
        );
        assert_eq!(harness.app.ctrl.snapshot().persisted.servers.len(), 2);

        for (p, tab, srv_view, home_tab, set_tab) in [
            (Page::Home, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Home, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Stats, SettingsTab::General),
            (Page::Servers, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Servers, ToolTab::Sharing, ServerViewMode::List, HomeTab::Apps, SettingsTab::General),
            (Page::Add, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Rules, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Tools, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Tools, ToolTab::Diagnostics, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Tools, ToolTab::Logs, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Settings, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::General),
            (Page::Settings, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::Protection),
            (Page::Settings, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::Network),
            (Page::Settings, ToolTab::Sharing, ServerViewMode::Cards, HomeTab::Apps, SettingsTab::Backup),
        ] {
            harness.app.page = p;
            harness.app.open_tool = tab;
            harness.app.server_view = srv_view;
            harness.app.home_tab = home_tab;
            harness.app.settings_tab = set_tab;
            harness.frame();
        }

        harness.app.ctrl.update_settings(|s| s.dark_mode = false).unwrap();
        harness.app.page = Page::Home;
        harness.frame();
        assert!(!theme::is_dark());
    }

    #[test]
    fn command_palette_up_down_arrows_navigate_while_search_input_focused() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        let mut harness = Harness::with(
            Setup::new()
                .size(1160, 760)
                .theme(theme::build_theme(true))
                .fonts(theme::font_set()),
            app,
        );
        // Open Command Palette via Ctrl+K and advance fade-in so search text_input takes autofocus.
        harness.shortcut(Shortcut::parse("ctrl-k").unwrap());
        harness.advance(Duration::from_millis(250));
        assert!(harness.app.cmd_was_open);
        assert_eq!(harness.app.cmd_selected, 0);
        // Even with the autofocused text_input active, Down/Up must move cmd_selected!
        harness.key(Key::Down);
        assert_eq!(harness.app.cmd_selected, 1);
        harness.key(Key::Down);
        assert_eq!(harness.app.cmd_selected, 2);
        harness.key(Key::Up);
        assert_eq!(harness.app.cmd_selected, 1);
    }
}
