use std::time::Duration;

use eframe::egui;

use super::GomokuApp;

/// Repaint interval while a background search is running (~60 fps live timer).
const THINKING_REPAINT: Duration = Duration::from_millis(16);

impl eframe::App for GomokuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The AI never runs on the UI thread: collect finished searches,
        // then start the next one if needed.
        self.process_ai_events();
        self.schedule_ai_searches();

        egui::SidePanel::right("sidebar")
            .min_width(220.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.draw_sidebar(ui);
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.draw_board(ui);
        });

        // Keep polling while a search runs (live timer, result pickup) or when
        // one must be started (e.g. right after "New Game" in AI vs AI mode).
        if self.worker.has_pending() || self.should_ai_play() || self.needs_suggestion() {
            ctx.request_repaint_after(THINKING_REPAINT);
        }
    }
}
