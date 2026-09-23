use eframe::egui;

use crate::ai::heuristic;
use crate::ai::minimax::{WIN_SCORE, WIN_THRESHOLD};
use crate::board::*;

use super::ai_worker::AiSlot;
use super::demos;
use super::game::Action;
use super::opening::{OpeningRule, Phase, SwapChoice};
use super::{
    GameMode, GomokuApp, MANDATORY_LIMIT_MS, MAX_DEPTH_LIMIT, MAX_TIME_LIMIT_MS, MIN_TIME_LIMIT_MS,
};

/// Number of recent AI moves listed in the spectator panel.
const SPECTATOR_ROWS: usize = 8;

/// Board coordinate in the usual `A1`–`T19` notation (no `I`).
pub(super) fn coord_name(x: usize, y: usize) -> String {
    let c = if x >= 8 { x + 1 } else { x };
    format!("{}{}", (b'A' + c as u8) as char, BOARD_SIZE - y)
}

/// Search score, with forced wins/losses shown as such, with their distance
/// in plies from the position searched (`WIN_SCORE - ply`, issue #53).
fn fmt_score(score: i32) -> String {
    let plies = |n: i32| format!("{n} {}", if n == 1 { "ply" } else { "plies" });
    if score >= WIN_THRESHOLD {
        format!("win ({})", plies(WIN_SCORE.saturating_sub(score)))
    } else if score <= -WIN_THRESHOLD {
        format!("loss ({})", plies(WIN_SCORE.saturating_add(score)))
    } else {
        score.to_string()
    }
}

impl GomokuApp {
    pub(super) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.heading("Gomoku");
        ui.separator();

        self.draw_turn_indicator(ui);
        self.draw_opening_panel(ui);
        self.draw_active_demo(ui);
        ui.separator();
        self.draw_captures(ui);
        ui.separator();
        self.draw_ai_timer(ui);
        ui.separator();
        self.draw_history_controls(ui);
        ui.separator();
        if self.mode == GameMode::AIVsAI {
            self.draw_spectator_panel(ui);
            ui.separator();
        }
        self.draw_advantage_curve(ui);
        ui.separator();
        self.draw_timer_sparkline(ui);
        ui.separator();
        self.draw_difficulty(ui);
        ui.separator();
        self.draw_debug_panel(ui);
        ui.separator();
        self.draw_mode_selector(ui);
        ui.separator();
        self.draw_opening_selector(ui);
        ui.separator();

        if ui.button("New Game").clicked() {
            self.reset();
        }

        ui.separator();
        self.draw_demo_positions(ui);
        ui.separator();
        self.draw_save_load(ui);
        ui.separator();

