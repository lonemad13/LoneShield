//! The floating bubble: a small round button that stays on top of every window. It fades while
//! the pointer is elsewhere and comes back when the pointer reaches it. A click opens a
//! half-circle menu of your Quick Actions around it, with the connection's state in the middle;
//! drag it to move it (the place is remembered), double-click to open LoneShield, right-click to hide
//! it.
//!
//! The window is transparent: on Windows the pointer passes through every pixel the bubble does
//! not draw, so the larger window of the open menu never blocks what is behind it.

use super::kit::{self, AMBER, GREEN, RED, TEXT, TEXT_MUTED};
use super::pages::format_bytes;
use super::{LoneShield, Snap};
use crate::model::QuickAction;
use cpui::{Color, Font, IconName, Options, Rect, Sizing, Ui, Window};
use std::time::{Duration, Instant};

/// The closed bubble's window (the bubble plus a margin for its ring).
const CLOSED: f32 = 64.0;
/// The open menu's window, the hub's distance from its flat side, and the arc.
const OPEN_W: f32 = 180.0;
const OPEN_H: f32 = 264.0;
const HUB_R: f32 = 40.0;
const HUB_INSET: f32 = 46.0;
const ARC_R: f32 = 108.0;
const ITEM_R: f32 = 21.0;
/// Most actions the half circle holds.
const MAX_ITEMS: usize = 7;

pub fn window() -> Window {
    Window::named("bubble")
}

pub fn options(pos: Option<(f32, f32)>) -> Options {
    let (w, h) = screen_size();
    // First time: the right edge of the screen, a third of the way down. A saved place is kept
    // on the screen (the resolution or scaling may have changed since).
    let (x, y) = pos.unwrap_or((w - CLOSED - 24.0, h / 3.0));
    let (x, y) = (x.clamp(0.0, (w - CLOSED).max(0.0)), y.clamp(0.0, (h - CLOSED).max(0.0)));
    Options::new("LoneShield bubble")
        .size(CLOSED, CLOSED)
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .theme(kit::theme())
}

/// The primary screen in logical pixels (the units window positions use): Windows reports
/// physical pixels to a DPI-aware process, so they are divided by the display scaling.
fn screen_size() -> (f32, f32) {
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    let (w, h, dpi) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetDpiForSystem()) };
    let s = (dpi.max(96) as f32 / 96.0).max(1.0);
    ((w.max(800) as f32) / s, (h.max(600) as f32) / s)
}

pub fn icon(a: QuickAction) -> IconName {
    match a {
        QuickAction::ToggleConnection => IconName::Power,
        QuickAction::ShowWindow => IconName::WindowMaximize,
        QuickAction::OpenQuickActions => IconName::Zap,
        QuickAction::NextProfile => IconName::Layers,
        QuickAction::ToggleGamingMode => IconName::Play,
        QuickAction::ToggleProxyMode => IconName::Link,
        QuickAction::OpenServers => IconName::Server,
        QuickAction::UseRecommendedServer => IconName::Sparkle,
        QuickAction::RunDoctor => IconName::Wrench,
        QuickAction::RunDiagnostics => IconName::Compass,
        QuickAction::OpenNetworkMap => IconName::Map,
        QuickAction::MiniMode => IconName::FloatingWindow,
        QuickAction::FloatingBubble => IconName::Circle,
    }
}

#[derive(Default)]
pub struct BubbleState {
    pub open: bool,
    /// The menu opens towards the left (the bubble is on the right of the screen).
    left: bool,
    /// Where a press started (window coordinates), and whether it became a drag.
    press: Option<((f32, f32), bool)>,
    /// Drawn opacity, eased towards its target.
    alpha: f32,
    last: Option<Instant>,
    /// The closed window's position as last saved.
    saved: Option<(f32, f32)>,
    /// A move or resize waiting for the next frame (CPUI applies them after the frame).
    settle: u8,
    /// Screenshots only: draw it open (or closed) with this item under the pointer.
    pub(crate) preview: Option<(bool, Option<usize>)>,
}

