use eframe::egui;

use crate::board::*;

use super::ai_worker::AiSlot;
use super::{GameMode, GomokuApp};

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
        self.draw_advantage_curve(ui);
        ui.separator();
        self.draw_timer_sparkline(ui);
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
                let (resp, painter) =
                    ui.allocate_painter(egui::Vec2::new(16.0, 16.0), egui::Sense::hover());
                painter.circle_filled(resp.rect.center(), 7.0, stone_color);
                if self.board.turn == Cell::White {
                    painter.circle_stroke(
                        resp.rect.center(),
                        7.0,
                        egui::Stroke::new(1.0_f32, egui::Color32::GRAY),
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
            ui.add(
                egui::ProgressBar::new(black_cap)
                    .text(format!("{}/5 pairs", self.board.black_captures)),
            );
        });
        ui.horizontal(|ui| {
            ui.label("White:");
            let white_cap = self.board.white_captures as f32 / 5.0;
            ui.add(
                egui::ProgressBar::new(white_cap)
                    .text(format!("{}/5 pairs", self.board.white_captures)),
            );
        });
    }

    fn draw_ai_timer(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("AI Timer").strong());
        // Live elapsed time while a search runs, otherwise the last result.
        let current = self.worker.current_search();
        let timer_ms = match current {
            Some((_, elapsed)) => elapsed.as_millis() as u64,
            None => self.ai_timer_ms,
        };
        let timer_color = if timer_ms > 500 {
            egui::Color32::from_rgb(255, 60, 60)
        } else if timer_ms > 300 {
            egui::Color32::from_rgb(255, 180, 0)
        } else {
            egui::Color32::from_rgb(0, 200, 80)
        };
        ui.horizontal(|ui| {
            ui.colored_label(
                timer_color,
                egui::RichText::new(format!("{} ms", timer_ms))
                    .size(18.0)
                    .strong(),
            );
            match current {
                Some((AiSlot::Suggestion, _)) => {
                    ui.spinner();
                    ui.label("Suggesting…");
                }
                Some(_) => {
                    ui.spinner();
                    ui.label("Thinking…");
                }
                // AI to move but its search has not started yet (e.g. waiting
                // for the AI instance to come back from a stale search).
                None if self.should_ai_play() => {
                    ui.spinner();
                    ui.label("Thinking…");
                }
                None => {}
            }
        });
        ui.label(format!(
            "Depth: {} | Nodes: {}",
            self.ai_depth_reached, self.ai_nodes
        ));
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
        ui.label(format!(
            "Black: {} open-3, {} open-4",
            black_threats.0, black_threats.1
        ));
        ui.label(format!(
            "White: {} open-3, {} open-4",
            white_threats.0, white_threats.1
        ));

        // Suggested move
        if let Some((sx, sy)) = self.suggested_move {
            let col_char = {
                let c = if sx >= 8 { sx + 1 } else { sx };
                (b'A' + c as u8) as char
            };
            ui.label(format!("Suggestion: {}{}", col_char, BOARD_SIZE - sy));
        }
    }

    fn draw_advantage_curve(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Advantage").strong());

        let history = &self.score_history;
        let n = history.len();

        let (resp, painter) = ui.allocate_painter(
            egui::Vec2::new(ui.available_width(), 60.0),
            egui::Sense::hover(),
        );
        let rect = resp.rect;

        // Background
        painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(20, 20, 20));

        // Zero line
        let mid_y = rect.center().y;
        painter.line_segment(
            [
                egui::pos2(rect.left(), mid_y),
                egui::pos2(rect.right(), mid_y),
            ],
            egui::Stroke::new(1.0_f32, egui::Color32::from_gray(60)),
        );

        if n < 2 {
            ui.label("Waiting for moves…");
            return;
        }

        // Clamp to ±500_000 for display, treat ±MAX as ±1
        let clamp = 500_000.0_f32;
        let to_display = |v: i32| -> f32 {
            if v >= i32::MAX / 2 {
                1.0
            } else if v <= i32::MIN / 2 {
                -1.0
            } else {
                (v as f32).clamp(-clamp, clamp) / clamp
            }
        };

        // Draw filled area under curve
        let x_step = rect.width() / (n - 1) as f32;
        let points: Vec<egui::Pos2> = history
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = rect.left() + i as f32 * x_step;
                let y = mid_y - to_display(v) * (rect.height() / 2.0 - 4.0);
                egui::pos2(x, y)
            })
            .collect();

        // Fill polygon: curve + bottom/top border back to start
        for i in 0..points.len().saturating_sub(1) {
            let p0 = points[i];
            let p1 = points[i + 1];
            let (fill_color, base_y) = if (p0.y + p1.y) / 2.0 < mid_y {
                // Black advantage (above center)
                (
                    egui::Color32::from_rgba_premultiplied(30, 30, 30, 180),
                    mid_y,
                )
            } else {
                // White advantage (below center)
                (
                    egui::Color32::from_rgba_premultiplied(200, 200, 200, 80),
                    mid_y,
                )
            };
            let quad = vec![p0, p1, egui::pos2(p1.x, base_y), egui::pos2(p0.x, base_y)];
            painter.add(egui::Shape::convex_polygon(
                quad,
                fill_color,
                egui::Stroke::NONE,
            ));
        }

        // Draw curve line
        let stroke_color = egui::Color32::from_rgb(100, 180, 255);
        for i in 0..points.len().saturating_sub(1) {
            painter.line_segment(
                [points[i], points[i + 1]],
                egui::Stroke::new(1.5_f32, stroke_color),
            );
        }

        // Labels
        painter.text(
            egui::pos2(rect.left() + 3.0, rect.top() + 2.0),
            egui::Align2::LEFT_TOP,
            "Black",
            egui::FontId::proportional(9.0),
            egui::Color32::from_gray(160),
        );
        painter.text(
            egui::pos2(rect.left() + 3.0, rect.bottom() - 2.0),
            egui::Align2::LEFT_BOTTOM,
            "White",
            egui::FontId::proportional(9.0),
            egui::Color32::from_gray(160),
        );
    }

    fn draw_timer_sparkline(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("AI Time / move").strong());

        let history = &self.timer_history;
        let n = history.len();

        let (resp, painter) = ui.allocate_painter(
            egui::Vec2::new(ui.available_width(), 40.0),
            egui::Sense::hover(),
        );
        let rect = resp.rect;

        painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(20, 20, 20));

        // 500 ms limit line
        let limit_ms = 500.0_f32;
        let max_ms = history
            .iter()
            .copied()
            .max()
            .unwrap_or(1)
            .max(limit_ms as u64) as f32;
        let limit_y = rect.bottom() - (limit_ms / max_ms) * rect.height();
        painter.line_segment(
            [
                egui::pos2(rect.left(), limit_y),
                egui::pos2(rect.right(), limit_y),
            ],
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(180, 40, 40)),
        );
        painter.text(
            egui::pos2(rect.right() - 2.0, limit_y - 1.0),
            egui::Align2::RIGHT_BOTTOM,
            "500ms",
            egui::FontId::proportional(8.0),
            egui::Color32::from_rgb(200, 80, 80),
        );

        if n < 2 {
            return;
        }

        let x_step = rect.width() / (n - 1) as f32;
        let to_y = |ms: u64| -> f32 { rect.bottom() - (ms as f32 / max_ms) * rect.height() };

        let points: Vec<egui::Pos2> = history
            .iter()
            .enumerate()
            .map(|(i, &ms)| egui::pos2(rect.left() + i as f32 * x_step, to_y(ms)))
            .collect();

        // Fill
        let mut fill_poly = points.clone();
        fill_poly.push(egui::pos2(rect.right(), rect.bottom()));
        fill_poly.push(egui::pos2(rect.left(), rect.bottom()));
        painter.add(egui::Shape::convex_polygon(
            fill_poly,
            egui::Color32::from_rgba_premultiplied(80, 140, 255, 60),
            egui::Stroke::NONE,
        ));

        for i in 0..points.len().saturating_sub(1) {
            let color = if history[i] > 500 {
                egui::Color32::from_rgb(255, 80, 80)
            } else {
                egui::Color32::from_rgb(80, 180, 255)
            };
            painter.line_segment(
                [points[i], points[i + 1]],
                egui::Stroke::new(1.5_f32, color),
            );
        }
    }

    fn draw_mode_selector(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Game Mode").strong());
        let current_mode_text = match self.mode {
            GameMode::HumanVsAI {
                ai_color: Cell::White,
            } => "Human vs AI (AI=White)",
            GameMode::HumanVsAI {
                ai_color: Cell::Black,
            } => "Human vs AI (AI=Black)",
            GameMode::HumanVsAI { .. } => "Human vs AI",
            GameMode::HumanVsHuman => "Human vs Human",
            GameMode::AIVsAI => "AI vs AI",
        };
        ui.label(format!("Current: {}", current_mode_text));
        ui.add_space(4.0);

        if ui.button("Human vs AI (AI = White)").clicked() {
            self.mode = GameMode::HumanVsAI {
                ai_color: Cell::White,
            };
            self.reset();
        }
        if ui.button("Human vs AI (AI = Black)").clicked() {
            self.mode = GameMode::HumanVsAI {
                ai_color: Cell::Black,
            };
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
