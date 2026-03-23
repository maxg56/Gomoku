use eframe::egui;
use std::time::Instant;

use crate::board::*;
use crate::rules::*;
use crate::ai::MinimaxAI;
use crate::ai::heuristic;

/// Game mode
#[derive(Clone, Copy, PartialEq)]
pub enum GameMode {
    HumanVsHuman,
    HumanVsAI { ai_color: Cell },
    AIVsAI,
}

/// Main application state
pub struct GomokuApp {
    board: Board,
    mode: GameMode,
    ai: MinimaxAI,
    ai_black: MinimaxAI,
    ai_white: MinimaxAI,
    suggestion_ai: MinimaxAI,
    game_over: bool,
    winner: Victory,
    ai_thinking: bool,
    ai_timer_ms: u64,
    ai_depth_reached: i32,
    ai_nodes: u64,
    status_message: String,
    debug_mode: bool,
    heuristic_score_black: i32,
    heuristic_score_white: i32,
    suggested_move: Option<(usize, usize)>,
}

impl GomokuApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        GomokuApp {
            board: Board::new(),
            mode: GameMode::HumanVsAI {
                ai_color: Cell::White,
            },
            ai: MinimaxAI::new(15, 450),
            ai_black: MinimaxAI::new(15, 450),
            ai_white: MinimaxAI::new(15, 450),
            suggestion_ai: MinimaxAI::new(8, 200),
            game_over: false,
            winner: Victory::None,
            ai_thinking: false,
            ai_timer_ms: 0,
            ai_depth_reached: 0,
            ai_nodes: 0,
            status_message: String::from("Black's turn"),
            debug_mode: false,
            heuristic_score_black: 0,
            heuristic_score_white: 0,
            suggested_move: None,
        }
    }

    fn reset(&mut self) {
        self.board = Board::new();
        self.game_over = false;
        self.winner = Victory::None;
        self.ai_thinking = false;
        self.ai_timer_ms = 0;
        self.ai_depth_reached = 0;
        self.ai_nodes = 0;
        self.status_message = String::from("Black's turn");
        self.heuristic_score_black = 0;
        self.heuristic_score_white = 0;
        self.suggested_move = None;
    }

    fn update_heuristic_scores(&mut self) {
        self.heuristic_score_black = heuristic::evaluate_position(&self.board, Cell::Black);
        self.heuristic_score_white = heuristic::evaluate_position(&self.board, Cell::White);
    }

    fn compute_suggestion(&mut self) {
        if self.game_over || self.board.move_count == 0 {
            self.suggested_move = None;
            return;
        }
        let (x, y) = self.suggestion_ai.get_best_move(&self.board);
        self.suggested_move = Some((x, y));
    }

    fn play_move(&mut self, x: usize, y: usize) {
        if self.game_over {
            return;
        }

        let player = self.board.turn;

        if !is_valid_move(&self.board, x, y, player) {
            self.status_message = format!("Invalid move at ({}, {})", x, y);
            return;
        }

        self.board.make_move(x, y, player);

        // Update heuristic scores
        self.update_heuristic_scores();

        // Check victory
        let v = check_victory(&self.board);
        if v != Victory::None {
            self.game_over = true;
            self.winner = v;
            self.status_message = match v {
                Victory::Win(Cell::Black) => String::from("Black wins!"),
                Victory::Win(Cell::White) => String::from("White wins!"),
                _ => String::new(),
            };
            self.suggested_move = None;
            return;
        }

        // Update status
        self.status_message = match self.board.turn {
            Cell::Black => String::from("Black's turn"),
            Cell::White => String::from("White's turn"),
            _ => String::new(),
        };

        // Compute move suggestion for Human vs Human
        if self.mode == GameMode::HumanVsHuman {
            self.compute_suggestion();
        }
    }

    fn play_ai_move(&mut self) {
        if self.game_over {
            return;
        }

        let start = Instant::now();
        let (x, y) = self.ai.get_best_move(&self.board);
        self.ai_timer_ms = start.elapsed().as_millis() as u64;
        self.ai_depth_reached = self.ai.reached_depth;
        self.ai_nodes = self.ai.last_nodes;

        self.play_move(x, y);
    }

    fn play_ai_vs_ai_move(&mut self) {
        if self.game_over {
            return;
        }

        let start = Instant::now();
        let (x, y) = if self.board.turn == Cell::Black {
            self.ai_black.get_best_move(&self.board)
        } else {
            self.ai_white.get_best_move(&self.board)
        };
        self.ai_timer_ms = start.elapsed().as_millis() as u64;
        self.ai_depth_reached = if self.board.turn == Cell::Black {
            self.ai_black.reached_depth
        } else {
            self.ai_white.reached_depth
        };
        self.ai_nodes = if self.board.turn == Cell::Black {
            self.ai_black.last_nodes
        } else {
            self.ai_white.last_nodes
        };

        self.play_move(x, y);
    }

    fn should_ai_play(&self) -> bool {
        if self.game_over {
            return false;
        }
        match self.mode {
            GameMode::HumanVsAI { ai_color } => self.board.turn == ai_color,
            GameMode::AIVsAI => true,
            GameMode::HumanVsHuman => false,
        }
    }

    fn draw_board(&mut self, ui: &mut egui::Ui) {
        let board_size = 600.0;
        let padding = 30.0;
        let cell_size = (board_size - 2.0 * padding) / (BOARD_SIZE as f32 - 1.0);

        let (response, painter) = ui.allocate_painter(
            egui::Vec2::new(board_size, board_size),
            egui::Sense::click(),
        );
        let rect = response.rect;

        // Background
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(193, 154, 107));

        // Coordinate labels
        let label_color = egui::Color32::from_rgb(80, 40, 0);
        let font = egui::FontId::proportional(10.0);
        for i in 0..BOARD_SIZE {
            // Column labels (A-S, skipping I)
            let col_char = {
                let c = if i >= 8 { i + 1 } else { i };
                (b'A' + c as u8) as char
            };
            let col_x = rect.min.x + padding + i as f32 * cell_size;
            painter.text(
                egui::Pos2::new(col_x, rect.min.y + padding - 15.0),
                egui::Align2::CENTER_CENTER,
                col_char.to_string(),
                font.clone(),
                label_color,
            );

            // Row labels (19 down to 1)
            let row_y = rect.min.y + padding + i as f32 * cell_size;
            painter.text(
                egui::Pos2::new(rect.min.x + padding - 18.0, row_y),
                egui::Align2::CENTER_CENTER,
                (BOARD_SIZE - i).to_string(),
                font.clone(),
                label_color,
            );
        }

        // Grid lines
        let line_color = egui::Color32::from_rgb(51, 25, 0);
        for i in 0..BOARD_SIZE {
            let pos = rect.min.x + padding + i as f32 * cell_size;
            // Vertical
            painter.line_segment(
                [
                    egui::Pos2::new(pos, rect.min.y + padding),
                    egui::Pos2::new(pos, rect.min.y + board_size - padding),
                ],
                egui::Stroke::new(1.0, line_color),
            );
            // Horizontal
            painter.line_segment(
                [
                    egui::Pos2::new(rect.min.x + padding, rect.min.y + padding + i as f32 * cell_size),
                    egui::Pos2::new(rect.min.x + board_size - padding, rect.min.y + padding + i as f32 * cell_size),
                ],
                egui::Stroke::new(1.0, line_color),
            );
        }

        // Star points (hoshi)
        let star_points = [(3, 3), (3, 9), (3, 15), (9, 3), (9, 9), (9, 15), (15, 3), (15, 9), (15, 15)];
        for &(sx, sy) in &star_points {
            let cx = rect.min.x + padding + sx as f32 * cell_size;
            let cy = rect.min.y + padding + sy as f32 * cell_size;
            painter.circle_filled(egui::Pos2::new(cx, cy), 3.0, line_color);
        }

        // Draw suggestion marker (semi-transparent) for Human vs Human
        if let Some((sx, sy)) = self.suggested_move {
            if self.mode == GameMode::HumanVsHuman && !self.game_over {
                let cx = rect.min.x + padding + sx as f32 * cell_size;
                let cy = rect.min.y + padding + sy as f32 * cell_size;
                let suggest_color = match self.board.turn {
                    Cell::Black => egui::Color32::from_rgba_premultiplied(20, 20, 20, 80),
                    Cell::White => egui::Color32::from_rgba_premultiplied(200, 200, 200, 80),
                    _ => egui::Color32::TRANSPARENT,
                };
                painter.circle_filled(
                    egui::Pos2::new(cx, cy),
                    cell_size * 0.35,
                    suggest_color,
                );
                // Small "?" label
                painter.text(
                    egui::Pos2::new(cx, cy),
                    egui::Align2::CENTER_CENTER,
                    "?",
                    egui::FontId::proportional(12.0),
                    egui::Color32::from_rgb(0, 120, 255),
                );
            }
        }

        // Stones
        let stone_radius = cell_size * 0.42;
        for y in 0..BOARD_SIZE {
            for x in 0..BOARD_SIZE {
                let cell = self.board.cells[y][x];
                if cell == Cell::Empty {
                    continue;
                }
                let cx = rect.min.x + padding + x as f32 * cell_size;
                let cy = rect.min.y + padding + y as f32 * cell_size;

                let (fill, stroke_color) = match cell {
                    Cell::Black => (egui::Color32::from_rgb(20, 20, 20), egui::Color32::from_rgb(0, 0, 0)),
                    Cell::White => (egui::Color32::from_rgb(240, 240, 240), egui::Color32::from_rgb(180, 180, 180)),
                    _ => continue,
                };

                painter.circle(
                    egui::Pos2::new(cx, cy),
                    stone_radius,
                    fill,
                    egui::Stroke::new(1.5, stroke_color),
                );

                // Last move highlight
                if self.board.last_move == Some((x, y)) {
                    let highlight = match cell {
                        Cell::Black => egui::Color32::from_rgb(255, 80, 80),
                        Cell::White => egui::Color32::from_rgb(255, 0, 0),
                        _ => egui::Color32::RED,
                    };
                    painter.circle_filled(egui::Pos2::new(cx, cy), 4.0, highlight);
                }
            }
        }

        // Handle mouse click
        if response.clicked() && !self.game_over && !self.should_ai_play() {
            if let Some(pointer) = response.interact_pointer_pos() {
                let fx = (pointer.x - rect.min.x - padding + cell_size / 2.0) / cell_size;
                let fy = (pointer.y - rect.min.y - padding + cell_size / 2.0) / cell_size;
                let bx = fx.floor() as i32;
                let by = fy.floor() as i32;

                if bx >= 0 && bx < BOARD_SIZE as i32 && by >= 0 && by < BOARD_SIZE as i32 {
                    let bx = bx as usize;
                    let by = by as usize;
                    if self.board.cells[by][bx] == Cell::Empty {
                        self.play_move(bx, by);
                    }
                }
            }
        }
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.heading("Gomoku");
        ui.separator();

        // Current player indicator
        let turn_text = match self.board.turn {
            Cell::Black => "Black's turn",
            Cell::White => "White's turn",
            _ => "",
        };
        if self.game_over {
            let winner_text = egui::RichText::new(&self.status_message)
                .color(egui::Color32::from_rgb(255, 200, 0))
                .strong()
                .size(16.0);
            ui.label(winner_text);
        } else {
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

        ui.separator();

        // Captures with progress bars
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

        ui.separator();

        // AI computation timer (mandatory - always visible)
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

        ui.separator();

        // Debug mode toggle
        ui.checkbox(&mut self.debug_mode, "Debug mode");

        if self.debug_mode {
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

            // Detected threats
            ui.label(egui::RichText::new("Threats").strong());
            let black_threats = count_threats(&self.board, Cell::Black);
            let white_threats = count_threats(&self.board, Cell::White);
            ui.label(format!("Black: {} open-3, {} open-4", black_threats.0, black_threats.1));
            ui.label(format!("White: {} open-3, {} open-4", white_threats.0, white_threats.1));

            // Suggested move info
            if let Some((sx, sy)) = self.suggested_move {
                let col_char = {
                    let c = if sx >= 8 { sx + 1 } else { sx };
                    (b'A' + c as u8) as char
                };
                ui.label(format!("Suggestion: {}{}", col_char, BOARD_SIZE - sy));
            }
        }

        ui.separator();

        // Game mode selection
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

        ui.separator();

        if ui.button("New Game").clicked() {
            self.reset();
        }

        ui.separator();

        // Status message
        if !self.status_message.is_empty() {
            ui.label(&self.status_message);
        }
    }
}