impl BubbleState {
    /// Where the hub's centre is inside the window.
    fn hub(&self) -> (f32, f32) {
        if !self.open {
            (CLOSED / 2.0, CLOSED / 2.0)
        } else if self.left {
            (OPEN_W - HUB_INSET, OPEN_H / 2.0)
        } else {
            (HUB_INSET, OPEN_H / 2.0)
        }
    }

    /// Centres of the menu items, along a half circle facing the middle of the screen.
    fn items(&self, n: usize) -> Vec<(f32, f32)> {
        let (bx, by) = self.hub();
        (0..n)
            .map(|i| {
                // From the top (90°) round to the bottom (270°), through the side away from the edge.
                let t = if n == 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
                let a = (90.0 + 180.0 * t).to_radians();
                let dx = a.cos() * ARC_R;
                let x = if self.left { bx + dx } else { bx - dx };
                (x, by - a.sin() * ARC_R)
            })
            .collect()
    }
}

fn inside(p: (f32, f32), c: (f32, f32), r: f32) -> bool {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    dx * dx + dy * dy <= r * r
}

fn state_color(state: &str) -> Color {
    match state {
        "connected" => GREEN,
        "starting" | "stopping" => AMBER,
        "error" => RED,
        _ => TEXT_MUTED,
    }
}

fn short_rate(b: u64) -> String {
    format_bytes(b).replace(' ', "")
}

