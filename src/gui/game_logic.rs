use std::time::Instant;

use crate::ai::heuristic;
use crate::board::*;
use crate::rules::*;

use super::{GameMode, GomokuApp};

impl GomokuApp {
    pub(super) fn update_heuristic_scores(&mut self) {
        self.heuristic_score_black = heuristic::evaluate_position(&self.board, Cell::Black);
        self.heuristic_score_white = heuristic::evaluate_position(&self.board, Cell::White);
    }

    pub(super) fn compute_suggestion(&mut self) {
        if self.game_over || self.board.move_count == 0 {
            self.suggested_move = None;
            return;
        }
        let (x, y) = self.suggestion_ai.get_best_move(&self.board);
        self.suggested_move = Some((x, y));
    }

    pub(super) fn play_move(&mut self, x: usize, y: usize) {
        if self.game_over {
            return;
        }

        let player = self.board.turn;

        if !is_valid_move(&self.board, x, y, player) {
            self.status_message = format!("Invalid move at ({}, {})", x, y);
            return;
        }

        self.board.make_move(x, y, player);

        self.update_heuristic_scores();
        self.score_history
            .push(self.heuristic_score_black - self.heuristic_score_white);
        self.timer_history.push(self.ai_timer_ms);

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

        self.status_message = match self.board.turn {
            Cell::Black => String::from("Black's turn"),
            Cell::White => String::from("White's turn"),
            _ => String::new(),
        };

        if self.mode == GameMode::HumanVsHuman {
            self.compute_suggestion();
        }
    }

    pub(super) fn play_ai_move(&mut self) {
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

    pub(super) fn play_ai_vs_ai_move(&mut self) {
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
        let current_ai = if self.board.turn == Cell::Black {
            &self.ai_black
        } else {
            &self.ai_white
        };
        self.ai_depth_reached = current_ai.reached_depth;
        self.ai_nodes = current_ai.last_nodes;

        self.play_move(x, y);
    }

    pub(super) fn should_ai_play(&self) -> bool {
        if self.game_over {
            return false;
        }
        match self.mode {
            GameMode::HumanVsAI { ai_color } => self.board.turn == ai_color,
            GameMode::AIVsAI => true,
            GameMode::HumanVsHuman => false,
        }
    }
}
