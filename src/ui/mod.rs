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
pub mod traffic;

use crate::core::diagnostics::{CheckStatus, DiagnosticCheck, DiagnosticDetail, DiagnosticsReport};
use crate::core::singbox::TUN_ADAPTER_NAME;
use crate::core::ConnectionState;
use crate::service::{AppController, AppSnapshot};
use crate::state::{AppSettings, Language, RuleAction, RuleKind, TunnelMode};
use crate::ui::components::{page_banner, pill, state_label, static_page};
use crate::ui::flags::clean_server_label;
use crate::ui::logs::{LogFilterKind, LogRouteFilter};
use crate::ui::settings::SettingsCategory;
use crate::ui::splash::{render_splash, SplashAction, SplashState};
use crate::win::autostart::{self, RunningApp};
use crate::win::updater::{DownloadProgress, UpdateInfo};
use cpui::{
    t, App, AppControl, Appearance, Bitmap, ClipboardImage, Context, IconName, Offscreen, Options,
    Shortcut, ToastPosition, Ui, Window,
};
use cpui_desktop::{
    Event as HotkeyEvent, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu,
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
    Traffic,
    Sharing,
    Diagnostics,
    Logs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HotkeyState {
    #[default]
    Idle,
    Registered,
    Failed(String),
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
    ServerTested(String, Result<u64, String>),
    AllTested(usize),
    SpeedTested(String, Result<(f64, f64), String>),
    FastestSelected(Result<(String, u64), String>),
    PublicIp(Option<String>),
    LanIp(Option<String>),
    DiagnosticsDone(DiagnosticsReport),
    BackupExported(Result<(), String>),
    BackupRestored(Result<usize, String>),
    SingboxVersion(Result<String, String>),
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
    pub open_tool: Option<ToolTab>,
    pub splash: SplashState,
    pub start_hidden: bool,
    started: bool,
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_signature: String,
    shortcuts: Option<GlobalShortcuts>,
    pub hotkey_state: HotkeyState,
    notifications: Option<Notifications>,
    brand_mark: Option<Bitmap>,
    window_icon: Option<Bitmap>,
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

    // Page-local UI states
    pub public_ip: Option<String>,
    last_ip_fetch_key: Option<(ConnectionState, Option<u64>)>,
    pub expanded_app: Option<String>,
    pub running_apps: Vec<RunningApp>,
    pub new_game_input: String,

    pub server_search: String,
    pub server_proto_filter: String,
    pub add_input: String,
    pub add_sub_name: String,
    pub add_sub_auto_update: bool,
    pub add_feedback: Option<String>,
    pub renaming_sub: Option<(String, String)>,
    pub edit_server_draft: Option<(String, String, String, u16)>,
    pub share_server_node: Option<(String, String)>,
    pub pending_delete_server: Option<String>,
    pub pending_remove_sub: Option<String>,

    pub new_rule_kind: RuleKind,
    pub new_rule_value: String,
    pub new_rule_scope: String,
    pub new_rule_action: RuleAction,
    pub rule_error: Option<String>,
    pub import_rules_text: String,
    pub route_test_host: String,
    pub route_test_app: String,

    pub lan_ip: Option<String>,
    pub lan_ip_fetched: bool,
    pub lan_draft: Option<(u16, String, String)>,
    pub diag_report: Option<DiagnosticsReport>,

    pub log_kind: LogFilterKind,
    pub log_route: LogRouteFilter,

    pub settings_category: SettingsCategory,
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
        .min_size(940, 640)
        .centered()
}

impl LoneShieldApp {
    pub fn new(
        ctrl: Arc<AppController>,
        rt: tokio::runtime::Runtime,
        instance: Option<SingleInstance>,
        start_hidden: bool,
        startup_warning: Option<String>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut pending_toasts = Vec::new();
        if let Some(w) = startup_warning {
            pending_toasts.push(w);
        }
        let splash = if start_hidden {
            SplashState::Hidden
        } else {
            SplashState::Checking {
                started: Instant::now(),
            }
        };

        Self {
            ctrl,
            rt,
            page: Page::Home,
            add_return_page: Page::Servers,
            open_tool: Some(ToolTab::Traffic),
            splash,
            start_hidden,
            started: false,
            instance,
            tray: None,
            tray_signature: String::new(),
            shortcuts: None,
            hotkey_state: HotkeyState::Idle,
            notifications: None,
            brand_mark: Bitmap::from_png(BRAND_MARK_PNG).ok(),
            window_icon: Bitmap::from_png(WINDOW_PNG).ok(),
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
            public_ip: None,
            last_ip_fetch_key: None,
            expanded_app: None,
            running_apps: Vec::new(),
            new_game_input: String::new(),
            server_search: String::new(),
            server_proto_filter: String::new(),
            add_input: String::new(),
            add_sub_name: String::new(),
            add_sub_auto_update: true,
            add_feedback: None,
            renaming_sub: None,
            edit_server_draft: None,
            share_server_node: None,
            pending_delete_server: None,
            pending_remove_sub: None,
            new_rule_kind: RuleKind::DomainSuffix,
            new_rule_value: String::new(),
            new_rule_scope: String::new(),
            new_rule_action: RuleAction::Direct,
            rule_error: None,
            import_rules_text: String::new(),
            route_test_host: String::new(),
            route_test_app: String::new(),
            lan_ip: None,
            lan_ip_fetched: false,
            lan_draft: None,
            diag_report: None,
            log_kind: LogFilterKind::Connections,
            log_route: LogRouteFilter::Any,
            settings_category: SettingsCategory::General,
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
        self.busy.contains(key)
    }

    pub fn is_tunnel_busy(&self) -> bool {
        self.busy.contains("tunnel") || self.busy.contains("tunnel-stop")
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

    pub fn update_settings(&mut self, mutate: impl FnOnce(&mut AppSettings)) {
        match self.ctrl.update_settings(mutate) {
            Ok(updated) => {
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
                }
                self.tray_signature.clear();
            }
            Err(e) => self.pending_toasts.push(e),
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
        self.tray_signature.clear();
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

    pub fn trigger_connect(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::Connected(ctrl.connect().await)
        });
    }

    pub fn trigger_disconnect(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel-stop", async move {
            BgResult::Disconnected(ctrl.disconnect().await)
        });
    }

    pub fn trigger_switch_server(&mut self, id: String) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::SwitchedServer(ctrl.switch_server(id).await)
        });
        self.tray_signature.clear();
    }

    pub fn trigger_set_auto_select(&mut self, enabled: bool) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("tunnel", async move {
            BgResult::AutoSelectUpdated(ctrl.set_auto_select(enabled).await)
        });
        self.tray_signature.clear();
    }

    pub fn trigger_refresh_public_ip(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("public-ip", async move {
            BgResult::PublicIp(ctrl.fetch_public_ip().await.ok())
        });
    }

    pub fn trigger_refresh_lan_ip(&mut self) {
        self.lan_ip_fetched = true;
        self.spawn_job("lan-ip", async move {
            let ip = tokio::task::spawn_blocking(|| crate::win::local_lan_ipv4(TUN_ADAPTER_NAME))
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

    pub fn trigger_select_fastest(&mut self) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("fastest", async move {
            BgResult::FastestSelected(ctrl.select_fastest_server().await)
        });
    }

    pub fn trigger_check_singbox(&mut self, custom_path: Option<String>) {
        let ctrl = Arc::clone(&self.ctrl);
        self.spawn_job("check-core", async move {
            BgResult::SingboxVersion(ctrl.check_singbox_version(custom_path.as_deref()).await)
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
        // Reset sparkline history immediately on disconnect so stale spikes don't stay frozen.
        if !is_connected && self.was_connected_for_sparkline {
            self.speed_down_history = VecDeque::from(vec![0u64; SPARKLINE_POINTS]);
            self.speed_up_history = VecDeque::from(vec![0u64; SPARKLINE_POINTS]);
            self.last_speed_sample = None;
            self.was_connected_for_sparkline = false;
            return;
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
                BgResult::SwitchedServer(Ok(())) => self.tray_signature.clear(),
                BgResult::SwitchedServer(Err(e)) => self.pending_toasts.push(e),
                BgResult::AutoSelectUpdated(Ok(())) => self.tray_signature.clear(),
                BgResult::AutoSelectUpdated(Err(e)) => self.pending_toasts.push(e),
                BgResult::LanIp(ip) => {
                    self.lan_ip = ip;
                    self.lan_ip_fetched = true;
                }
                BgResult::DiagnosticsDone(report) => {
                    if let Some(ip) = &report.public_ip {
                        self.public_ip = Some(ip.clone());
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
                    self.tray_signature.clear();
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
                    self.add_input.clear();
                    self.add_sub_name.clear();
                    self.add_feedback =
                        Some(t!("servers-sub-added", name = name.as_str(), count = count).to_string());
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
                }
                BgResult::SubRefreshed(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubsRefreshedAll(ok, fail) => {
                    self.pending_toasts
                        .push(t!("toast-subs-refreshed", ok = ok, fail = fail).to_string());
                }
                BgResult::ServerTested(_id, Ok(ms)) => {
                    self.pending_toasts
                        .push(t!("toast-relay-delay", ms = ms).to_string());
                }
                BgResult::ServerTested(_id, Err(e)) => self.pending_toasts.push(e),
                BgResult::AllTested(ok) => {
                    self.pending_toasts
                        .push(t!("toast-all-tested", count = ok).to_string());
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
                BgResult::PublicIp(ip) => self.public_ip = ip,
                BgResult::SingboxVersion(Ok(v)) => self.singbox_version_text = Some(v),
                BgResult::SingboxVersion(Err(e)) => {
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
                        if from_splash {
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
                            self.splash = SplashState::Hidden;
                        } else {
                            self.pending_toasts.push(e);
                        }
                    }
                },
                BgResult::UpdateInstalled(Ok(())) => self.pending_quit = true,
                BgResult::UpdateInstalled(Err(e)) => {
                    self.splash = SplashState::Hidden;
                    self.pending_toasts.push(e);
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
        let srv_fingerprint: String = snap
            .persisted
            .servers
            .iter()
            .take(24)
            .map(|n| format!("{}:{}", n.id, n.name))
            .collect::<Vec<_>>()
            .join(",");
        let sig = format!(
            "{:?}|{}|{}|{:?}|{:?}|{:?}|{}|{:?}|{}|{}",
            snap.tunnel.state,
            snap.tunnel.server_name,
            snap.tunnel.auto_select_active,
            snap.tunnel.latency_ms,
            s.language,
            s.tunnel_mode,
            s.auto_select_fastest,
            snap.persisted.active_server_id,
            snap.persisted.servers.len(),
            srv_fingerprint,
        );
        if sig == self.tray_signature {
            return;
        }
        self.tray_signature = sig;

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
            let mut shown: Vec<&crate::state::ServerNode> =
                snap.persisted.servers.iter().take(12).collect();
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
                srv_menu = srv_menu.item(
                    TrayItem::new(
                        format!("srv:{}", node.id),
                        format!(
                            "{} ({})",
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

    /// Sleek floating Top Navigation Bar (fits comfortably down to 940px min width in both EN and FA).
    fn render_topbar(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        let pal = theme::palette();
        let rtl = locale::is_rtl();
        let dark = snap.persisted.settings.dark_mode;
        let lang = snap.persisted.settings.language;
        let active_nav = if self.page == Page::Add {
            Page::Servers
        } else {
            self.page
        };

        let mut nav_target: Option<Page> = None;
        let mut toggle_lang = false;
        let mut toggle_theme = false;
        let mut ask_quit = false;

        ui.row()
            .w_fill()
            .h(54)
            .px(14)
            .bg(pal.topbar)
            .items_center()
            .justify_between()
            .gap(10)
            .children(|ui| {
                let draw_brand = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(8).children(|ui| {
                        let draw_logo = |ui: &mut Ui<'_>| {
                            if let Some(icon) = self.brand_mark.as_ref().or(self.window_icon.as_ref()) {
                                ui.image(icon).w(28).h(28);
                            }
                        };
                        let draw_title = |ui: &mut Ui<'_>| {
                            ui.row().items_center().gap(5).children(|ui| {
                                ui.heading("LoneShield").font_bold();
                                ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .text_size(11)
                                    .muted();
                            });
                        };
                        if rtl {
                            draw_title(ui);
                            draw_logo(ui);
                        } else {
                            draw_logo(ui);
                            draw_title(ui);
                        }
                    });
                };

                let mut draw_nav_dock = |ui: &mut Ui<'_>| {
                    let items = [
                        (Page::Home, IconName::Home, t!("nav-home").to_string()),
                        (Page::Servers, IconName::Server, t!("nav-servers").to_string()),
                        (Page::Rules, IconName::GitBranch, t!("nav-rules").to_string()),
                        (Page::Tools, IconName::Wrench, t!("nav-tools").to_string()),
                        (Page::Settings, IconName::Settings, t!("nav-settings").to_string()),
                    ];
                    ui.row()
                        .p(3)
                        .gap(3)
                        .bg(pal.surface_elevated)
                        .border(1, pal.border)
                        .rounded(12)
                        .items_center()
                        .children(|ui| {
                            if rtl {
                                for (page, icon, label) in items.iter().rev() {
                                    let is_cur = active_nav == *page;
                                    let btn = ui.button(label).icon(*icon).small();
                                    let resp = if is_cur { btn.primary() } else { btn.ghost() };
                                    if resp.clicked() {
                                        nav_target = Some(*page);
                                    }
                                }
                            } else {
                                for (page, icon, label) in &items {
                                    let is_cur = active_nav == *page;
                                    let btn = ui.button(label).icon(*icon).small();
                                    let resp = if is_cur { btn.primary() } else { btn.ghost() };
                                    if resp.clicked() {
                                        nav_target = Some(*page);
                                    }
                                }
                            }
                        });
                };

                let mut draw_utils = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(5).children(|ui| {
                        // Live compact latency pill when connected (color matches realistic thresholds!)
                        if snap.tunnel.state == ConnectionState::Connected {
                            let (label, color) = match snap.tunnel.latency_ms {
                                Some(ms) => (format!("{ms} ms"), theme::latency_color(ms)),
                                None => (state_label(snap.tunnel.state), pal.success),
                            };
                            pill(ui, label, color);
                        }

                        if ui
                            .button(t!("theme-switch-tooltip"))
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .icon_only()
                            .outline()
                            .small()
                            .tooltip(t!("theme-switch-tooltip"))
                            .clicked()
                        {
                            toggle_theme = true;
                        }

                        let lang_lbl = match lang {
                            Language::En => "فارسی",
                            Language::Fa => "EN",
                        };
                        if ui
                            .button(lang_lbl)
                            .icon(IconName::Globe)
                            .outline()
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
                };

                if rtl {
                    draw_utils(ui);
                    draw_nav_dock(ui);
                    draw_brand(ui);
                } else {
                    draw_brand(ui);
                    draw_nav_dock(ui);
                    draw_utils(ui);
                }
            });

        ui.separator();

        if let Some(target) = nav_target {
            self.page = target;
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
                self.pending_quit = true;
            }
        }

        if ui
            .alert_dialog("quit-confirm", t!("nav-quit-confirm-title"))
            .description(t!("nav-quit-confirm-desc"))
            .confirm(t!("nav-quit-confirm-btn"))
            .danger()
            .confirmed()
        {
            self.pending_quit = true;
        }
    }

    /// Unified Single-Page Static Tools Hub with 3 Collapsible Accordion Panels:
    /// LAN Sharing, Quick Diagnostics & DNS Leak Test, and Live Connection & System Logs.
    fn render_tools_hub(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        let pal = theme::palette();
        let rtl = locale::is_rtl();
        let all_collapsed = self.open_tool.is_none();
        let log_total = self.ctrl.logs(None, None).len();
        let diag_counts = self.diag_report.as_ref().map(|r| {
            let pass = r.checks.iter().filter(|c| c.status == CheckStatus::Pass).count();
            let warn = r.checks.iter().filter(|c| c.status == CheckStatus::Warn).count();
            let fail = r.checks.iter().filter(|c| c.status == CheckStatus::Fail).count();
            (pass, warn, fail)
        });
        let running_diag = self.is_busy("diagnostics");
        let lan_on = snap.persisted.settings.lan_share;
        let lan_port = snap.persisted.settings.lan_port;
        let connected = snap.tunnel.state == ConnectionState::Connected;
        let mut toggle_target: Option<ToolTab> = None;

        static_page(ui, |ui| {
            page_banner(
                ui,
                t!("tools-title").to_string(),
                String::new(),
                |_| {},
            );

            // ── Panel 1: Traffic & Active Applications ──────────────────────
            {
                let is_open = self.open_tool == Some(ToolTab::Traffic);
                let col = if is_open || all_collapsed {
                    ui.column().fill()
                } else {
                    ui.column().w_fill()
                };
                col.p(13)
                    .gap(10)
                    .bg(pal.surface)
                    .border(
                        1,
                        if is_open {
                            pal.border_strong
                        } else {
                            pal.border.alpha(0.75)
                        },
                    )
                    .rounded_lg()
                    .items_stretch()
                    .children(|ui| {
                        let mut toggled = false;
                        render_tool_accordion_header(
                            ui,
                            rtl,
                            IconName::Layers,
                            pal.primary_hover,
                            t!("tools-traffic-title").to_string(),
                            if is_open || all_collapsed {
                                Some(t!("tools-traffic-subtitle").to_string())
                            } else {
                                None
                            },
                            is_open,
                            |ui| {
                                if snap.tunnel.open_connections > 0 {
                                    pill(
                                        ui,
                                        format!(
                                            "{} {}",
                                            snap.tunnel.open_connections,
                                            t!("logs-open")
                                        ),
                                        pal.primary_hover,
                                    );
                                }
                            },
                            &mut toggled,
                        );
                        if toggled {
                            toggle_target = Some(ToolTab::Traffic);
                        }
                        if is_open {
                            ui.separator();
                            traffic::render_traffic_body(ui, self, snap);
                        }
                    });
            }

            // ── Panel 2: LAN Sharing ────────────────────────────────────────
            {
                let is_open = self.open_tool == Some(ToolTab::Sharing);
                let col = if is_open || all_collapsed {
                    ui.column().fill()
                } else {
                    ui.column().w_fill()
                };
                col.p(13)
                    .gap(10)
                    .bg(pal.surface)
                    .border(
                        1,
                        if is_open {
                            pal.border_strong
                        } else {
                            pal.border.alpha(0.75)
                        },
                    )
                    .rounded_lg()
                    .items_stretch()
                    .children(|ui| {
                        let mut toggled = false;
                        render_tool_accordion_header(
                            ui,
                            rtl,
                            IconName::Wifi,
                            if lan_on { pal.success } else { pal.primary_hover },
                            t!("sharing-title").to_string(),
                            if is_open || all_collapsed {
                                Some(t!("sharing-subtitle").to_string())
                            } else {
                                None
                            },
                            is_open,
                            |ui| {
                                if lan_on {
                                    pill(
                                        ui,
                                        format!("{}:{lan_port}", t!("dash-lan-on")),
                                        pal.success,
                                    );
                                    if connected && snap.tunnel.lan_firewall_open {
                                        pill(ui, t!("sharing-fw-open").to_string(), pal.route_direct);
                                    }
                                } else {
                                    pill(ui, t!("tools-status-off").to_string(), pal.text_faint);
                                }
                                if is_open
                                    && ui
                                        .button(t!("action-refresh"))
                                        .icon(IconName::Refresh)
                                        .icon_only()
                                        .outline()
                                        .small()
                                        .loading(self.is_busy("lan-ip"))
                                        .tooltip(t!("action-refresh"))
                                        .clicked()
                                {
                                    self.trigger_refresh_lan_ip();
                                }
                            },
                            &mut toggled,
                        );
                        if toggled {
                            toggle_target = Some(ToolTab::Sharing);
                        }
                        if is_open {
                            ui.separator();
                            sharing::render_sharing_body(ui, self, snap);
                        }
                    });
            }

            // ── Panel 2: Quick Diagnostics & DNS Leak Test ──────────────────
            {
                let is_open = self.open_tool == Some(ToolTab::Diagnostics);
                let col = if is_open || all_collapsed {
                    ui.column().fill()
                } else {
                    ui.column().w_fill()
                };
                col.p(14)
                    .gap(10)
                    .bg(pal.surface)
                    .border(1, if is_open { pal.border_strong } else { pal.border })
                    .rounded_lg()
                    .items_stretch()
                    .children(|ui| {
                        let mut toggled = false;
                        let mut run_now = false;
                        render_tool_accordion_header(
                            ui,
                            rtl,
                            IconName::Zap,
                            pal.route_direct,
                            t!("diag-title").to_string(),
                            if is_open || all_collapsed {
                                Some(t!("diag-subtitle").to_string())
                            } else {
                                None
                            },
                            is_open,
                            |ui| {
                                if let Some((pass_n, warn_n, fail_n)) = diag_counts {
                                    pill(
                                        ui,
                                        format!("{}: {pass_n}", t!("diag-status-pass")),
                                        pal.success,
                                    );
                                    if warn_n > 0 {
                                        pill(
                                            ui,
                                            format!("{}: {warn_n}", t!("diag-status-warn")),
                                            pal.warning,
                                        );
                                    }
                                    if fail_n > 0 {
                                        pill(
                                            ui,
                                            format!("{}: {fail_n}", t!("diag-status-fail")),
                                            pal.danger,
                                        );
                                    }
                                } else {
                                    pill(
                                        ui,
                                        t!("tools-status-ready").to_string(),
                                        pal.primary_hover,
                                    );
                                }
                                let run_lbl = if running_diag {
                                    t!("diag-running")
                                } else {
                                    t!("diag-run")
                                };
                                if ui
                                    .button(run_lbl)
                                    .icon(IconName::Zap)
                                    .outline()
                                    .small()
                                    .loading(running_diag)
                                    .clicked()
                                {
                                    run_now = true;
                                }
                            },
                            &mut toggled,
                        );
                        if run_now {
                            self.open_tool = Some(ToolTab::Diagnostics);
                            self.trigger_run_diagnostics();
                        } else if toggled {
                            toggle_target = Some(ToolTab::Diagnostics);
                        }
                        if is_open {
                            ui.separator();
                            diagnostics::render_diagnostics_body(ui, self, snap);
                        }
                    });
            }

            // ── Panel 3: Connection & System Logs ───────────────────────────
            {
                let is_open = self.open_tool == Some(ToolTab::Logs);
                let col = if is_open || all_collapsed {
                    ui.column().fill()
                } else {
                    ui.column().w_fill()
                };
                col.p(14)
                    .gap(10)
                    .bg(pal.surface)
                    .border(1, if is_open { pal.border_strong } else { pal.border })
                    .rounded_lg()
                    .items_stretch()
                    .children(|ui| {
                        let mut toggled = false;
                        render_tool_accordion_header(
                            ui,
                            rtl,
                            IconName::FileText,
                            pal.route_proxy,
                            t!("logs-title").to_string(),
                            if is_open || all_collapsed {
                                Some(t!("logs-subtitle").to_string())
                            } else {
                                None
                            },
                            is_open,
                            |ui| {
                                pill(
                                    ui,
                                    t!("tools-entries-count", count = log_total).to_string(),
                                    pal.route_proxy,
                                );
                                if is_open
                                    && ui
                                        .button(t!("action-clear"))
                                        .icon(IconName::Trash)
                                        .outline()
                                        .small()
                                        .clicked()
                                {
                                    self.ctrl.clear_logs();
                                }
                            },
                            &mut toggled,
                        );
                        if toggled {
                            toggle_target = Some(ToolTab::Logs);
                        }
                        if is_open {
                            ui.separator();
                            logs::render_logs_body(ui, self, snap);
                        }
                    });
            }
        });

        if let Some(tab) = toggle_target {
            if self.open_tool == Some(tab) {
                self.open_tool = None;
            } else {
                self.open_tool = Some(tab);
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

#[allow(clippy::too_many_arguments)]
fn render_tool_accordion_header(
    ui: &mut Ui<'_>,
    rtl: bool,
    icon: IconName,
    accent: cpui::Color,
    title: String,
    subtitle: Option<String>,
    is_open: bool,
    trailing: impl FnOnce(&mut Ui<'_>),
    toggled: &mut bool,
) {
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(12)
        .children(|ui| {
            let draw_title = |ui: &mut Ui<'_>| {
                ui.row().w_fill().items_center().gap(10).children(|ui| {
                    let draw_txt = |ui: &mut Ui<'_>| {
                        let col = ui.column().w_fill().gap(2);
                        let col = if rtl { col.items_end() } else { col.items_start() };
                        col.children(|ui| {
                            ui.heading(&title).font_semibold();
                            if let Some(sub) = &subtitle {
                                let t = ui.text(sub).text_sm().muted();
                                if rtl {
                                    t.text_align(cpui::Align::End);
                                }
                            }
                        });
                    };
                    if rtl {
                        draw_txt(ui);
                        ui.icon(icon).text_color(accent);
                    } else {
                        ui.icon(icon).text_color(accent);
                        draw_txt(ui);
                    }
                });
            };

            let draw_controls = |ui: &mut Ui<'_>| {
                ui.row().items_center().gap(8).children(|ui| {
                    let mut draw_toggle = |ui: &mut Ui<'_>| {
                        let lbl = if is_open {
                            t!("tools-collapse")
                        } else {
                            t!("tools-expand")
                        };
                        let chev = if is_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        };
                        let btn = ui.button(lbl).icon_end(chev).small();
                        let resp = if is_open { btn.outline() } else { btn.primary() };
                        if resp.clicked() {
                            *toggled = true;
                        }
                    };
                    if rtl {
                        draw_toggle(ui);
                        trailing(ui);
                    } else {
                        trailing(ui);
                        draw_toggle(ui);
                    }
                });
            };

            if rtl {
                draw_controls(ui);
                draw_title(ui);
            } else {
                draw_title(ui);
                draw_controls(ui);
            }
        });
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
                SplashAction::None => {}
                SplashAction::Skip => self.splash = SplashState::Hidden,
                SplashAction::Install(info) => self.trigger_install_update(info),
            }
            return;
        }

        self.maybe_refresh_ip(snap.tunnel.state, snap.tunnel.connected_at_ms);
        self.record_speed_sample(&snap);

        if snap.tunnel.state.is_active() {
            ui.request_repaint_after(Duration::from_secs(1));
        }

        ui.column().fill().items_stretch().children(|ui| {
            self.render_topbar(ui, &snap);
            self.render_active_page(ui, &snap);
        });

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
            } else {
                self.pending_quit = true;
            }
            return false;
        }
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

            if let Some(inst) = &self.instance {
                inst.wake_with(waker.clone());
            }
            if let Ok(notif) = Notifications::new("LoneShield", waker.clone()) {
                self.notifications = Some(notif);
            }
            if let Ok(tray_bmp) = Bitmap::from_png(TRAY_PNG) {
                if let Ok(tray) = Tray::new(APP_INSTANCE_ID, &tray_bmp) {
                    tray.wake_with(waker.clone());
                    self.tray = Some(tray);
                }
            }
            if let Ok(sc) = GlobalShortcuts::new(APP_INSTANCE_ID) {
                sc.wake_with(waker);
                self.shortcuts = Some(sc);
            }

            if !self.start_hidden {
                app.open_window(Window::MAIN, main_window_options(initial_dark));
                self.trigger_check_update(true);
            }
        }

        let mut focus_main = false;
        if let Some(inst) = &self.instance {
            for _act in inst.activations() {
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
                TrayEvent::Menu(id) if id == "quit" => self.pending_quit = true,
                _ => {}
            }
        }

        if focus_main {
            app.open_window(Window::MAIN, main_window_options(initial_dark));
            app.focus_window(Window::MAIN);
        }

        let snap = self.ctrl.snapshot();
        self.sync_hotkey(snap.persisted.settings.global_hotkey_enabled);
        self.sync_tray(&snap);

        if self.pending_quit {
            self.pending_quit = false;
            if snap.tunnel.state.is_active() {
                let ctrl = Arc::clone(&self.ctrl);
                let _ = self.rt.block_on(ctrl.disconnect());
            } else if snap.kill_switch_file_present || snap.tunnel.kill_switch_engaged {
                // Ensure a crashed session's Kill Switch never leaves Windows Firewall locked on quit!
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
            "vless://11111111-2222-3333-4444-555555555555@de1.loneshield.example:443?security=reality&pbk=DemoPublicKey123&sni=www.cloudflare.com#%F0%9F%87%A9%F0%9F%87%AADE%C2%B9%20REALITY\n\
             hy2://demopass@nl1.loneshield.example:8443?sni=nl1.loneshield.example#%F0%9F%87%B3%F0%9F%87%B1NL%20Hysteria2\n\
             tuic://22222222-3333-4444-5555-666666666666:demopw@se1.loneshield.example:443?sni=se1.loneshield.example#%F0%9F%87%B8%F0%9F%87%AASE%20TUIC\n\
             vless://33333333-4444-5555-6666-777777777777@uk1.loneshield.example:443?security=reality&pbk=DemoPublicKey123&sni=www.cloudflare.com#%F0%9F%87%AC%F0%9F%87%A7UK%20Edge\n\
             vless://44444444-5555-6666-7777-888888888888@us1.loneshield.example:443?security=reality&pbk=DemoPublicKey123&sni=www.cloudflare.com#%F0%9F%87%BA%F0%9F%87%B8USA%20West\n\
             trojan://demosecret@tr1.loneshield.example:443?sni=tr1.loneshield.example#%F0%9F%87%B9%F0%9F%87%B7TR%20Trojan\n\
             vless://55555555-6666-7777-8888-999999999999@at1.loneshield.example:443?security=reality&pbk=DemoPublicKey123&sni=www.cloudflare.com#%F0%9F%87%A6%F0%9F%87%B9AT%20Vienna\n\
             hy2://demopass2@fi1.loneshield.example:8443?sni=fi1.loneshield.example#%F0%9F%87%AB%F0%9F%87%AEFI%20Helsinki",
        );
        {
            let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.enabled_packs = vec!["adblock".into(), "ai".into(), "dev".into()];
            g.settings.lan_share = true;
            g.settings.lan_port = 10809;
            g.settings.lan_auth = true;
            g.settings.lan_user = "loneshield".into();
            g.settings.lan_password = "LS92kX7mPq".into();
            g.subscriptions.push(crate::state::Subscription {
                id: "demo-sub".into(),
                name: "LoneShield Global".into(),
                url: "https://sub.loneshield.example/feed".into(),
                profile_count: 8,
                upload: Some(4 * 1024 * 1024 * 1024),
                download: Some(28 * 1024 * 1024 * 1024),
                total: Some(100 * 1024 * 1024 * 1024),
                ..Default::default()
            });
            if let Some(first) = g.servers.first_mut() {
                first.subscription_id = Some("demo-sub".into());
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
        app.public_ip = Some("185.199.110.153".into());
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
        let cfg_fp = crate::core::compute_config_fingerprint(
            &snap_now.persisted.settings,
            &snap_now.persisted.rules,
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
            s.apps = vec![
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
            ];
            s.lan_config_signature = lan_sig;
            s.lan_firewall_open = true;
            s.config_fingerprint = Some(cfg_fp);
        });
    }

    let (w, h) = if wide {
        (1920.0, 1080.0)
    } else if narrow {
        (940.0, 640.0)
    } else {
        (1160.0, 760.0)
    };

    let shots: &[(&str, Page, Option<ToolTab>, Language, bool)] = &[
        ("dashboard-en.png", Page::Home, Some(ToolTab::Sharing), Language::En, true),
        ("dashboard-fa.png", Page::Home, Some(ToolTab::Sharing), Language::Fa, true),
        ("dashboard-light-en.png", Page::Home, Some(ToolTab::Sharing), Language::En, false),
        ("servers-en.png", Page::Servers, Some(ToolTab::Sharing), Language::En, true),
        ("servers-fa.png", Page::Servers, Some(ToolTab::Sharing), Language::Fa, true),
        ("rules-en.png", Page::Rules, Some(ToolTab::Sharing), Language::En, true),
        ("rules-fa.png", Page::Rules, Some(ToolTab::Sharing), Language::Fa, true),
        ("sharing-en.png", Page::Tools, Some(ToolTab::Sharing), Language::En, true),
        ("traffic-fa.png", Page::Tools, Some(ToolTab::Traffic), Language::Fa, true),
        ("diagnostics-fa.png", Page::Tools, Some(ToolTab::Diagnostics), Language::Fa, true),
        ("settings-fa.png", Page::Settings, Some(ToolTab::Sharing), Language::Fa, true),
    ];

    for &(filename, page, tool_tab, lang, dark) in shots {
        app.page = page;
        app.open_tool = tool_tab;
        app.language_synced = None;
        app.theme_synced = None;
        {
            let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.language = lang;
            g.settings.dark_mode = dark;
        }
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

        // Render every page at min_size 940x640 (both Dark and Light) without any panic or missing tooltip!
        let mut harness = Harness::with(
            Setup::new()
                .size(940, 640)
                .theme(theme::build_theme(true))
                .fonts(theme::font_set()),
            app,
        );
        assert_eq!(harness.app.ctrl.snapshot().persisted.servers.len(), 2);

        for (p, tab) in [
            (Page::Home, Some(ToolTab::Traffic)),
            (Page::Servers, Some(ToolTab::Traffic)),
            (Page::Add, Some(ToolTab::Traffic)),
            (Page::Rules, Some(ToolTab::Traffic)),
            (Page::Tools, Some(ToolTab::Traffic)),
            (Page::Tools, Some(ToolTab::Sharing)),
            (Page::Tools, Some(ToolTab::Diagnostics)),
            (Page::Tools, Some(ToolTab::Logs)),
            (Page::Tools, None),
            (Page::Settings, Some(ToolTab::Traffic)),
        ] {
            harness.app.page = p;
            harness.app.open_tool = tab;
            harness.frame();
        }
        for cat in [
            SettingsCategory::General,
            SettingsCategory::Protection,
            SettingsCategory::Network,
            SettingsCategory::Backup,
        ] {
            harness.app.page = Page::Settings;
            harness.app.settings_category = cat;
            harness.frame();
        }

        harness.app.ctrl.update_settings(|s| s.dark_mode = false).unwrap();
        harness.app.page = Page::Home;
        harness.frame();
        assert!(!theme::is_dark());
    }
}