        if !self.status_message.is_empty() {
            ui.label(&self.status_message);
        }
    }

    fn draw_turn_indicator(&self, ui: &mut egui::Ui) {
        if self.game.is_over() {
            let winner_text = egui::RichText::new(&self.status_message)
                .color(egui::Color32::from_rgb(255, 200, 0))
                .strong()
                .size(16.0);
            ui.label(winner_text);
        } else {
            let turn_text = match self.game.board.turn {
                Cell::Black => "Black's turn",
                Cell::White => "White's turn",
                _ => "",
            };
            let stone_color = match self.game.board.turn {
                Cell::Black => egui::Color32::from_rgb(20, 20, 20),
                Cell::White => egui::Color32::from_rgb(220, 220, 220),
                _ => egui::Color32::GRAY,
            };
            ui.horizontal(|ui| {
                let (resp, painter) =
                    ui.allocate_painter(egui::Vec2::new(16.0, 16.0), egui::Sense::hover());
                painter.circle_filled(resp.rect.center(), 7.0, stone_color);
                if self.game.board.turn == Cell::White {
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
            let black_cap = self.game.board.black_captures as f32 / 5.0;
            ui.add(
                egui::ProgressBar::new(black_cap)
                    .text(format!("{}/5 pairs", self.game.board.black_captures)),
            );
        });
        ui.horizontal(|ui| {
            ui.label("White:");
            let white_cap = self.game.board.white_captures as f32 / 5.0;
            ui.add(
                egui::ProgressBar::new(white_cap)
                    .text(format!("{}/5 pairs", self.game.board.white_captures)),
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
                None if self.should_ai_play() && !self.spectator_gate() => {
                    ui.label(if self.spectator.paused {
                        "Paused"
                    } else {
                        "Waiting…"
                    });
                }
                None if self.should_ai_play() => {
                    ui.spinner();
                    ui.label("Thinking…");
                }
                None => {}
            }
        });
        ui.label(format!(
            "Depth: {} | Nodes: {} | Eval: {}",
            self.ai_depth_reached,
            self.ai_nodes,
            fmt_score(self.ai_score)
        ));
        ui.label(format!("Move #{}", self.game.board.move_count));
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
        for (name, player) in [("Black", Cell::Black), ("White", Cell::White)] {
            let t = heuristic::count_threats(&self.game.board, player);
            ui.label(format!(
                "{}: {} open-3, {} open-4, {} closed-4",
                name, t.threes_open, t.fours_open, t.fours_closed
            ));
        }

        // Suggested move
        if let Some((sx, sy)) = self.suggested_move {
            ui.label(format!("Suggestion: {}", coord_name(sx, sy)));
        }
    }

    /// Opening status (swap phases) and colour-choice buttons.
    fn draw_opening_panel(&mut self, ui: &mut egui::Ui) {
        if self.game.is_over() {
            return;
        }
        let actor = self.game.actor();
        let who = self.side_label(actor);
        match self.game.opening.phase {
            Phase::Placing { remaining, .. } => {
                let color = if self.game.board.turn == Cell::Black {
                    "Black"
                } else {
                    "White"
                };
                ui.label(format!(
                    "{} opening: {} places a {} stone ({} left)",
                    self.game.rule().name(),
                    who,
                    color,
                    remaining
                ));
            }
            Phase::Choosing {
                allow_place_two, ..
            } => {
                ui.label(
                    egui::RichText::new(format!("{} chooses a colour", who))
                        .strong()
                        .color(egui::Color32::from_rgb(255, 200, 0)),
                );
                if self.mode.side_is_ai(actor) {
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Play Black").clicked() {
                        self.choose(SwapChoice::TakeBlack);
                    }
                    if ui.button("Play White").clicked() {
                        self.choose(SwapChoice::TakeWhite);
                    }
                    if allow_place_two && ui.button("Place 2 more").clicked() {
                        self.choose(SwapChoice::PlaceTwo);
                    }
                });
            }
            Phase::Done => {
                if matches!(self.game.rule(), OpeningRule::Swap | OpeningRule::Swap2) {
                    let first = self.game.opening.black_side;
                    ui.label(format!(
                        "Black: {} | White: {}",
                        self.side_label(first),
                        self.side_label(first.other())
                    ));
                } else if self.game.rule() == OpeningRule::Pro && self.game.board.move_count == 2 {
                    ui.label("Pro: Black's 2nd stone must be outside the red 5×5 square");
                }
            }
        }
    }

    fn draw_history_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.game.can_undo(), egui::Button::new("⟲ Undo"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(self.game.can_redo(), egui::Button::new("⟳ Redo"))
                .on_hover_text("Ctrl+Y / Ctrl+Shift+Z")
                .clicked()
            {
                self.redo();
            }
            ui.label(format!("{} actions", self.game.entries().len()));
        });
    }

    /// AI vs AI: pause / step / speed and the recent search results.
    fn draw_spectator_panel(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Spectator").strong());
        ui.horizontal(|ui| {
            let label = if self.spectator.paused {
                "▶ Resume"
            } else {
                "⏸ Pause"
            };
            if ui.button(label).clicked() {
                self.spectator.paused = !self.spectator.paused;
            }
            if ui
                .add_enabled(self.spectator.paused, egui::Button::new("Step"))
                .clicked()
            {
                self.spectator.step = true;
            }
        });
        ui.add(
            egui::Slider::new(&mut self.spectator.delay_ms, 0..=3000)
                .text("delay (ms)")
                .step_by(50.0),
        );

        ui.label("Recent AI moves (move, eval, depth, time):");
        let rows: Vec<String> = self
            .game
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match (e.action, e.info.search) {
                (Action::Move { x, y }, Some(s)) => Some(format!(
                    "{:>3}. {:<4} {:>8}  d{:<2} {:>4} ms",
                    i + 1,
                    coord_name(x, y),
                    fmt_score(s.score),
                    s.depth,
                    e.info.ai_ms
                )),
                _ => None,
            })
            .rev()
            .take(SPECTATOR_ROWS)
            .collect();
        for row in rows {
            ui.monospace(row);
        }
        ui.weak("Per-root-move scores are not exposed by the search yet.");
    }

    fn draw_difficulty(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Difficulty").strong());
        ui.add(
            egui::Slider::new(&mut self.settings.max_depth, 1..=MAX_DEPTH_LIMIT).text("max depth"),
        );
        let max_ms = if self.settings.allow_over_limit {
            MAX_TIME_LIMIT_MS
        } else {
            MANDATORY_LIMIT_MS
        };
        ui.add(
            egui::Slider::new(&mut self.settings.time_limit_ms, MIN_TIME_LIMIT_MS..=max_ms)
                .text("time (ms)")
                .step_by(10.0),
        );
        if ui
            .checkbox(
                &mut self.settings.allow_over_limit,
                format!("Allow > {} ms", MANDATORY_LIMIT_MS),
            )
            .changed()
            && !self.settings.allow_over_limit
        {
            self.settings.time_limit_ms = self.settings.time_limit_ms.min(MANDATORY_LIMIT_MS);
        }
        if self.settings.allow_over_limit && self.settings.time_limit_ms > MANDATORY_LIMIT_MS {
            ui.colored_label(
                egui::Color32::from_rgb(255, 80, 80),
                "Above the mandatory 500 ms limit!",
            );
        } else {
            ui.weak("Limited to 500 ms (mandatory average). Applies from the next AI move.");
        }
    }

    fn draw_opening_selector(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Opening rule").strong());
        let mut rule = self.rule;
        egui::ComboBox::from_id_salt("opening_rule")
            .selected_text(rule.name())
            .show_ui(ui, |ui| {
                for r in OpeningRule::ALL {
                    ui.selectable_value(&mut rule, r, r.name());
                }
            });
        // Changing the rule starts a new game.
        self.set_rule(rule);
    }

    /// Name and instructions of the loaded demo position.
    fn draw_active_demo(&self, ui: &mut egui::Ui) {
        let Some(demo) = self.active_demo() else {
            return;
        };
        ui.group(|ui| {
            ui.label(egui::RichText::new(format!("Demo: {}", demo.name)).strong());
            ui.label(&demo.description);
        });
    }

    /// One button per demo position (description on hover): one click loads it.
    fn draw_demo_positions(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        egui::CollapsingHeader::new(egui::RichText::new("Demo positions").strong())
            .default_open(true)
            .show(ui, |ui| {
                for (i, demo) in demos::demos().iter().enumerate() {
                    if ui
                        .selectable_label(self.demo == Some(i), &demo.name)
                        .on_hover_text(format!(
                            "{}\n(positions/{}.json)",
                            demo.description, demo.id
                        ))
                        .clicked()
                    {
                        clicked = Some(i);
                    }
                }
                ui.weak("Edge stones are neutral filler moves.");
            });
        if let Some(i) = clicked {
            self.load_demo(i);
        }
    }

    fn draw_save_load(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Save / Load (JSON)").strong());
        ui.add(egui::TextEdit::singleline(&mut self.save_path).hint_text("file path"));
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                self.save_game();
            }
            if ui.button("Load").clicked() {
                self.load_game();
            }
        });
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

        // Clamp to ±500_000 for display, forced wins/losses are ±1
        let clamp = 500_000.0_f32;
        let to_display = |v: i32| -> f32 {
            if v >= WIN_THRESHOLD {
                1.0
            } else if v <= -WIN_THRESHOLD {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_scores_show_their_distance() {
        assert_eq!(fmt_score(WIN_SCORE - 1), "win (1 ply)");
        assert_eq!(fmt_score(WIN_SCORE - 5), "win (5 plies)");
        assert_eq!(fmt_score(-(WIN_SCORE - 4)), "loss (4 plies)");
        assert_eq!(fmt_score(1_000_000), "1000000");
        assert_eq!(fmt_score(-60_000), "-60000");
    }
}
