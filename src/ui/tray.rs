//! System tray. CPUI has no tray API: the icon comes from `tray-icon`, and clicks reach the app
//! through a channel plus `Waker`, as the CPUI `App::update` documentation describes.

use super::Snap;
use cpui::Waker;
use std::sync::mpsc::Sender;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum TrayMsg {
    Show,
    Toggle,
    Profile(String),
    Mode(crate::model::Mode),
    /// A quick action (tray entry or global shortcut).
    Quick(crate::model::QuickAction),
    /// Activate a LoneShield profile.
    UsageProfile(String),
    /// Switch to a recent server (reconnects when connected).
    Server(String),
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
}

fn load_icon() -> Result<Icon, String> {
    let bytes: &[u8] = include_bytes!("../../assets/tray.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        other => return Err(format!("unsupported icon format {other:?}")),
    };
    Icon::from_rgba(rgba, info.width, info.height).map_err(|e| e.to_string())
}

impl Tray {
    pub fn build(waker: Waker, tx: Sender<TrayMsg>) -> Result<Tray, String> {
        let menu_tx = tx.clone();
        let menu_waker = waker.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let id = event.id.0.as_str();
            let msg = match id {
                "show" => Some(TrayMsg::Show),
                "toggle" => Some(TrayMsg::Toggle),
                "quit" => Some(TrayMsg::Quit),
                "mode:vpn" => Some(TrayMsg::Mode(crate::model::Mode::Vpn)),
                "mode:gaming" => Some(TrayMsg::Mode(crate::model::Mode::Gaming)),
                "mode:proxy" => Some(TrayMsg::Mode(crate::model::Mode::Proxy)),
                other => {
                    if let Some(p) = other.strip_prefix("profile:") {
                        Some(TrayMsg::Profile(p.to_string()))
                    } else if let Some(p) = other.strip_prefix("usage:") {
                        Some(TrayMsg::UsageProfile(p.to_string()))
                    } else if let Some(p) = other.strip_prefix("recent:") {
                        Some(TrayMsg::Server(p.to_string()))
                    } else if let Some(q) = other.strip_prefix("quick:") {
                        crate::model::QuickAction::ALL.iter().find(|a| format!("{a:?}") == q).map(|a| TrayMsg::Quick(*a))
                    } else {
                        None
                    }
                }
            };
            if let Some(m) = msg {
                let _ = menu_tx.send(m);
                menu_waker.wake();
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let _ = tx.send(TrayMsg::Show);
                waker.wake();
            }
        }));

        let icon = TrayIconBuilder::new()
            .with_icon(load_icon()?)
            .with_tooltip("LoneShield")
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray { icon })
    }

    /// Rebuilds the menu from the current servers and tunnel state.
    pub fn refresh(&self, snap: &Snap, recommended: Option<(String, String, u32)>) {
        let fa = super::i18n::is_persian();
        let running = snap.running();
        let show = MenuItem::with_id("show", super::i18n::tr("Show LoneShield"), true, None);
        let toggle = MenuItem::with_id("toggle", super::i18n::tr(if running { "Disconnect" } else { "Connect" }), true, None);
        let quit = MenuItem::with_id("quit", super::i18n::tr("Quit LoneShield"), true, None);
        let separator = PredefinedMenuItem::separator();

        let checks: Vec<CheckMenuItem> = snap
            .profiles
            .iter()
            .map(|p| {
                CheckMenuItem::with_id(
                    format!("profile:{}", p.id),
                    &p.name,
                    !running,
                    snap.active.as_deref() == Some(p.id.as_str()),
                    None,
                )
            })
            .collect();
        let empty = MenuItem::with_id("none", super::i18n::tr("No servers yet"), false, None);
        let items: Vec<&dyn IsMenuItem> = if checks.is_empty() {
            vec![&empty]
        } else {
            checks.iter().map(|c| c as &dyn IsMenuItem).collect()
        };
        let label = super::i18n::tr(if running { "Server (disconnect to change)" } else { "Switch server" });
        let Ok(servers) = Submenu::with_items(label, true, &items) else { return };
        let current = snap.settings.mode;
        let modes = [
            ("mode:vpn", super::i18n::tr("VPN mode"), crate::model::Mode::Vpn),
            ("mode:gaming", super::i18n::tr("Gaming mode"), crate::model::Mode::Gaming),
            ("mode:proxy", super::i18n::tr("Proxy mode"), crate::model::Mode::Proxy),
        ];
        let mode_items: Vec<CheckMenuItem> = modes
            .iter()
            .map(|(id, text, m)| CheckMenuItem::with_id(*id, *text, !running, current == *m, None))
            .collect();
        let mode_refs: Vec<&dyn IsMenuItem> = mode_items.iter().map(|c| c as &dyn IsMenuItem).collect();
        let Ok(mode_menu) = Submenu::with_items(super::i18n::tr("Mode"), true, &mode_refs) else { return };
        // Status line: real state, server, profile and latency (only when measured).
        let profile = snap.active_usage_profile().map(|p| p.name.clone()).unwrap_or_else(|| super::i18n::tr("no profile").to_string());
        let status = match snap.tunnel.state.as_str() {
            "connected" => {
                let server = snap.tunnel.profile_name.clone().unwrap_or_default();
                let latency = snap.tunnel.latency_ms.map(|ms| format!(" · {ms} ms")).unwrap_or_default();
                if fa { format!("{} · {server} · {profile}{latency}", super::i18n::tr("Connected")) }
                else { format!("Connected · {server} · {profile}{latency}") }
            }
            "starting" => super::i18n::tr_dynamic("Connecting…"),
            "error" => super::i18n::tr("Connection failed").to_string(),
            _ => if fa { format!("{} · {profile}", super::i18n::tr("Disconnected")) } else { format!("Disconnected · {profile}") },
        };
        let status_item = MenuItem::with_id("status", status, false, None);
        let separator2 = PredefinedMenuItem::separator();

        let usage: Vec<CheckMenuItem> = snap
            .usage_profiles
            .iter()
            .map(|p| CheckMenuItem::with_id(format!("usage:{}", p.id), &p.name, true, snap.active_usage.as_deref() == Some(p.id.as_str()), None))
            .collect();
        let usage_refs: Vec<&dyn IsMenuItem> = usage.iter().map(|c| c as &dyn IsMenuItem).collect();
        let Ok(profiles_menu) = Submenu::with_items(super::i18n::tr(if running { "Profile (reconnects)" } else { "Profile" }), !usage.is_empty(), &usage_refs) else { return };

        let recent: Vec<MenuItem> = snap
            .recent_servers
            .iter()
            .filter(|id| snap.profiles.iter().any(|p| &p.id == *id))
            .take(5)
            .map(|id| {
                let current = snap.active.as_deref() == Some(id.as_str());
                MenuItem::with_id(format!("recent:{id}"), format!("{}{}", snap.server_name(id), if current { "  (in use)" } else { "" }), !current, None)
            })
            .collect();
        let none_recent = MenuItem::with_id("none-recent", super::i18n::tr("No recent servers"), false, None);
        let recent_refs: Vec<&dyn IsMenuItem> = if recent.is_empty() { vec![&none_recent] } else { recent.iter().map(|c| c as &dyn IsMenuItem).collect() };
        let Ok(recent_menu) = Submenu::with_items(super::i18n::tr("Recent servers"), true, &recent_refs) else { return };

        let rec_label = match &recommended {
            Some((id, name, score)) if snap.active.as_deref() != Some(id.as_str()) => if fa { format!("استفاده از سرور پیشنهادی: {name} (امتیاز {score})") } else { format!("Use recommended: {name} (score {score})") },
            Some((_, name, _)) => if fa { format!("سرور پیشنهادی: {name} (در حال استفاده)") } else { format!("Recommended: {name} (in use)") },
            None => super::i18n::tr("No recommendation yet").to_string(),
        };
        let rec_on = recommended.as_ref().map(|(id, _, _)| snap.active.as_deref() != Some(id.as_str())).unwrap_or(false);
        let rec_item = MenuItem::with_id("quick:UseRecommendedServer", rec_label, rec_on, None);

        let quick: Vec<MenuItem> = snap
            .settings
            .quick_actions
            .iter()
            .filter(|a| !matches!(a, crate::model::QuickAction::ToggleConnection | crate::model::QuickAction::UseRecommendedServer | crate::model::QuickAction::ShowWindow))
            .map(|a| MenuItem::with_id(format!("quick:{a:?}"), super::i18n::tr_dynamic(a.label()), true, None))
            .collect();
        let quick_refs: Vec<&dyn IsMenuItem> = quick.iter().map(|c| c as &dyn IsMenuItem).collect();
        let Ok(quick_menu) = Submenu::with_items(super::i18n::tr("Quick actions"), !quick.is_empty(), &quick_refs) else { return };

        let Ok(menu) = Menu::with_items(&[&status_item, &separator2, &show, &toggle, &profiles_menu, &mode_menu, &servers, &recent_menu, &rec_item, &quick_menu, &separator, &quit]) else { return };
        let _ = self.icon.set_menu(Some(Box::new(menu)));
        let tip = match snap.tunnel.state.as_str() {
            "connected" => if fa { format!("LoneShield: {} {}", super::i18n::tr("Connected"), snap.tunnel.profile_name.clone().unwrap_or_default()) } else { format!("LoneShield: connected via {}", snap.tunnel.profile_name.clone().unwrap_or_default()) },
            "starting" => super::i18n::tr("LoneShield: connecting…").to_string(),
            "error" => super::i18n::tr("LoneShield: error").to_string(),
            _ => super::i18n::tr("LoneShield: disconnected").to_string(),
        };
        let _ = self.icon.set_tooltip(Some(tip));
    }
}
