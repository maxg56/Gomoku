use std::time::Duration;

use eframe::egui;

use super::{GameMode, GomokuApp};

/// Repaint interval while a background search is running (~60 fps live timer).
const THINKING_REPAINT: Duration = Duration::from_millis(16);

impl eframe::App for GomokuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The AI never runs on the UI thread: collect finished searches,
        // then start the next one if needed.
        self.process_ai_events();
        self.handle_shortcuts(ctx);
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
        // (A paused AI vs AI game needs no polling.)
        let ai_waiting = self.should_ai_play()
            && !(self.mode == GameMode::AIVsAI && self.spectator.paused && !self.spectator.step);
        if self.worker.has_pending() || ai_waiting || self.needs_suggestion() {
            ctx.request_repaint_after(THINKING_REPAINT);
        }
    }
}

impl GomokuApp {
    /// Ctrl+Z: undo, Ctrl+Y or Ctrl+Shift+Z: redo (not while typing in a
    /// text field, which has its own undo).
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo) = ctx.input_mut(|i| {
            let redo = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            let undo = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (undo, redo)
        });
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
    }
}
