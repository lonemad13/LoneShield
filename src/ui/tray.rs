//! System tray. CPUI has no tray API: the icon comes from `tray-icon`, and clicks reach the app
//! through a channel plus `Waker`, as the CPUI `App::update` documentation describes.

use super::Snap;
use super::i18n::tr;
use cpui::Waker;
use std::sync::mpsc::Sender;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum TrayMsg {
    Show,
    Toggle,
    Profile(String),
    Mode(crate::model::Mode),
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
                other => other.strip_prefix("profile:").map(|p| TrayMsg::Profile(p.to_string())),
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
    pub fn refresh(&self, snap: &Snap) {
        let running = snap.running();
        let show = MenuItem::with_id("show", tr("Show LoneShield"), true, None);
        let toggle = MenuItem::with_id("toggle", if running { tr("Disconnect") } else { tr("Connect") }, true, None);
        let quit = MenuItem::with_id("quit", tr("Quit LoneShield"), true, None);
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
        let empty = MenuItem::with_id("none", tr("No servers yet"), false, None);
        let items: Vec<&dyn IsMenuItem> = if checks.is_empty() {
            vec![&empty]
        } else {
            checks.iter().map(|c| c as &dyn IsMenuItem).collect()
        };
        let label = if running { tr("Server (disconnect to change)") } else { tr("Switch server") };
        let Ok(servers) = Submenu::with_items(label, true, &items) else { return };
        let current = snap.settings.mode;
        let modes = [
            ("mode:vpn", tr("VPN mode"), crate::model::Mode::Vpn),
            ("mode:gaming", tr("Gaming mode"), crate::model::Mode::Gaming),
            ("mode:proxy", tr("Proxy mode"), crate::model::Mode::Proxy),
        ];
        let mode_items: Vec<CheckMenuItem> = modes
            .iter()
            .map(|(id, text, m)| CheckMenuItem::with_id(*id, *text, !running, current == *m, None))
            .collect();
        let mode_refs: Vec<&dyn IsMenuItem> = mode_items.iter().map(|c| c as &dyn IsMenuItem).collect();
        let Ok(mode_menu) = Submenu::with_items(tr("Mode"), true, &mode_refs) else { return };
        let Ok(menu) = Menu::with_items(&[&show, &toggle, &mode_menu, &servers, &separator, &quit]) else { return };
        let _ = self.icon.set_menu(Some(Box::new(menu)));
        let tip = match snap.tunnel.state.as_str() {
            "connected" => tr("LoneShield: connected"),
            "starting" => tr("LoneShield: connecting…"),
            "error" => tr("LoneShield: error"),
            _ => tr("LoneShield: disconnected"),
        };
        let _ = self.icon.set_tooltip(Some(tip));
    }
}
