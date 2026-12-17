//! Main CPUI 0.3.0 v2.0 application shell:
//! Modern floating Top Navigation Bar, unified effortless UX, dual Dark/Light Cosmic Violet theme,
//! real-time speed waveform sampling, desktop Tray submenus, Global Hotkey, and headless UI tests.

pub mod components;
pub mod dashboard;
pub mod diagnostics;
pub mod locale;
pub mod logs;
pub mod rules;
pub mod servers;
pub mod settings;
pub mod sharing;
pub mod splash;
pub mod theme;

use crate::core::diagnostics::DiagnosticsReport;
use crate::core::singbox::TUN_ADAPTER_NAME;
use crate::core::ConnectionState;
use crate::service::{AppController, AppSnapshot};
use crate::state::{AppSettings, Language, RuleAction, RuleKind, TunnelMode};
use crate::ui::components::{pill, state_label};
use crate::ui::logs::{LogFilterKind, LogRouteFilter};
use crate::ui::splash::{render_splash, SplashAction, SplashState};
use crate::win::autostart::{self, RunningApp};
use crate::win::updater::{DownloadProgress, UpdateInfo};
use cpui::{
    t, App, AppControl, Appearance, Bitmap, ClipboardImage, Context, IconName, Offscreen, Options,
    Shortcut, Ui, Window,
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
    Sharing,
    Diagnostics,
    Logs,
}

enum BgResult {
    Connected(Result<(), String>),
    Disconnected(Result<(), String>),
    SwitchedServer(Result<(), String>),
    AutoSelectUpdated(Result<(), String>),
    Unlocked(Result<(), String>),
    DatasetsUpdated(Result<(), String>),
    SubAdded(Result<String, String>),
    SubRefreshed(Result<String, String>),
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
    pub tool_tab: ToolTab,
    pub splash: SplashState,
    pub start_hidden: bool,
    started: bool,
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    tray_signature: String,
    shortcuts: Option<GlobalShortcuts>,
    hotkey_registered: bool,
    notifications: Option<Notifications>,
    brand_mark: Option<Bitmap>,
    window_icon: Option<Bitmap>,
    tx: Sender<(String, BgResult)>,
    rx: Receiver<(String, BgResult)>,
    busy: HashSet<String>,
    pending_toasts: Vec<String>,
    language_synced: Option<Language>,
    theme_synced: Option<bool>,

    // Live telemetry waveform ring buffers
    pub speed_down_history: VecDeque<u64>,
    pub speed_up_history: VecDeque<u64>,
    last_speed_sample: Option<Instant>,

