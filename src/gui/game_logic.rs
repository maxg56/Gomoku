use crate::ai::heuristic;
use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;

use super::ai_worker::{AiEvent, AiSlot};
use super::{new_ai, GameMode, GomokuApp};

impl GomokuApp {
    pub(super) fn update_heuristic_scores(&mut self) {
        self.heuristic_score_black = heuristic::evaluate_position(&self.board, Cell::Black);
        self.heuristic_score_white = heuristic::evaluate_position(&self.board, Cell::White);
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
        // The position changed: any running search (e.g. a hotseat
        // suggestion) now refers to an outdated board.
        self.worker.invalidate();
        self.suggested_move = None;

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
            return;
        }

        self.status_message = match self.board.turn {
            Cell::Black => String::from("Black's turn"),
            Cell::White => String::from("White's turn"),
            _ => String::new(),
        };
    }

    fn ai_slot_mut(&mut self, slot: AiSlot) -> &mut Option<Box<MinimaxAI>> {
        match slot {
            AiSlot::Main => &mut self.ai,
            AiSlot::Black => &mut self.ai_black,
            AiSlot::White => &mut self.ai_white,
            AiSlot::Suggestion => &mut self.suggestion_ai,
        }
    }

    /// AI slot that must play the current move, if it is an AI's turn.
    fn ai_move_slot(&self) -> Option<AiSlot> {
        if !self.should_ai_play() {
            return None;
        }
        match self.mode {
            GameMode::HumanVsAI { .. } => Some(AiSlot::Main),
            GameMode::AIVsAI if self.board.turn == Cell::Black => Some(AiSlot::Black),
            GameMode::AIVsAI => Some(AiSlot::White),
            GameMode::HumanVsHuman => None,
        }
    }

    /// Hotseat mode wants a move suggestion that is not computed yet.
    pub(super) fn needs_suggestion(&self) -> bool {
        self.mode == GameMode::HumanVsHuman && !self.game_over && self.suggested_move.is_none()
    }

    /// An AI move search for the current position is running.
    pub(super) fn ai_thinking(&self) -> bool {
        self.worker.is_thinking()
    }

    /// Collect finished background searches and apply the non-stale ones.
    pub(super) fn process_ai_events(&mut self) {
        for event in self.worker.poll() {
            match event {
                AiEvent::Finished {
                    slot,
                    ai,
                    generation,
                    result,
                } => {
                    *self.ai_slot_mut(slot) = Some(ai);
                    // Re-check the generation: a result applied earlier in
                    // this loop may already have changed the position.
                    let Some(r) = result.filter(|_| generation == self.worker.generation()) else {
                        continue;
                    };
                    self.ai_timer_ms = r.elapsed_ms;
                    self.ai_depth_reached = r.depth;
                    self.ai_nodes = r.nodes;
                    if slot == AiSlot::Suggestion {
                        if self.needs_suggestion() {
                            self.suggested_move = Some(r.mv);
                        }
                    } else if self.ai_move_slot() == Some(slot) {
                        self.play_move(r.mv.0, r.mv.1);
                    }
                }
                AiEvent::Lost { slot } => {
                    // Worker thread died: recreate the AI so play can go on.
                    *self.ai_slot_mut(slot) = Some(new_ai(slot));
                    self.status_message = String::from("AI search failed, retrying");
                }
            }
        }
    }

    /// Start the background search needed by the current state, if any.
    pub(super) fn schedule_ai_searches(&mut self) {
        let slot = match self.ai_move_slot() {
            Some(slot) => slot,
            None if self.needs_suggestion() => {
                if self.board.move_count == 0 {
                    // Black's opening move: no search needed, suggest the center.
                    self.suggested_move = Some((BOARD_SIZE / 2, BOARD_SIZE / 2));
                    return;
                }
                AiSlot::Suggestion
            }
            None => return,
        };
        if self.worker.is_searching(slot) {
            return;
        }
        // The AI may still be busy with a stale search: wait for it.
        let Some(ai) = self.ai_slot_mut(slot).take() else {
            return;
        };
        self.worker.spawn(slot, ai, self.board.clone());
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