impl LoneShield {
    pub(crate) fn bubble_ui(&mut self, ui: &mut Ui<'_>, snap: &Snap) {
        let t = &snap.tunnel;
        let color = state_color(&t.state);
        let actions: Vec<QuickAction> = snap.settings.quick_actions.iter().copied().filter(|a| *a != QuickAction::FloatingBubble).take(MAX_ITEMS).collect();
        let idle = (snap.settings.bubble_opacity as f32 / 100.0).clamp(0.15, 1.0);
        let b = &mut self.bubble;
        if b.settle > 0 {
            b.settle -= 1;
        }
        if let Some((open, _)) = b.preview {
            b.open = open;
            b.left = true;
        }

        let input = ui.input();
        let pointer = input.pointer;
        let (pressed, released) = (input.pressed, input.released);
        let hub = b.hub();
        let items = if b.open { b.items(actions.len()) } else { Vec::new() };
        let over_hub = pointer.map(|p| inside(p, hub, if b.open { HUB_R } else { 26.0 })).unwrap_or(false);
        let over_item = pointer.and_then(|p| items.iter().position(|c| inside(p, *c, ITEM_R + 3.0))).or(b.preview.and_then(|(_, h)| h));
        let hot = over_hub || over_item.is_some() || b.press.is_some();

        // Fade: quick to appear, slower to fade.
        let now = Instant::now();
        let dt = b.last.map(|l| now.duration_since(l).as_secs_f32()).unwrap_or(0.0).min(0.1);
        b.last = Some(now);
        let target = if hot || b.open { 1.0 } else { idle };
        if b.alpha == 0.0 {
            b.alpha = target;
        }
        let speed = if target > b.alpha { 9.0 } else { 3.0 };
        b.alpha += (target - b.alpha) * (dt * speed).min(1.0);
        if (b.alpha - target).abs() > 0.01 {
            ui.request_repaint_after(Duration::from_millis(16));
        } else {
            b.alpha = target;
        }
        let a = b.alpha;
        let open = b.open;
        let left = b.left;

        let canvas = ui.canvas(Sizing::FILL, Sizing::FILL).paint(|p| {
            let (hx, hy) = hub;
            if open {
                // Items on the half circle; the hovered one grows and shows its colour.
                for (i, (c, action)) in items.iter().zip(&actions).enumerate() {
                    let hover = over_item == Some(i);
                    let r = if hover { ITEM_R + 3.0 } else { ITEM_R };
                    let accent = if *action == QuickAction::ToggleConnection { if snap.running() { RED } else { GREEN } } else { kit::BRAND_LIGHT };
                    p.rounded(Rect::new(c.0 - r - 1.0, c.1 - r - 1.0, 2.0 * r + 2.0, 2.0 * r + 2.0), r + 1.0, kit::BORDER_STRONG.alpha(a));
                    p.rounded(Rect::new(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r), r, if hover { accent.alpha(0.95 * a) } else { kit::SURFACE.alpha(0.97 * a) });
                    let s = 18.0;
                    p.icon(icon(*action), Rect::new(c.0 - s / 2.0, c.1 - s / 2.0, s, s), if hover { Color::hex(0xffffff).alpha(a) } else { accent.alpha(a) });
                }
            }
            // The hub: dark disc, state ring.
            let r = if open { HUB_R } else if over_hub { 27.0 } else { 25.0 };
            p.rounded(Rect::new(hx - r - 3.0, hy - r - 3.0, 2.0 * r + 6.0, 2.0 * r + 6.0), r + 3.0, color.alpha(0.9 * a));
            p.rounded(Rect::new(hx - r, hy - r, 2.0 * r, 2.0 * r), r, kit::BG.alpha(0.96 * a));
            if !open {
                let s = 20.0;
                let connected = t.state == "connected";
                let iy = if connected && t.latency_ms.is_some() { hy - 14.0 } else { hy - s / 2.0 };
                p.icon(IconName::Power, Rect::new(hx - s / 2.0, iy, s, s), color.alpha(a));
                if let (true, Some(ms)) = (connected, t.latency_ms) {
                    let f = Font::mono(10.0);
                    let txt = format!("{ms}ms");
                    let w = p.measure(f, &txt);
                    p.text(f, (hx - w / 2.0, hy + 6.0), &txt, TEXT.alpha(a));
                }
                return;
            }
            // Open: the hub tells the state, or names the action under the pointer.
            let lines: Vec<(String, Font, Color)> = match over_item.and_then(|i| actions.get(i)) {
                Some(act) => {
                    let label = match act {
                        QuickAction::ToggleConnection => if snap.running() { "Disconnect" } else { "Connect" },
                        QuickAction::ShowWindow => "Open LoneShield",
                        QuickAction::OpenQuickActions => "Quick Actions",
                        QuickAction::NextProfile => "Next profile",
                        QuickAction::ToggleGamingMode => "Gaming mode",
                        QuickAction::ToggleProxyMode => "Proxy mode",
                        QuickAction::OpenServers => "Servers",
                        QuickAction::UseRecommendedServer => "Best server",
                        QuickAction::RunDoctor => "Doctor",
                        QuickAction::RunDiagnostics => "Diagnostics",
                        QuickAction::OpenNetworkMap => "Network map",
                        QuickAction::MiniMode => "Mini mode",
                        QuickAction::FloatingBubble => "Hide bubble",
                    };
                    label.split(' ').map(|w| (w.to_string(), Font::ui(11.5), TEXT.alpha(a))).collect()
                }
                None => {
                    let state = match t.state.as_str() {
                        "connected" => "Connected",
                        "starting" => "Connecting",
                        "stopping" => "Stopping",
                        "error" => "Error",
                        _ => "Off",
                    };
                    let mut v = vec![(state.to_string(), Font::ui(12.0), color.alpha(a))];
                    if t.state == "connected" {
                        if let Some(ms) = t.latency_ms {
                            v.push((format!("{ms} ms"), Font::mono(10.0), TEXT.alpha(a)));
                        }
                        v.push((format!("↓{}/s", short_rate(t.download_speed)), Font::mono(9.5), TEXT_MUTED.alpha(a)));
                    } else {
                        let server = t.profile_name.clone().or_else(|| snap.active.as_ref().map(|id| snap.server_name(id))).unwrap_or_default();
                        let short: String = server.chars().take(9).collect();
                        if !short.is_empty() {
                            v.push((short, Font::ui(10.0), TEXT_MUTED.alpha(a)));
                        }
                    }
                    v
                }
            };
            let lh = 14.0;
            let top = hy - lines.len() as f32 * lh / 2.0;
            for (k, (txt, f, c)) in lines.iter().enumerate() {
                let w = p.measure(*f, txt);
                p.text(*f, (hx - w / 2.0, top + k as f32 * lh), txt, *c);
            }
            let _ = left;
        });

        // Tooltip with the action's full name.
        if let Some(i) = over_item {
            if let Some(act) = actions.get(i) {
                ui.tooltip(&canvas, super::i18n::tr_dynamic(act.label()));
            }
        } else if over_hub && !open {
            let tip = match (t.state.as_str(), t.profile_name.as_deref()) {
                ("connected", Some(s)) => format!("Connected · {s} · ↓{}/s ↑{}/s\nClick for actions · drag to move · right-click to hide", format_bytes(t.download_speed), format_bytes(t.upload_speed)),
                (st, _) => format!("LoneShield: {st}\nClick for actions · drag to move · right-click to hide"),
            };
            ui.tooltip(&canvas, tip);
        }

        // Interaction.
        let mut run: Option<QuickAction> = None;
        let mut toggle_open = false;
        let mut hide = false;
        let mut show_main = false;
        let b = &mut self.bubble;
        if pressed && over_hub {
            b.press = pointer.map(|p| (p, false));
        }
        if let (Some((start, moved)), Some(pt)) = (b.press.as_mut(), pointer) {
            if !*moved && (pt.0 - start.0).abs() + (pt.1 - start.1).abs() > 4.0 && !b.open {
                *moved = true;
                ui.drag_window();
            }
        }
        if released {
            match b.press.take() {
                Some((_, false)) if over_hub => toggle_open = true,
                Some(_) => {}
                None => {
                    if let Some(i) = over_item {
                        run = actions.get(i).copied();
                    }
                }
            }
        }
        if canvas.double_clicked() && over_hub {
            show_main = true;
        }
        if canvas.secondary_clicked() && over_hub {
            hide = true;
        }
        // Clicking anywhere else (another window takes the focus) closes the menu.
        if b.open && !ui.window_focused() && b.settle == 0 && run.is_none() && !toggle_open {
            toggle_open = true;
        }

        // Open or close: grow the window around the hub so the bubble stays where it is.
        if toggle_open || (run.is_some() && b.open) {
            if let Some((wx, wy)) = ui.window_position() {
                let (hx, hy) = b.hub();
                let screen_hub = (wx + hx, wy + hy);
                if !b.open {
                    let (sw, _) = screen_size();
                    b.left = screen_hub.0 > sw / 2.0;
                }
                b.open = !b.open;
                let (nx, ny) = b.hub();
                let (w, h) = if b.open { (OPEN_W, OPEN_H) } else { (CLOSED, CLOSED) };
                ui.set_window_size(w, h);
                ui.set_window_position(screen_hub.0 - nx, screen_hub.1 - ny);
                b.settle = 3;
                if b.open {
                    ui.focus_window();
                }
            }
        }

        // Remember where the closed bubble was left.
        let mut save: Option<(f32, f32)> = None;
        if !b.open && b.press.is_none() && b.settle == 0 {
            if let Some(pos) = ui.window_position() {
                let known = b.saved.or(snap.settings.bubble_pos);
                if known.map(|k| (k.0 - pos.0).abs() + (k.1 - pos.1).abs() > 2.0).unwrap_or(true) {
                    b.saved = Some(pos);
                    save = Some(pos);
                }
            }
        }
        if snap.tunnel.state == "connected" || snap.tunnel.state == "starting" {
            ui.request_repaint_after(Duration::from_secs(1));
        }
        if b.settle > 0 {
            ui.request_repaint_after(Duration::from_millis(50));
        }

        if let Some(pos) = save {
            self.update_settings(|s| s.bubble_pos = Some(pos));
        }
        if let Some(a) = run {
            self.quick(a);
        }
        if show_main {
            self.pending.show = true;
        }
        if hide {
            self.update_settings(|s| s.bubble = false);
            self.pending.bubble = Some(false);
        }
        if show_main || hide || run.is_some() {
            if let Some(w) = &self.waker {
                w.wake();
            }
        }
    }
}
