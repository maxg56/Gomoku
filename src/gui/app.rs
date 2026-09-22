use eframe::egui;

use super::{GameMode, GomokuApp};

impl eframe::App for GomokuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.should_ai_play() && !self.ai_thinking {
            self.ai_thinking = true;
            match self.mode {
                GameMode::AIVsAI => self.play_ai_vs_ai_move(),
                GameMode::HumanVsAI { .. } => self.play_ai_move(),
                _ => {}
            }
            self.ai_thinking = false;

            if self.mode == GameMode::AIVsAI && !self.game_over {
                ctx.request_repaint();
            }
        }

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
    }
}
