mod api;
mod app;
mod theme;

fn main() {
    env_logger::init();

    let themes = theme::load_themes();
    let default_idx = themes.iter().position(|t| t.name == "OpenCode").unwrap_or(0);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([500.0, 700.0])
            .with_title("ramp"),
        ..Default::default()
    };

    eframe::run_native(
        "ramp",
        options,
        Box::new(|cc| {
            theme::setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::RadioApp::new(themes, default_idx)))
        }),
    )
    .expect("eframe error");
}