/// Count threats (open-3s, open-4s) for a player
fn count_threats(board: &Board, player: Cell) -> (i32, i32) {
    let mut open_threes = 0;
    let mut open_fours = 0;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] == player {
                for &(dx, dy) in &DIRECTIONS {
                    let consecutive = board.count_consecutive(x as i32, y as i32, dx, dy, player);
                    if consecutive == 3 {
                        // Check if both ends are open
                        let before_x = x as i32 - dx;
                        let before_y = y as i32 - dy;
                        let after_x = x as i32 + 3 * dx;
                        let after_y = y as i32 + 3 * dy;
                        let before_open = Board::in_bounds(before_x, before_y)
                            && board.cells[before_y as usize][before_x as usize] == Cell::Empty;
                        let after_open = Board::in_bounds(after_x, after_y)
                            && board.cells[after_y as usize][after_x as usize] == Cell::Empty;
                        if before_open && after_open {
                            open_threes += 1;
                        }
                    } else if consecutive == 4 {
                        let before_x = x as i32 - dx;
                        let before_y = y as i32 - dy;
                        let after_x = x as i32 + 4 * dx;
                        let after_y = y as i32 + 4 * dy;
                        let before_open = Board::in_bounds(before_x, before_y)
                            && board.cells[before_y as usize][before_x as usize] == Cell::Empty;
                        let after_open = Board::in_bounds(after_x, after_y)
                            && board.cells[after_y as usize][after_x as usize] == Cell::Empty;
                        if before_open || after_open {
                            open_fours += 1;
                        }
                    }
                }
            }
        }
    }

    // Each line counted from one direction only (positive dx/dy start)
    (open_threes, open_fours)
}

impl eframe::App for GomokuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Trigger AI move if needed
        if self.should_ai_play() && !self.ai_thinking {
            self.ai_thinking = true;
            match self.mode {
                GameMode::AIVsAI => self.play_ai_vs_ai_move(),
                GameMode::HumanVsAI { .. } => self.play_ai_move(),
                _ => {}
            }
            self.ai_thinking = false;

            // Request repaint for AI vs AI continuous play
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
