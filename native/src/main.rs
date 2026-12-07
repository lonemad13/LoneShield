//! RouteX native shell (CPUI). Stage 0: a themed window that proves the toolchain builds.

use cpui::{App, Color, Options, Theme, Ui};

#[derive(Default)]
struct RouteX {
    connected: bool,
}

impl App for RouteX {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().p(24).gap(16).children(|ui| {
            ui.title("RouteX");
            ui.text("Native shell, stage 0.").muted();
            let label = if self.connected { "Disconnect" } else { "Connect" };
            if ui.button(label).primary().clicked() {
                self.connected = !self.connected;
            }
        });
    }
}

fn theme(base: Theme) -> Theme {
    base.with_accent(Color::hex(0x34d399)).with_radius(12.0)
}

fn main() -> Result<(), cpui::Error> {
    let options = Options::new("RouteX")
        .size(360, 640)
        .min_size(320, 560)
        .themes(theme(Theme::light()), theme(Theme::dark()));
    cpui::run(options, RouteX::default())
}
