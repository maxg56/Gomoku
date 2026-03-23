use eframe::egui;
use std::time::Instant;

use crate::board::*;
use crate::rules::*;
use crate::ai::MinimaxAI;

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
    game_over: bool,
    winner: Victory,
    ai_thinking: bool,
    ai_timer_ms: u64,
    ai_depth_reached: i32,
    ai_nodes: u64,
    status_message: String,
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
            game_over: false,
            winner: Victory::None,
            ai_thinking: false,
            ai_timer_ms: 0,
            ai_depth_reached: 0,
            ai_nodes: 0,
            status_message: String::from("Black's turn"),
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
            return;
        }

        // Update status
        self.status_message = match self.board.turn {
            Cell::Black => String::from("Black's turn"),
            Cell::White => String::from("White's turn"),
            _ => String::new(),
        };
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

        // Current player
        let turn_text = match self.board.turn {
            Cell::Black => "⚫ Black's turn",
            Cell::White => "⚪ White's turn",
            _ => "",
        };
        if self.game_over {
            ui.colored_label(egui::Color32::from_rgb(255, 200, 0), &self.status_message);
        } else {
            ui.label(turn_text);
        }

        ui.separator();

        // Captures
        ui.label(format!("⚫ Black captures: {} pairs", self.board.black_captures));
        ui.label(format!("⚪ White captures: {} pairs", self.board.white_captures));

        ui.separator();

        // AI timer (mandatory requirement)
        ui.heading("AI Info");
        ui.label(format!("Computation time: {} ms", self.ai_timer_ms));
        ui.label(format!("Search depth: {}", self.ai_depth_reached));
        ui.label(format!("Nodes evaluated: {}", self.ai_nodes));
        ui.label(format!("Move count: {}", self.board.move_count));

        ui.separator();

        // Game mode selection
        ui.heading("Game Mode");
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

        if ui.button("🔄 New Game").clicked() {
            self.reset();
        }

        ui.separator();

        // Status
        if !self.status_message.is_empty() {
            ui.label(&self.status_message);
        }
    }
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
            .min_width(200.0)
            .show(ctx, |ui| {
                self.draw_sidebar(ui);
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.draw_board(ui);
        });
    }
}
