mod app;
mod board_renderer;
mod game_logic;
mod sidebar;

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
    /// (heuristic_black - heuristic_white) per move
    score_history: Vec<i32>,
    /// AI computation time per move (ms)
    timer_history: Vec<u64>,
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
            score_history: Vec::new(),
            timer_history: Vec::new(),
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
        self.score_history.clear();
        self.timer_history.clear();
    }
}