    // Page-local UI states
    pub public_ip: Option<String>,
    last_ip_fetch_state: Option<ConnectionState>,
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

pub fn shared_options() -> Options {
    let mut opts = Options::new("LoneShield")
        .app_id(APP_INSTANCE_ID)
        .appearance(Appearance::Dark)
        .themes(theme::build_theme(false), theme::build_theme(true))
        .fonts(theme::font_set());
    if let Ok(icon) = Bitmap::from_png(WINDOW_PNG) {
        opts = opts.icon(icon);
    }
    opts
}

pub fn main_window_options() -> Options {
    shared_options()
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
            tool_tab: ToolTab::Sharing,
            splash,
            start_hidden,
            started: false,
            instance,
            tray: None,
            tray_signature: String::new(),
            shortcuts: None,
            hotkey_registered: false,
            notifications: None,
            brand_mark: Bitmap::from_png(BRAND_MARK_PNG).ok(),
            window_icon: Bitmap::from_png(WINDOW_PNG).ok(),
            tx,
            rx,
            busy: HashSet::new(),
            pending_toasts,
            language_synced: None,
            theme_synced: None,
            speed_down_history: VecDeque::from(vec![0u64; SPARKLINE_POINTS]),
            speed_up_history: VecDeque::from(vec![0u64; SPARKLINE_POINTS]),
            last_speed_sample: None,
            public_ip: None,
            last_ip_fetch_state: None,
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
        self.busy.contains(key)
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

    pub fn set_language(&mut self, ui: &mut Ui<'_>, lang: Language) {
        self.update_settings(|s| s.language = lang);
        locale::set_rtl_flag(lang.is_rtl());
        ui.set_language(lang.tag());
        self.language_synced = Some(lang);
        self.tray_signature.clear();
    }

    pub fn toggle_language(&mut self, ui: &mut Ui<'_>) {
        let cur = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .language;
        self.set_language(ui, cur.toggle());
    }

    pub fn set_dark_mode(&mut self, ui: &mut Ui<'_>, dark: bool) {
        self.update_settings(|s| s.dark_mode = dark);
        theme::set_dark_flag(dark);
        ui.set_theme(theme::build_theme(dark));
        ui.set_appearance(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        self.theme_synced = Some(dark);
    }

    pub fn toggle_dark_mode(&mut self, ui: &mut Ui<'_>) {
        let cur = self
            .ctrl
            .data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings
            .dark_mode;
        self.set_dark_mode(ui, !cur);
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

    pub fn trigger_refresh_lan_ip(&mut self) {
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
                .map(|(sub, sum)| format!("{} ({} servers)", sub.name, sum.total_in_feed));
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
                .map(|sum| {
                    format!(
                        "Updated: {} servers (+{} / -{})",
                        sum.total_in_feed, sum.added, sum.removed
                    )
                });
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
        let should_push = self
            .last_speed_sample
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if !should_push {
            return;
        }
        self.last_speed_sample = Some(Instant::now());
        let (down, up) = if snap.tunnel.state == ConnectionState::Connected {
            (snap.tunnel.down_speed_bps, snap.tunnel.up_speed_bps)
        } else {
            (0, 0)
        };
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
                BgResult::LanIp(ip) => self.lan_ip = ip,
                BgResult::DiagnosticsDone(report) => {
                    if let Some(ip) = &report.public_ip {
                        self.public_ip = Some(ip.clone());
                    }
                    self.diag_report = Some(report);
                }
                BgResult::BackupExported(Ok(())) => {
                    self.pending_toasts.push("Encrypted backup saved".into());
                }
                BgResult::BackupExported(Err(e)) => self.pending_toasts.push(e),
                BgResult::BackupRestored(Ok(count)) => {
                    self.settings_draft = None;
                    self.lan_draft = None;
                    self.language_synced = None;
                    self.theme_synced = None;
                    self.tray_signature.clear();
                    self.pending_toasts
                        .push(format!("Backup restored ({count} servers)"));
                }
                BgResult::BackupRestored(Err(e)) => self.pending_toasts.push(e),
                BgResult::Unlocked(Ok(())) => {
                    self.pending_toasts.push("Network unlocked".into());
                }
                BgResult::Unlocked(Err(e)) => self.pending_toasts.push(e),
                BgResult::DatasetsUpdated(Ok(())) => {
                    self.pending_toasts.push("Iranian datasets updated".into());
                }
                BgResult::DatasetsUpdated(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubAdded(Ok(msg)) => {
                    self.add_input.clear();
                    self.add_sub_name.clear();
                    self.add_feedback = Some(msg);
                }
                BgResult::SubAdded(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubRefreshed(Ok(msg)) => self.pending_toasts.push(msg),
                BgResult::SubRefreshed(Err(e)) => self.pending_toasts.push(e),
                BgResult::SubsRefreshedAll(ok, fail) => {
                    self.pending_toasts
                        .push(format!("Subscriptions refreshed: {ok} ok, {fail} failed"));
                }
                BgResult::ServerTested(_id, Ok(ms)) => {
                    self.pending_toasts.push(format!("Relay delay: {ms} ms"));
                }
                BgResult::ServerTested(_id, Err(e)) => self.pending_toasts.push(e),
                BgResult::AllTested(ok) => {
                    self.pending_toasts.push(format!("{ok} server(s) reachable"));
                }
                BgResult::SpeedTested(_id, Ok((dl, ul))) => {
                    self.pending_toasts
                        .push(format!("Speed test: ↓{dl:.1} Mbps / ↑{ul:.1} Mbps"));
                }
                BgResult::SpeedTested(_id, Err(e)) => self.pending_toasts.push(e),
                BgResult::FastestSelected(Ok((_id, ms))) => {
                    self.pending_toasts
                        .push(format!("Selected fastest server ({ms} ms)"));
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

    fn maybe_refresh_ip(&mut self, state: ConnectionState) {
        if self.last_ip_fetch_state == Some(state) {
            return;
        }
        if matches!(state, ConnectionState::Connected | ConnectionState::Disconnected) {
            self.last_ip_fetch_state = Some(state);
            let ctrl = Arc::clone(&self.ctrl);
            self.spawn_job("public-ip", async move {
                BgResult::PublicIp(ctrl.fetch_public_ip().await.ok())
            });
        }
    }

    fn sync_hotkey(&mut self, enabled: bool) {
        let Some(shortcuts) = &self.shortcuts else {
            return;
        };
        let Some(combo) = Shortcut::parse("ctrl-alt-l") else {
            return;
        };
        if enabled && !self.hotkey_registered {
            if shortcuts.register(combo, "Toggle LoneShield VPN").is_ok() {
                self.hotkey_registered = true;
            }
        } else if !enabled && self.hotkey_registered {
            let _ = shortcuts.unregister(combo);
            self.hotkey_registered = false;
        }
    }

    fn sync_tray(&mut self, snap: &AppSnapshot) {
        let Some(tray) = &self.tray else {
            return;
        };
        let s = &snap.persisted.settings;
        let sig = format!(
            "{:?}|{}|{:?}|{:?}|{:?}|{}|{:?}|{}",
            snap.tunnel.state,
            snap.tunnel.server_name,
            snap.tunnel.latency_ms,
            s.language,
            s.tunnel_mode,
            s.auto_select_fastest,
            snap.persisted.active_server_id,
            snap.persisted.servers.len(),
        );
        if sig == self.tray_signature {
            return;
        }
        self.tray_signature = sig;

        let active = snap.tunnel.state.is_active();
        let status_text = if active {
            format!(
                "{} — {}",
                state_label(snap.tunnel.state),
                snap.tunnel.server_name
            )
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
            .item(TrayItem::new(toggle_id, toggle_label))
            .separator()
            .submenu(t!("tray-mode").to_string(), mode_menu);

        if !snap.persisted.servers.is_empty() {
            let mut srv_menu = TrayMenu::new();
            if snap.persisted.servers.len() >= 2 {
                srv_menu = srv_menu
                    .item(
                        TrayItem::new("srv:auto", t!("tray-auto-fastest").to_string())
                            .checked(s.auto_select_fastest),
                    )
                    .separator();
            }
            for node in snap.persisted.servers.iter().take(12) {
                let is_sel = !s.auto_select_fastest
                    && snap.persisted.active_server_id.as_deref() == Some(node.id.as_str());
                srv_menu = srv_menu.item(
                    TrayItem::new(
                        format!("srv:{}", node.id),
                        format!("{} ({})", node.name, node.protocol.protocol_label()),
                    )
                    .checked(is_sel),
                );
            }
            menu = menu.submenu(t!("tray-servers").to_string(), srv_menu);
        }

        menu = menu
            .separator()
            .item(TrayItem::new("quit", t!("tray-quit").to_string()));
        tray.set_menu(&menu);
    }

    /// Sleek floating Top Navigation Bar (Raycast / Tailscale style — replaces the heavy sidebar!).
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
            .h(62)
            .px(20)
            .bg(pal.topbar)
            .items_center()
            .justify_between()
            .gap(16)
            .children(|ui| {
                let draw_brand = |ui: &mut Ui<'_>| {
                    ui.row().items_center().gap(10).children(|ui| {
                        let draw_logo = |ui: &mut Ui<'_>| {
                            if let Some(icon) = self.brand_mark.as_ref().or(self.window_icon.as_ref()) {
                                ui.image(icon).w(32).h(32);
                            }
                        };
                        let draw_title = |ui: &mut Ui<'_>| {
                            let c = ui.column().gap(1);
                            let c = if rtl { c.items_end() } else { c.items_start() };
                            c.children(|ui| {
                                ui.row().items_center().gap(6).children(|ui| {
                                    ui.heading("LoneShield").font_bold();
                                    ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                        .text_size(11)
                                        .muted();
                                });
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
                        .p(4)
                        .gap(4)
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
                    ui.row().items_center().gap(6).children(|ui| {
                        // Live compact status pill when connected
                        if snap.tunnel.state == ConnectionState::Connected {
                            let label = match snap.tunnel.latency_ms {
                                Some(ms) => format!("{ms} ms"),
                                None => state_label(snap.tunnel.state),
                            };
                            pill(ui, label, pal.success);
                        }

                        // Light / Dark theme toggle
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

                        // Language switcher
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

                        // Quit icon button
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
            self.toggle_dark_mode(ui);
        }
        if toggle_lang {
            self.toggle_language(ui);
        }
        if ask_quit {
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

    fn render_tools_hub(&mut self, ui: &mut Ui<'_>, snap: &AppSnapshot) {
        let pal = theme::palette();
        let rtl = locale::is_rtl();

        // Compact floating sub-tab pill bar for Tools (LAN Sharing | Quick Diagnostics | Live Logs)
        ui.row()
            .w_fill()
            .px(26)
            .pt(14)
            .items_center()
            .justify_between()
            .children(|ui| {
                let mut draw_subtabs = |ui: &mut Ui<'_>| {
                    let tabs = [
                        (ToolTab::Sharing, IconName::Wifi, t!("nav-sharing").to_string()),
                        (
                            ToolTab::Diagnostics,
                            IconName::Zap,
                            t!("nav-diagnostics").to_string(),
                        ),
                        (ToolTab::Logs, IconName::FileText, t!("nav-logs").to_string()),
                    ];
                    ui.row()
                        .p(4)
                        .gap(4)
                        .bg(pal.surface)
                        .border(1, pal.border)
                        .rounded(10)
                        .children(|ui| {
                            if rtl {
                                for (tab, icon, lbl) in tabs.iter().rev() {
                                    let btn = ui.button(lbl).icon(*icon).small();
                                    let resp = if self.tool_tab == *tab {
                                        btn.primary()
                                    } else {
                                        btn.ghost()
                                    };
                                    if resp.clicked() {
                                        self.tool_tab = *tab;
                                    }
                                }
                            } else {
                                for (tab, icon, lbl) in &tabs {
                                    let btn = ui.button(lbl).icon(*icon).small();
                                    let resp = if self.tool_tab == *tab {
                                        btn.primary()
                                    } else {
                                        btn.ghost()
                                    };
                                    if resp.clicked() {
                                        self.tool_tab = *tab;
                                    }
                                }
                            }
                        });
                };

                if rtl {
                    ui.row().w_fill().children(|_| {});
                    draw_subtabs(ui);
                } else {
                    draw_subtabs(ui);
                }
            });

        match self.tool_tab {
            ToolTab::Sharing => sharing::render_sharing(ui, self, snap),
            ToolTab::Diagnostics => diagnostics::render_diagnostics(ui, self, snap),
            ToolTab::Logs => logs::render_logs(ui, self, snap),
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

impl App for LoneShieldApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.drain_results();
        for msg in self.pending_toasts.drain(..) {
            ui.toast(msg);
        }

        let snap = self.ctrl.snapshot();

        // Sync Fluent language & RTL flag
        let desired_lang = snap.persisted.settings.language;
        if self.language_synced != Some(desired_lang) {
            locale::set_rtl_flag(desired_lang.is_rtl());
            ui.set_language(desired_lang.tag());
            self.language_synced = Some(desired_lang);
        }

        // Sync Dark/Light theme dynamically
        let desired_dark = snap.persisted.settings.dark_mode;
        if self.theme_synced != Some(desired_dark) {
            theme::set_dark_flag(desired_dark);
            ui.set_theme(theme::build_theme(desired_dark));
            ui.set_appearance(if desired_dark {
                Appearance::Dark
            } else {
                Appearance::Light
            });
            self.theme_synced = Some(desired_dark);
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

        self.maybe_refresh_ip(snap.tunnel.state);
        self.record_speed_sample(&snap);

        if snap.tunnel.state.is_active() {
            ui.request_repaint_after(Duration::from_secs(1));
        }

        // Modern vertical shell: Sleek Top Navigation Bar + Open Bento Canvas
        ui.column().fill().items_stretch().children(|ui| {
            self.render_topbar(ui, &snap);
            self.render_active_page(ui, &snap);
        });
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
            self.pending_quit = true;
            return false;
        }
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.drain_results();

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
                app.open_window(Window::MAIN, main_window_options());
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

        // Global shortcut (Ctrl+Alt+L toggles connect/disconnect)
        let hotkey_pressed = self
            .shortcuts
            .iter()
            .flat_map(GlobalShortcuts::events)
            .any(|ev| matches!(ev, HotkeyEvent::Pressed(_)));
        if hotkey_pressed {
            if self.ctrl.supervisor.snapshot().state.is_active() {
                self.trigger_disconnect();
            } else {
                self.trigger_connect();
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
            app.open_window(Window::MAIN, main_window_options());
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

/// Renders offscreen PNG screenshots of LoneShield v2.0 (Dark + Light, EN + FA) for docs & visual QA.
pub fn render_screenshots(
    mut app: LoneShieldApp,
    out_dir: &std::path::Path,
    demo: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    app.splash = SplashState::Hidden;

    if demo {
        let _ = app.ctrl.import_links(
            "vless://11111111-2222-3333-4444-555555555555@de1.loneshield.example:443?security=reality&pbk=DemoPublicKey123&sni=www.cloudflare.com#Germany%20REALITY\n\
             hy2://demopass@nl1.loneshield.example:8443?sni=nl1.loneshield.example#Netherlands%20Hysteria2\n\
             tuic://22222222-3333-4444-5555-666666666666:demopw@fi1.loneshield.example:443?sni=fi1.loneshield.example#Finland%20TUIC\n\
             trojan://demosecret@tr1.loneshield.example:443?sni=tr1.loneshield.example#Turkey%20Trojan",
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
                profile_count: 4,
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
        // Realistic smooth waveform for live sparkline preview
        let down_wave: Vec<u64> = vec![
            1800, 2400, 3100, 2900, 4200, 5600, 4900, 6200, 7400, 6800, 8100, 7600, 5900, 6400,
            7900, 9200, 8600, 7100, 6800, 8400, 9600, 10200, 8900, 7800, 8200, 9100, 8700, 9400,
            8800, 8300, 8900, 8600,
        ]
        .into_iter()
        .map(|k| k * 1024)
        .collect();
        let up_wave: Vec<u64> = vec![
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

        app.public_ip = Some("185.199.110.153".into());
        app.last_ip_fetch_state = Some(ConnectionState::Connected);
        app.lan_ip = Some("192.168.1.42".into());
        app.route_test_host = "api.openai.com".into();

        // Seed realistic latency & speed telemetry for the 4 demo servers
        let server_ids: Vec<String> = app
            .ctrl
            .snapshot()
            .persisted
            .servers
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let demo_metrics = [
            (Some(88u64), Some(crate::core::probe::SpeedResult { latency_ms: 88, download_mbps: 94.6, upload_mbps: 31.2 })),
            (Some(118u64), Some(crate::core::probe::SpeedResult { latency_ms: 118, download_mbps: 76.4, upload_mbps: 24.8 })),
            (Some(164u64), None),
            (Some(245u64), None),
        ];
        for (id, (lat, spd)) in server_ids.iter().zip(demo_metrics.into_iter()) {
            app.ctrl.set_demo_metrics(id, lat, spd);
        }
        app.diag_report = Some(DiagnosticsReport {
            ran_at_ms: 0,
            public_ip: Some("185.199.110.153".into()),
            checks: vec![
                crate::core::diagnostics::DiagnosticCheck {
                    id: "domestic",
                    status: crate::core::diagnostics::CheckStatus::Pass,
                    latency_ms: Some(34),
                    detail: "HTTP 200 (34 ms)".into(),
                },
                crate::core::diagnostics::DiagnosticCheck {
                    id: "international",
                    status: crate::core::diagnostics::CheckStatus::Pass,
                    latency_ms: Some(118),
                    detail: "HTTP 204 (118 ms)".into(),
                },
                crate::core::diagnostics::DiagnosticCheck {
                    id: "dns_integrity",
                    status: crate::core::diagnostics::CheckStatus::Pass,
                    latency_ms: Some(42),
                    detail: "Clean DNS (142.250.185.46) | Exit IP: 185.199.110.153".into(),
                },
                crate::core::diagnostics::DiagnosticCheck {
                    id: "active_server",
                    status: crate::core::diagnostics::CheckStatus::Pass,
                    latency_ms: Some(112),
                    detail: "Germany REALITY — active tunnel (112 ms)".into(),
                },
                crate::core::diagnostics::DiagnosticCheck {
                    id: "system_core",
                    status: crate::core::diagnostics::CheckStatus::Pass,
                    latency_ms: None,
                    detail: "sing-box: OK · Iran GeoIP/GeoSite: OK · Admin: Yes".into(),
                },
            ],
        });
        let lan_sig = app.ctrl.snapshot().persisted.settings.lan_config_signature();
        app.ctrl.supervisor.update_snapshot(|s| {
            s.state = ConnectionState::Connected;
            s.server_name = "Germany REALITY".into();
            s.server_address = "de1.loneshield.example:443".into();
            s.connected_at_ms = Some(crate::state::now_ms().saturating_sub(5055_000));
            s.latency_ms = Some(118);
            s.up_speed_bps = 1280 * 1024;
            s.down_speed_bps = 8_600 * 1024;
            s.direct_up_total = 48 * 1024 * 1024;
            s.direct_down_total = 312 * 1024 * 1024;
            s.proxy_up_total = 86 * 1024 * 1024;
            s.proxy_down_total = 790 * 1024 * 1024;
            s.open_connections = 14;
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
            ];
            s.lan_config_signature = lan_sig;
            s.lan_firewall_open = true;
        });
    }

    let shots: &[(&str, Page, ToolTab, Language, bool)] = &[
        ("dashboard-en.png", Page::Home, ToolTab::Sharing, Language::En, true),
        ("dashboard-fa.png", Page::Home, ToolTab::Sharing, Language::Fa, true),
        ("dashboard-light-en.png", Page::Home, ToolTab::Sharing, Language::En, false),
        ("servers-en.png", Page::Servers, ToolTab::Sharing, Language::En, true),
        ("rules-en.png", Page::Rules, ToolTab::Sharing, Language::En, true),
        ("sharing-en.png", Page::Tools, ToolTab::Sharing, Language::En, true),
        ("diagnostics-fa.png", Page::Tools, ToolTab::Diagnostics, Language::Fa, true),
        ("settings-fa.png", Page::Settings, ToolTab::Sharing, Language::Fa, true),
    ];

    for &(filename, page, tool_tab, lang, dark) in shots {
        app.page = page;
        app.tool_tab = tool_tab;
        app.language_synced = None;
        app.theme_synced = None;
        {
            let mut g = app.ctrl.data.lock().unwrap_or_else(|e| e.into_inner());
            g.settings.language = lang;
            g.settings.dark_mode = dark;
        }
        locale::set_rtl_flag(lang.is_rtl());
        theme::set_dark_flag(dark);

        let mut target = Offscreen::with_fonts(1160.0, 760.0, 1.0, &theme::font_set())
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
mod tests {
    use super::*;
    use cpui_test::{Harness, Role, Setup};
    use std::sync::Mutex;

    static UI_TEST_LOCK: Mutex<()> = Mutex::new(());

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
    fn home_can_reach_add_connection_page() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        let mut harness = Harness::with(
            Setup::new().size(1160, 760).theme(theme::build_theme(true)),
            app,
        );
        harness.click(Role::Button, "Add connection");
        assert_eq!(harness.app.page, Page::Add);
        harness.frame();
        assert_eq!(harness.app.page, Page::Add);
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
        assert_eq!(
            harness.app.ctrl.snapshot().persisted.settings.language,
            Language::Fa
        );
        assert!(locale::is_rtl());
    }

    #[test]
    fn unified_navigation_and_dark_light_theme_work() {
        let _guard = UI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let app = make_test_app(dir.path());
        app.ctrl
            .import_links(
                "vless://11111111-2222-3333-4444-555555555555@de.example.com:443?security=reality&pbk=PubKey123&sni=www.cloudflare.com#Germany%20Edge\n\
                 hy2://pw123@nl.example.com:8443?sni=nl.example.com#Netherlands%20HY2",
            )
            .unwrap();

        let mut harness = Harness::with(
            Setup::new()
                .size(1160, 760)
                .theme(theme::build_theme(true))
                .fonts(theme::font_set()),
            app,
        );
        assert_eq!(harness.app.ctrl.snapshot().persisted.servers.len(), 2);

        for (p, tab) in [
            (Page::Home, ToolTab::Sharing),
            (Page::Servers, ToolTab::Sharing),
            (Page::Add, ToolTab::Sharing),
            (Page::Rules, ToolTab::Sharing),
            (Page::Tools, ToolTab::Sharing),
            (Page::Tools, ToolTab::Diagnostics),
            (Page::Tools, ToolTab::Logs),
            (Page::Settings, ToolTab::Sharing),
        ] {
            harness.app.page = p;
            harness.app.tool_tab = tab;
            harness.frame();
        }

        // Verify Light theme renders without panics too
        harness.app.ctrl.update_settings(|s| s.dark_mode = false).unwrap();
        harness.app.page = Page::Home;
        harness.frame();
        assert!(!theme::is_dark());
    }
}
