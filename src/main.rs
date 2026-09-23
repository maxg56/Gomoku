mod ai;
#[cfg(test)]
mod ai_tests;
#[cfg(test)]
mod audit_tests;
mod board;
mod gui;
mod rules;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod tests;

use gui::GomokuApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([900.0, 650.0])
            .with_min_inner_size([800.0, 600.0])
            .with_title("Gomoku"),
        ..Default::default()
    };

    eframe::run_native(
        "Gomoku",
        options,
        Box::new(|cc| Ok(Box::new(GomokuApp::new(cc)))),
    )
}
