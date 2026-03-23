use eframe::egui;

use crate::board::*;

use super::{GomokuApp, GameMode};

impl GomokuApp {
    pub(super) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.heading("Gomoku");
        ui.separator();

        self.draw_turn_indicator(ui);
        ui.separator();
        self.draw_captures(ui);
        ui.separator();
        self.draw_ai_timer(ui);
        ui.separator();
        self.draw_debug_panel(ui);
        ui.separator();
        self.draw_mode_selector(ui);
        ui.separator();

        if ui.button("New Game").clicked() {
            self.reset();
        }

        ui.separator();

        if !self.status_message.is_empty() {
            ui.label(&self.status_message);
        }
    }

    fn draw_turn_indicator(&self, ui: &mut egui::Ui) {
        if self.game_over {
            let winner_text = egui::RichText::new(&self.status_message)
                .color(egui::Color32::from_rgb(255, 200, 0))
                .strong()
                .size(16.0);
            ui.label(winner_text);
        } else {
            let turn_text = match self.board.turn {
                Cell::Black => "Black's turn",
                Cell::White => "White's turn",
                _ => "",
            };
            let stone_color = match self.board.turn {
                Cell::Black => egui::Color32::from_rgb(20, 20, 20),
                Cell::White => egui::Color32::from_rgb(220, 220, 220),
                _ => egui::Color32::GRAY,
            };
            ui.horizontal(|ui| {
                let (resp, painter) = ui.allocate_painter(
                    egui::Vec2::new(16.0, 16.0),
                    egui::Sense::hover(),
                );
                painter.circle_filled(resp.rect.center(), 7.0, stone_color);
                if self.board.turn == Cell::White {
                    painter.circle_stroke(
                        resp.rect.center(),
                        7.0,
                        egui::Stroke::new(1.0, egui::Color32::GRAY),
                    );
                }
                ui.label(egui::RichText::new(turn_text).strong().size(14.0));
            });
        }
    }

    fn draw_captures(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Captures").strong());
        ui.horizontal(|ui| {
            ui.label("Black:");
            let black_cap = self.board.black_captures as f32 / 5.0;
            ui.add(egui::ProgressBar::new(black_cap)
                .text(format!("{}/5 pairs", self.board.black_captures)));
        });
        ui.horizontal(|ui| {
            ui.label("White:");
            let white_cap = self.board.white_captures as f32 / 5.0;
            ui.add(egui::ProgressBar::new(white_cap)
                .text(format!("{}/5 pairs", self.board.white_captures)));
        });
    }

    fn draw_ai_timer(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("AI Timer").strong());
        let timer_color = if self.ai_timer_ms > 500 {
            egui::Color32::from_rgb(255, 60, 60)
        } else if self.ai_timer_ms > 300 {
            egui::Color32::from_rgb(255, 180, 0)
        } else {
            egui::Color32::from_rgb(0, 200, 80)
        };
        ui.colored_label(
            timer_color,
            egui::RichText::new(format!("{} ms", self.ai_timer_ms)).size(18.0).strong(),
        );
        ui.label(format!("Depth: {} | Nodes: {}", self.ai_depth_reached, self.ai_nodes));
        ui.label(format!("Move #{}", self.board.move_count));
    }

    fn draw_debug_panel(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.debug_mode, "Debug mode");

        if !self.debug_mode {
            return;
        }

        ui.separator();
        ui.label(egui::RichText::new("Debug Info").strong());

        // Heuristic scores
        ui.label(format!("Heuristic (Black): {}", self.heuristic_score_black));
        ui.label(format!("Heuristic (White): {}", self.heuristic_score_white));
        let balance = self.heuristic_score_black - self.heuristic_score_white;
        let balance_text = if balance > 0 {
            format!("Advantage: Black +{}", balance)
        } else if balance < 0 {
            format!("Advantage: White +{}", -balance)
        } else {
            String::from("Position: Equal")
        };
        ui.label(balance_text);

        ui.separator();

        // Threats
        ui.label(egui::RichText::new("Threats").strong());
        let black_threats = count_threats(&self.board, Cell::Black);
        let white_threats = count_threats(&self.board, Cell::White);
        ui.label(format!("Black: {} open-3, {} open-4", black_threats.0, black_threats.1));
        ui.label(format!("White: {} open-3, {} open-4", white_threats.0, white_threats.1));

        // Suggested move
        if let Some((sx, sy)) = self.suggested_move {
            let col_char = {
                let c = if sx >= 8 { sx + 1 } else { sx };
                (b'A' + c as u8) as char
            };
            ui.label(format!("Suggestion: {}{}", col_char, BOARD_SIZE - sy));
        }
    }

    fn draw_mode_selector(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Game Mode").strong());
        let current_mode_text = match self.mode {
            GameMode::HumanVsAI { ai_color: Cell::White } => "Human vs AI (AI=White)",
            GameMode::HumanVsAI { ai_color: Cell::Black } => "Human vs AI (AI=Black)",
            GameMode::HumanVsAI { .. } => "Human vs AI",
            GameMode::HumanVsHuman => "Human vs Human",
            GameMode::AIVsAI => "AI vs AI",
        };
        ui.label(format!("Current: {}", current_mode_text));
        ui.add_space(4.0);

        if ui.button("Human vs AI (AI = White)").clicked() {
            self.mode = GameMode::HumanVsAI { ai_color: Cell::White };
            self.reset();
        }
        if ui.button("Human vs AI (AI = Black)").clicked() {
            self.mode = GameMode::HumanVsAI { ai_color: Cell::Black };
            self.reset();
        }
        if ui.button("Human vs Human").clicked() {
            self.mode = GameMode::HumanVsHuman;
            self.reset();
        }
        if ui.button("AI vs AI").clicked() {
            self.mode = GameMode::AIVsAI;
            self.reset();
        }
    }
}

/// Count threats (open-3s, open-4s) for a player
fn count_threats(board: &Board, player: Cell) -> (i32, i32) {
    let mut open_threes = 0;
    let mut open_fours = 0;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] != player {
                continue;
            }
            for &(dx, dy) in &DIRECTIONS {
                let consecutive = board.count_consecutive(x as i32, y as i32, dx, dy, player);
                if consecutive == 3 || consecutive == 4 {
                    let before_x = x as i32 - dx;
                    let before_y = y as i32 - dy;
                    let after_x = x as i32 + consecutive * dx;
                    let after_y = y as i32 + consecutive * dy;
                    let before_open = Board::in_bounds(before_x, before_y)
                        && board.cells[before_y as usize][before_x as usize] == Cell::Empty;
                    let after_open = Board::in_bounds(after_x, after_y)
                        && board.cells[after_y as usize][after_x as usize] == Cell::Empty;

                    if consecutive == 3 && before_open && after_open {
                        open_threes += 1;
                    } else if consecutive == 4 && (before_open || after_open) {
                        open_fours += 1;
                    }
                }
            }
        }
    }

    (open_threes, open_fours)
}
