use std::path::Path;
use std::time::{Duration, Instant};

use crate::ai::heuristic;
use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;

use super::ai_worker::{AiEvent, AiSlot};
use super::game::{Action, Game, MoveInfo, SearchInfo};
use super::opening::{OpeningRule, Phase, Side, SwapChoice, CENTER};
use super::save;
use super::{new_ai, GameMode, GomokuApp};

/// Stones placed by an AI first player in Swap / Swap2 openings
/// (B, W, B): a compact, roughly balanced shape around the centre.
const AI_OPENING_STONES: [(usize, usize); 3] = [(9, 9), (10, 10), (10, 8)];

impl GomokuApp {
    pub(super) fn update_heuristic_scores(&mut self) {
        self.heuristic_score_black = heuristic::evaluate_position(&self.game.board, Cell::Black);
        self.heuristic_score_white = heuristic::evaluate_position(&self.game.board, Cell::White);
    }

    /// Must be called after every change of `self.game` (move, choice,
    /// undo/redo, new game, load): discards stale searches and refreshes the
    /// derived UI state.
    pub(super) fn on_game_changed(&mut self) {
        // The position changed: any running search now refers to an
        // outdated board and its result must be ignored.
        self.worker.invalidate();
        self.suggested_move = None;
        self.update_heuristic_scores();
        self.sync_histories();
        self.refresh_status();
        self.spectator.last_action_at = Instant::now();
    }

    /// Rebuild the chart histories from the game record, so that they always
    /// match the current position (undo/redo/load included).
    fn sync_histories(&mut self) {
        let entries = self.game.entries();
        self.score_history = entries
            .iter()
            .filter(|e| matches!(e.action, Action::Move { .. }))
            .map(|e| e.score)
            .collect();
        self.timer_history = entries
            .iter()
            .filter(|e| e.info.search.is_some())
            .map(|e| e.info.ai_ms)
            .collect();
    }

    pub(super) fn refresh_status(&mut self) {
        self.status_message = match self.game.winner {
            Victory::Win(winner) => {
                let (name, pairs) = match winner {
                    Cell::Black => ("Black", self.game.board.black_captures),
                    _ => ("White", self.game.board.white_captures),
                };
                // Captures are checked first by `check_victory`, so reaching
                // 5 pairs means the game was won by capture.
                if pairs >= 5 {
                    format!("{name} wins by capture ({pairs} pairs)")
                } else {
                    format!("{name} wins by alignment")
                }
            }
            Victory::None if self.game.draw => {
                if self.game.board_full() {
                    String::from("Draw: the board is full")
                } else {
                    let name = match self.game.board.turn {
                        Cell::Black => "Black",
                        _ => "White",
                    };
                    format!("Draw: {name} has no legal move")
                }
            }
            Victory::None => match self.game.board.turn {
                Cell::Black => String::from("Black's turn"),
                _ => String::from("White's turn"),
            },
        };
    }

