mod ai_worker;
mod app;
mod board_renderer;
mod demos;
mod game;
mod game_logic;
mod opening;
mod save;
mod sidebar;

use std::time::Instant;

use crate::ai::MinimaxAI;
use crate::board::*;
use ai_worker::{AiSlot, AiWorker};
use game::Game;
use opening::{OpeningRule, Side};

/// Game mode
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GameMode {
    HumanVsHuman,
    /// `ai_color` is the AI's colour before any swap: `Black` means the AI is
    /// the first player (it opens the game), `White` the second player.
    HumanVsAI {
        ai_color: Cell,
    },
    AIVsAI,
}

impl GameMode {
    /// Whether `side` is played by an AI in this mode.
    fn side_is_ai(self, side: Side) -> bool {
        match self {
            GameMode::HumanVsHuman => false,
            GameMode::AIVsAI => true,
            GameMode::HumanVsAI { ai_color } => (side == Side::First) == (ai_color == Cell::Black),
        }
    }
}

/// Default search parameters of the playing AIs.
pub const DEFAULT_MAX_DEPTH: i32 = 15;
pub const DEFAULT_TIME_LIMIT_MS: u64 = 450;
/// Mandatory average time limit of the subject.
pub const MANDATORY_LIMIT_MS: u64 = 500;
/// Upper bound of the time slider when the mandatory limit is lifted.
pub const MAX_TIME_LIMIT_MS: u64 = 10_000;
pub const MAX_DEPTH_LIMIT: i32 = 30;
/// Below ~50 ms the iterative deepening starts no iteration at all (safety
/// margin) and the AI plays its first priority move: keep a usable minimum.
pub const MIN_TIME_LIMIT_MS: u64 = 100;

/// User-adjustable difficulty, applied to the playing AIs at each search.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AiSettings {
    pub max_depth: i32,
    pub time_limit_ms: u64,
    /// Allow time limits above `MANDATORY_LIMIT_MS` (off by default).
    pub allow_over_limit: bool,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            max_depth: DEFAULT_MAX_DEPTH,
            time_limit_ms: DEFAULT_TIME_LIMIT_MS,
            allow_over_limit: false,
        }
    }
}

impl AiSettings {
    /// Effective (clamped) `(max_depth, time_limit_ms)`.
    pub fn clamped(self) -> (i32, u64) {
        let max_ms = if self.allow_over_limit {
            MAX_TIME_LIMIT_MS
        } else {
            MANDATORY_LIMIT_MS
        };
        (
            self.max_depth.clamp(1, MAX_DEPTH_LIMIT),
            self.time_limit_ms.clamp(MIN_TIME_LIMIT_MS, max_ms),
        )
    }
}

/// AI vs AI spectator controls.
pub struct Spectator {
    pub paused: bool,
    /// Minimum delay between two AI actions (ms).
    pub delay_ms: u64,
    /// Play a single action while paused.
    pub step: bool,
    /// Time of the last change of the game (for the delay).
    pub last_action_at: Instant,
}

impl Default for Spectator {
    fn default() -> Self {
        Spectator {
            paused: false,
            delay_ms: 0,
            step: false,
            last_action_at: Instant::now(),
        }
    }
}

/// Create a fresh AI with the search parameters of the given slot.
fn new_ai(slot: AiSlot) -> Box<MinimaxAI> {
    match slot {
        AiSlot::Suggestion => Box::new(MinimaxAI::new(8, 200)),
        AiSlot::Main | AiSlot::Black | AiSlot::White => {
            Box::new(MinimaxAI::new(DEFAULT_MAX_DEPTH, DEFAULT_TIME_LIMIT_MS))
        }
    }
}

