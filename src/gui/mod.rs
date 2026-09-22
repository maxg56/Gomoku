mod ai_worker;
mod app;
mod board_renderer;
mod game_logic;
mod sidebar;

use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;
use ai_worker::{AiSlot, AiWorker};

/// Game mode
#[derive(Clone, Copy, PartialEq)]
pub enum GameMode {
    HumanVsHuman,
    HumanVsAI { ai_color: Cell },
    AIVsAI,
}

/// Create a fresh AI with the search parameters of the given slot.
fn new_ai(slot: AiSlot) -> Box<MinimaxAI> {
    match slot {
        AiSlot::Suggestion => Box::new(MinimaxAI::new(8, 200)),
        AiSlot::Main | AiSlot::Black | AiSlot::White => Box::new(MinimaxAI::new(15, 450)),
    }
}

/// Main application state
pub struct GomokuApp {
    board: Board,
    mode: GameMode,
    /// AI instances are `None` while lent to a background search thread.
    ai: Option<Box<MinimaxAI>>,
    ai_black: Option<Box<MinimaxAI>>,
    ai_white: Option<Box<MinimaxAI>>,
    suggestion_ai: Option<Box<MinimaxAI>>,
    /// Background search manager (runs `get_best_move` off the UI thread)
    worker: AiWorker,
    game_over: bool,
    winner: Victory,
    ai_timer_ms: u64,
    ai_depth_reached: i32,
    ai_nodes: u64,
    status_message: String,
    debug_mode: bool,
    heuristic_score_black: i32,
    heuristic_score_white: i32,
    suggested_move: Option<(usize, usize)>,
    /// (heuristic_black - heuristic_white) per move
    score_history: Vec<i32>,
    /// AI computation time per move (ms)
    timer_history: Vec<u64>,
}

impl GomokuApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_ais([
            Some(new_ai(AiSlot::Main)),
            Some(new_ai(AiSlot::Black)),
            Some(new_ai(AiSlot::White)),
            Some(new_ai(AiSlot::Suggestion)),
        ])
    }

    /// Build the app with the given AI instances, in `AiSlot` order
    /// (Main, Black, White, Suggestion). `None` leaves a slot empty (tests).
    fn with_ais(ais: [Option<Box<MinimaxAI>>; 4]) -> Self {
        let [ai, ai_black, ai_white, suggestion_ai] = ais;
        GomokuApp {
            board: Board::new(),
            mode: GameMode::HumanVsAI {
                ai_color: Cell::White,
            },
            ai,
            ai_black,
            ai_white,
            suggestion_ai,
            worker: AiWorker::new(),
            game_over: false,
            winner: Victory::None,
            ai_timer_ms: 0,
            ai_depth_reached: 0,
            ai_nodes: 0,
            status_message: String::from("Black's turn"),
            debug_mode: false,
            heuristic_score_black: 0,
            heuristic_score_white: 0,
            suggested_move: None,
            score_history: Vec::new(),
            timer_history: Vec::new(),
        }
    }

    fn reset(&mut self) {
        self.board = Board::new();
        self.game_over = false;
        self.winner = Victory::None;
        // Discard results of any search still running for the previous game.
        self.worker.invalidate();
        self.ai_timer_ms = 0;
        self.ai_depth_reached = 0;
        self.ai_nodes = 0;
        self.status_message = String::from("Black's turn");
        self.heuristic_score_black = 0;
        self.heuristic_score_white = 0;
        self.suggested_move = None;
        self.score_history.clear();
        self.timer_history.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Small, fast AI for tests.
    fn small_ai() -> Option<Box<MinimaxAI>> {
        Some(Box::new(MinimaxAI::new(2, 50)))
    }

    /// Run UI "frames" (without egui) until `done` holds.
    fn run_frames(app: &mut GomokuApp, schedule: bool, done: impl Fn(&GomokuApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(app) {
            assert!(Instant::now() < deadline, "condition never reached");
            app.process_ai_events();
            if schedule {
                app.schedule_ai_searches();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn reset_during_search_discards_stale_move() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        app.mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        app.schedule_ai_searches();
        assert!(app.ai_thinking());
        assert!(app.ai.is_none(), "AI must be lent to the worker thread");

        app.reset();
        assert!(!app.ai_thinking());
        run_frames(&mut app, false, |a| !a.worker.has_pending());
        assert_eq!(app.board.move_count, 0, "stale move must not be played");
        assert!(app.ai.is_some(), "AI must be handed back");

        // The next search for the new game is applied normally.
        run_frames(&mut app, true, |a| a.board.move_count == 1);
        assert_eq!(app.board.turn, Cell::White);
        assert!(!app.ai_thinking());
    }

    #[test]
    fn ai_vs_ai_plays_successive_moves() {
        let mut app = GomokuApp::with_ais([None, small_ai(), small_ai(), None]);
        app.mode = GameMode::AIVsAI;
        run_frames(&mut app, true, |a| a.board.move_count >= 4 || a.game_over);
        assert!(app.board.move_count >= 4);
        assert_eq!(app.timer_history.len(), app.board.move_count as usize);
    }

    #[test]
    fn hotseat_suggests_center_for_first_move() {
        let mut app = GomokuApp::with_ais([None, None, None, small_ai()]);
        app.mode = GameMode::HumanVsHuman;
        assert!(app.needs_suggestion());
        app.schedule_ai_searches();
        assert!(!app.worker.is_searching(AiSlot::Suggestion));
        assert_eq!(app.suggested_move, Some((BOARD_SIZE / 2, BOARD_SIZE / 2)));
    }

    #[test]
    fn hotseat_suggestion_discarded_when_board_changes() {
        let mut app = GomokuApp::with_ais([None, None, None, small_ai()]);
        app.mode = GameMode::HumanVsHuman;
        app.play_move(9, 9);
        assert!(app.needs_suggestion());
        app.schedule_ai_searches();
        assert!(app.worker.is_searching(AiSlot::Suggestion));
        assert!(!app.ai_thinking(), "a suggestion must not block the human");

        // The human plays before the suggestion arrives.
        app.play_move(10, 10);
        run_frames(&mut app, false, |a| !a.worker.has_pending());
        assert!(app.suggested_move.is_none(), "stale suggestion applied");
        assert!(app.suggestion_ai.is_some());

        run_frames(&mut app, true, |a| a.suggested_move.is_some());
        let (x, y) = app.suggested_move.unwrap_or((usize::MAX, usize::MAX));
        assert!(x < 19 && y < 19);
        assert_eq!(app.board.move_count, 2);
    }
}