    /// Display name of a player in the current mode.
    pub(super) fn side_label(&self, side: Side) -> &'static str {
        match (self.mode, side) {
            (GameMode::HumanVsAI { .. }, s) if self.mode.side_is_ai(s) => "AI",
            (GameMode::HumanVsAI { .. }, _) => "You",
            (GameMode::AIVsAI, Side::First) => "AI 1",
            (GameMode::AIVsAI, Side::Second) => "AI 2",
            (GameMode::HumanVsHuman, s) => s.name(),
        }
    }

    /// Play a stone for the colour to move (human click, or tests).
    pub(super) fn play_move(&mut self, x: usize, y: usize) {
        match self.game.play(x, y, MoveInfo::default()) {
            Ok(()) => self.on_game_changed(),
            Err(e) => self.status_message = e,
        }
    }

    /// Human colour choice during a swap opening.
    pub(super) fn choose(&mut self, choice: SwapChoice) {
        match self.game.choose(choice) {
            Ok(()) => self.on_game_changed(),
            Err(e) => self.status_message = e,
        }
    }

    /// Play an AI move. A move refused by the opening rule (e.g. Pro) is
    /// replaced by the best legal move by static evaluation.
    pub(super) fn apply_ai_move(&mut self, (x, y): (usize, usize), info: MoveInfo) {
        let mv = if self.game.check_move(x, y).is_ok() {
            Some((x, y))
        } else {
            self.game.fallback_move()
        };
        let Some((x, y)) = mv else {
            // Defensive: `Game` already declares the draw when the colour to
            // move has no legal move, so no search should get here.
            self.game.set_draw();
            self.on_game_changed();
            return;
        };
        match self.game.play(x, y, info) {
            Ok(()) => self.on_game_changed(),
            Err(e) => self.status_message = e,
        }
    }

    pub(super) fn undo(&mut self) {
        if !self.game.undo() {
            self.status_message = String::from("Nothing to undo");
            return;
        }
        match self.mode {
            // Go back to the human's previous turn (usually 2 plies).
            GameMode::HumanVsAI { .. } => {
                while self.mode.side_is_ai(self.game.actor()) && self.game.undo() {}
            }
            // Let the spectator look at the position instead of replaying.
            GameMode::AIVsAI => self.spectator.paused = true,
            GameMode::HumanVsHuman => {}
        }
        self.on_game_changed();
    }

    pub(super) fn redo(&mut self) {
        if !self.game.redo() {
            self.status_message = String::from("Nothing to redo");
            return;
        }
        match self.mode {
            GameMode::HumanVsAI { .. } => {
                while !self.game.is_over()
                    && self.mode.side_is_ai(self.game.actor())
                    && self.game.redo()
                {}
            }
            GameMode::AIVsAI => self.spectator.paused = true,
            GameMode::HumanVsHuman => {}
        }
        self.on_game_changed();
    }

    pub(super) fn save_game(&mut self) {
        let path = self.save_path.trim().to_string();
        self.status_message = match save::save_to_file(Path::new(&path), self.mode, &self.game) {
            Ok(()) => format!("Game saved to {}", path),
            Err(e) => e,
        };
    }

    pub(super) fn load_game(&mut self) {
        let path = self.save_path.trim().to_string();
        let loaded = save::load_from_file(Path::new(&path));
        self.install_loaded(loaded, &path);
    }

    #[cfg(test)]
    pub(super) fn load_json(&mut self, json: &str) {
        self.install_loaded(save::from_json(json), "memory");
    }

    pub(super) fn install_loaded(
        &mut self,
        loaded: Result<(GameMode, Game), String>,
        source: &str,
    ) {
        match loaded {
            Ok((mode, game)) => {
                self.mode = mode;
                self.rule = game.rule();
                self.game = game;
                self.ai_timer_ms = 0;
                self.ai_depth_reached = 0;
                self.ai_nodes = 0;
                self.ai_score = 0;
                self.demo = None;
                if mode == GameMode::AIVsAI {
                    self.spectator.paused = true;
                }
                self.on_game_changed();
                // Keep the result of a finished game visible after loading.
                self.status_message = if self.game.is_over() {
                    format!("Game loaded from {} ({})", source, self.status_message)
                } else {
                    format!("Game loaded from {}", source)
                };
            }
            // The current game is left untouched.
            Err(e) => self.status_message = e,
        }
    }

    pub(super) fn set_rule(&mut self, rule: OpeningRule) {
        if rule != self.rule {
            self.rule = rule;
            self.reset();
        }
    }

    fn ai_slot_mut(&mut self, slot: AiSlot) -> &mut Option<Box<MinimaxAI>> {
        match slot {
            AiSlot::Main => &mut self.ai,
            AiSlot::Black => &mut self.ai_black,
            AiSlot::White => &mut self.ai_white,
            AiSlot::Suggestion => &mut self.suggestion_ai,
        }
    }

    /// AI slot that must play the current stone, if it is an AI's turn.
    fn ai_move_slot(&self) -> Option<AiSlot> {
        if !self.should_ai_play() || self.game.opening.is_choosing() {
            return None;
        }
        match self.mode {
            GameMode::HumanVsAI { .. } => Some(AiSlot::Main),
            GameMode::AIVsAI if self.game.board.turn == Cell::Black => Some(AiSlot::Black),
            GameMode::AIVsAI => Some(AiSlot::White),
            GameMode::HumanVsHuman => None,
        }
    }

    /// Hotseat mode wants a move suggestion that is not computed yet.
    pub(super) fn needs_suggestion(&self) -> bool {
        self.mode == GameMode::HumanVsHuman
            && !self.game.is_over()
            && !self.game.opening.is_choosing()
            && self.suggested_move.is_none()
    }

    /// An AI move search for the current position is running.
    pub(super) fn ai_thinking(&self) -> bool {
        self.worker.is_thinking()
    }

    /// AI vs AI: pause / step / delay allow the next AI action now.
    pub(super) fn spectator_gate(&self) -> bool {
        if self.mode != GameMode::AIVsAI || self.spectator.step {
            return true;
        }
        !self.spectator.paused
            && self.spectator.last_action_at.elapsed()
                >= Duration::from_millis(self.spectator.delay_ms)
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
                    self.ai_score = r.score;
                    if slot == AiSlot::Suggestion {
                        if self.needs_suggestion() {
                            self.suggested_move = if self.game.check_move(r.mv.0, r.mv.1).is_ok() {
                                Some(r.mv)
                            } else {
                                self.game.fallback_move()
                            };
                        }
                    } else if self.ai_move_slot() == Some(slot) {
                        let info = MoveInfo {
                            ai_ms: r.elapsed_ms,
                            search: Some(SearchInfo {
                                depth: r.depth,
                                nodes: r.nodes,
                                score: r.score,
                            }),
                        };
                        self.apply_ai_move(r.mv, info);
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

    /// AI action that needs no search: swap colour choice, fixed opening
    /// stones, Pro centre stone.
    fn instant_ai_action(&self) -> Option<Action> {
        let game = &self.game;
        let n = game.board.move_count as usize;
        match game.opening.phase {
            Phase::Choosing { .. } => return Some(Action::Choose(game.auto_choice())),
            Phase::Placing {
                by: Side::First, ..
            } if n < AI_OPENING_STONES.len() => {
                let (x, y) = AI_OPENING_STONES[n];
                if game.check_move(x, y).is_ok() {
                    return Some(Action::Move { x, y });
                }
            }
            _ => {}
        }
        if game.rule() == OpeningRule::Pro && n == 0 {
            return Some(Action::Move {
                x: CENTER,
                y: CENTER,
            });
        }
        None
    }

    /// Start the background search (or instant action) needed by the
    /// current state, if any.
    pub(super) fn schedule_ai_searches(&mut self) {
        let slot = if self.should_ai_play() {
            if !self.spectator_gate() {
                return;
            }
            if let Some(action) = self.instant_ai_action() {
                self.spectator.step = false;
                match action {
                    Action::Move { x, y } => self.apply_ai_move((x, y), MoveInfo::default()),
                    Action::Choose(choice) => {
                        let chooser = self.game.actor();
                        self.choose(choice);
                        if let Some(c) = self.game.opening.color_of(chooser) {
                            self.status_message = format!(
                                "{} chose {}",
                                self.side_label(chooser),
                                if c == Cell::Black { "Black" } else { "White" }
                            );
                        }
                    }
                }
                return;
            }
            match self.ai_move_slot() {
                Some(slot) => slot,
                None => return,
            }
        } else if self.needs_suggestion() {
            if self.game.board.move_count == 0 {
                // Black's opening move: no search needed, suggest the center.
                self.suggested_move = Some((BOARD_SIZE / 2, BOARD_SIZE / 2));
                return;
            }
            AiSlot::Suggestion
        } else {
            return;
        };
        if self.worker.is_searching(slot) {
            return;
        }
        let (max_depth, time_limit_ms) = self.settings.clamped();
        // The AI may still be busy with a stale search: wait for it.
        let Some(mut ai) = self.ai_slot_mut(slot).take() else {
            return;
        };
        if slot != AiSlot::Suggestion {
            ai.max_depth = max_depth;
            ai.time_limit_ms = time_limit_ms;
            self.spectator.step = false;
        }
        self.worker.spawn(slot, ai, self.game.board.clone());
    }

    /// It is an AI's turn to act (stone or colour choice).
    pub(super) fn should_ai_play(&self) -> bool {
        !self.game.is_over() && self.mode.side_is_ai(self.game.actor())
    }
}