/// Main application state
pub struct GomokuApp {
    /// Board, opening state and undo/redo history.
    game: Game,
    mode: GameMode,
    /// Opening rule used for the next new game.
    rule: OpeningRule,
    /// AI instances are `None` while lent to a background search thread.
    ai: Option<Box<MinimaxAI>>,
    ai_black: Option<Box<MinimaxAI>>,
    ai_white: Option<Box<MinimaxAI>>,
    suggestion_ai: Option<Box<MinimaxAI>>,
    /// Background search manager (runs `get_best_move` off the UI thread)
    worker: AiWorker,
    settings: AiSettings,
    spectator: Spectator,
    ai_timer_ms: u64,
    ai_depth_reached: i32,
    ai_nodes: u64,
    ai_score: i32,
    status_message: String,
    debug_mode: bool,
    heuristic_score_black: i32,
    heuristic_score_white: i32,
    suggested_move: Option<(usize, usize)>,
    /// (heuristic_black - heuristic_white) per move (derived from `game`)
    score_history: Vec<i32>,
    /// AI computation time per AI move (ms) (derived from `game`)
    timer_history: Vec<u64>,
    /// Save / load file path (text field in the sidebar)
    save_path: String,
    /// Index of the demo position loaded (cleared by a new game or a load).
    demo: Option<usize>,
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
            game: Game::new(OpeningRule::Standard),
            mode: GameMode::HumanVsAI {
                ai_color: Cell::White,
            },
            rule: OpeningRule::Standard,
            ai,
            ai_black,
            ai_white,
            suggestion_ai,
            worker: AiWorker::new(),
            settings: AiSettings::default(),
            spectator: Spectator::default(),
            ai_timer_ms: 0,
            ai_depth_reached: 0,
            ai_nodes: 0,
            ai_score: 0,
            status_message: String::from("Black's turn"),
            debug_mode: false,
            heuristic_score_black: 0,
            heuristic_score_white: 0,
            suggested_move: None,
            score_history: Vec::new(),
            timer_history: Vec::new(),
            save_path: String::from(save::DEFAULT_PATH),
            demo: None,
        }
    }

    fn reset(&mut self) {
        self.game = Game::new(self.rule);
        self.ai_timer_ms = 0;
        self.ai_depth_reached = 0;
        self.ai_nodes = 0;
        self.ai_score = 0;
        self.spectator.step = false;
        self.demo = None;
        // Discards the results of any search still running for the old game.
        self.on_game_changed();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::game::{Action, MoveInfo};
    use super::opening::{Phase, SwapChoice};
    use super::*;
    use crate::rules::Victory;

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

    /// Small settings so that app-level searches are fast.
    fn fast_settings(app: &mut GomokuApp) {
        app.settings.max_depth = 2;
        app.settings.time_limit_ms = 50;
    }

    #[test]
    fn reset_during_search_discards_stale_move() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        app.schedule_ai_searches();
        assert!(app.ai_thinking());
        assert!(app.ai.is_none(), "AI must be lent to the worker thread");

        app.reset();
        assert!(!app.ai_thinking());
        run_frames(&mut app, false, |a| !a.worker.has_pending());
        assert_eq!(
            app.game.board.move_count, 0,
            "stale move must not be played"
        );
        assert!(app.ai.is_some(), "AI must be handed back");

        // The next search for the new game is applied normally.
        run_frames(&mut app, true, |a| a.game.board.move_count == 1);
        assert_eq!(app.game.board.turn, Cell::White);
        assert!(!app.ai_thinking());
    }

    #[test]
    fn ai_vs_ai_plays_successive_moves() {
        let mut app = GomokuApp::with_ais([None, small_ai(), small_ai(), None]);
        fast_settings(&mut app);
        app.mode = GameMode::AIVsAI;
        run_frames(&mut app, true, |a| {
            a.game.board.move_count >= 4 || a.game.is_over()
        });
        assert!(app.game.board.move_count >= 4);
        assert_eq!(app.timer_history.len(), app.game.board.move_count as usize);
        assert_eq!(app.score_history.len(), app.game.board.move_count as usize);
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
        assert_eq!(app.game.board.move_count, 2);
    }

    #[test]
    fn undo_in_human_vs_ai_goes_back_two_plies() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.play_move(9, 9);
        run_frames(&mut app, true, |a| a.game.board.move_count == 2);
        app.play_move(3, 3);
        run_frames(&mut app, true, |a| a.game.board.move_count == 4);
        app.undo();
        assert_eq!(app.game.board.move_count, 2);
        assert_eq!(app.game.board.turn, Cell::Black);
        assert_eq!(app.score_history.len(), 2);
        assert_eq!(app.timer_history.len(), 1);
        app.redo();
        assert_eq!(app.game.board.move_count, 4);
        assert_eq!(app.timer_history.len(), 2);
    }

    #[test]
    fn undo_while_ai_thinking_discards_result() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.play_move(9, 9);
        app.schedule_ai_searches();
        assert!(app.ai_thinking());
        app.undo();
        assert!(!app.ai_thinking());
        assert_eq!(app.game.board.move_count, 0);
        run_frames(&mut app, false, |a| !a.worker.has_pending());
        assert_eq!(app.game.board.move_count, 0, "stale AI move applied");
        assert!(app.ai.is_some());
    }

    #[test]
    fn settings_are_clamped_and_applied() {
        let mut s = AiSettings {
            max_depth: 99,
            time_limit_ms: 5_000,
            allow_over_limit: false,
        };
        assert_eq!(s.clamped(), (MAX_DEPTH_LIMIT, MANDATORY_LIMIT_MS));
        s.allow_over_limit = true;
        assert_eq!(s.clamped().1, 5_000);

        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        app.settings.max_depth = 3;
        app.settings.time_limit_ms = 2_000;
        app.mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        app.reset();
        run_frames(&mut app, true, |a| a.game.board.move_count == 1);
        let ai = app.ai.as_ref().expect("AI handed back");
        assert_eq!(ai.max_depth, 3);
        assert_eq!(ai.time_limit_ms, MANDATORY_LIMIT_MS);
    }

    #[test]
    fn swap_ai_second_player_chooses_colour() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.rule = OpeningRule::Swap;
        app.reset();
        for (x, y) in [(9, 9), (10, 10), (8, 10)] {
            app.play_move(x, y);
        }
        assert!(app.game.opening.is_choosing());
        // The AI (Player 2) picks a colour (and plays White's stone if it
        // took White), then it is the human's turn.
        run_frames(&mut app, true, |a| {
            a.game.opening.phase == Phase::Done && !a.should_ai_play()
        });
        assert_eq!(app.game.actor(), Side::First);
        let expected = match app.game.opening.color_of(Side::Second) {
            Some(Cell::Black) => 3,
            _ => 4,
        };
        assert_eq!(app.game.board.move_count, expected);
        assert!(!app.game.is_over());
        // The human then plays and the AI answers.
        let human_moves = app.game.board.move_count;
        app.play_move(3, 3);
        run_frames(&mut app, true, |a| {
            a.game.board.move_count == human_moves + 2
        });
    }

    #[test]
    fn swap_ai_first_player_places_opening() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.rule = OpeningRule::Swap2;
        app.mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        app.reset();
        run_frames(&mut app, true, |a| a.game.opening.is_choosing());
        assert_eq!(app.game.board.move_count, 3);
        assert_eq!(app.game.actor(), Side::Second);
        assert!(!app.should_ai_play(), "the human chooses");
        app.choose(SwapChoice::TakeWhite);
        // Human (Player 2) plays White: it is their move.
        assert_eq!(app.game.opening.color_of(Side::Second), Some(Cell::White));
        assert!(!app.should_ai_play());
        app.play_move(3, 3);
        run_frames(&mut app, true, |a| a.game.board.move_count == 5);
    }

    #[test]
    fn pro_rule_ai_move_is_corrected() {
        let mut app = GomokuApp::with_ais([small_ai(), None, None, None]);
        fast_settings(&mut app);
        app.rule = OpeningRule::Pro;
        app.mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        app.reset();
        run_frames(&mut app, true, |a| a.game.board.move_count == 1);
        assert_eq!(app.game.board.last_move, Some((9, 9)));
        app.play_move(10, 10);
        run_frames(&mut app, true, |a| a.game.board.move_count == 3);
        let (x, y) = app.game.board.last_move.unwrap_or((9, 9));
        assert!(x.abs_diff(9).max(y.abs_diff(9)) >= 3);
    }

    #[test]
    fn spectator_pause_and_step() {
        let mut app = GomokuApp::with_ais([None, small_ai(), small_ai(), None]);
        fast_settings(&mut app);
        app.mode = GameMode::AIVsAI;
        app.spectator.paused = true;
        app.reset();
        for _ in 0..20 {
            app.process_ai_events();
            app.schedule_ai_searches();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.game.board.move_count, 0, "paused game must not move");
        app.spectator.step = true;
        run_frames(&mut app, true, |a| a.game.board.move_count == 1);
        for _ in 0..20 {
            app.process_ai_events();
            app.schedule_ai_searches();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(app.game.board.move_count, 1, "step plays a single move");
    }

    #[test]
    fn load_replaces_game_and_mode() {
        let mut app = GomokuApp::with_ais([None, None, None, None]);
        let mut g = Game::new(OpeningRule::Pro);
        g.play(9, 9, MoveInfo::default()).unwrap();
        let json = save::to_json(GameMode::HumanVsHuman, &g).unwrap();
        app.load_json(&json);
        assert_eq!(app.mode, GameMode::HumanVsHuman);
        assert_eq!(app.rule, OpeningRule::Pro);
        assert_eq!(app.game.board.move_count, 1);
        // An invalid file leaves the current game untouched.
        app.load_json("{ broken");
        assert_eq!(app.game.board.move_count, 1);
        assert!(app.status_message.contains("Invalid"));
    }

    #[test]
    fn end_message_states_alignment_win() {
        let mut app = GomokuApp::with_ais([None, None, None, None]);
        app.mode = GameMode::HumanVsHuman;
        for i in 0..4 {
            app.play_move(i, 0);
            app.play_move(i, 5);
        }
        app.play_move(4, 0);
        assert_eq!(app.game.winner, Victory::Win(Cell::Black));
        assert_eq!(app.status_message, "Black wins by alignment");
    }

    #[test]
    fn end_message_states_capture_win() {
        let mut app = GomokuApp::with_ais([None, None, None, None]);
        app.game.board.white_captures = 5;
        app.game.winner = Victory::Win(Cell::White);
        app.refresh_status();
        assert_eq!(app.status_message, "White wins by capture (5 pairs)");
    }

    /// Issue #41: the last stone of a full board ends the game in a draw,
    /// whoever plays it (human click or AI move), in every mode, and the draw
    /// survives a save / load. No AI search is started afterwards.
    #[test]
    fn full_board_is_a_draw_in_every_mode() {
        let actions = super::game::full_board_draw_actions();
        let (last, before) = actions.split_last().unwrap();
        let Action::Move { x, y } = *last else {
            panic!("expected a stone");
        };
        // The last stone is Black's (361 stones, Black first).
        let modes = [
            (GameMode::HumanVsHuman, false),
            (
                GameMode::HumanVsAI {
                    ai_color: Cell::White,
                },
                false,
            ),
            (
                GameMode::HumanVsAI {
                    ai_color: Cell::Black,
                },
                true,
            ),
            (GameMode::AIVsAI, true),
        ];
        for (mode, ai_plays_last) in modes {
            let mut app = GomokuApp::with_ais([small_ai(), small_ai(), small_ai(), small_ai()]);
            fast_settings(&mut app);
            app.mode = mode;
            app.game = super::game::Game::replay(OpeningRule::Standard, before).unwrap();
            app.on_game_changed();
            assert!(!app.game.is_over());
            if ai_plays_last {
                app.apply_ai_move((x, y), MoveInfo::default());
            } else {
                app.play_move(x, y);
            }
            assert!(app.game.draw, "{mode:?}");
            assert_eq!(app.status_message, "Draw: the board is full", "{mode:?}");
            app.spectator.paused = false;
            app.schedule_ai_searches();
            assert!(!app.ai_thinking(), "{mode:?}");
            assert!(!app.needs_suggestion(), "{mode:?}");

            let json = super::save::to_json(app.mode, &app.game).unwrap();
            app.reset();
            assert!(!app.game.is_over());
            app.load_json(&json);
            assert!(app.game.draw, "{mode:?}");
            assert_eq!(
                app.status_message,
                "Game loaded from memory (Draw: the board is full)"
            );
        }
    }

    #[test]
    fn end_message_states_no_legal_move_draw() {
        let mut app = GomokuApp::with_ais([None, None, None, None]);
        app.game.set_draw();
        app.refresh_status();
        assert_eq!(app.status_message, "Draw: Black has no legal move");
    }
}
