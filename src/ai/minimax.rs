use std::time::Instant;

use crate::board::*;
use crate::rules::{check_victory_fast, Victory};
use super::heuristic;
use super::transposition::TranspositionTable;
use super::move_gen::{get_candidate_moves, get_priority_moves, get_tactical_moves};

/// Minimax engine with alpha-beta pruning and iterative deepening.
///
/// # Search pipeline
///
/// ```text
/// get_best_move
///   └── iterative_deepening      (depth 1 → max_depth, time-limited)
///         └── search_at_depth    (root: full [-∞, +∞] window, tracks best move)
///               └── minimax      (recursive alpha-beta, TT lookup/store)
///                     └── quiescence_search   (at depth 0: tactical-only extension)
/// ```
///
/// # Complexity
///
/// - Worst case: O(b^d) with b = branching factor (~10), d = depth.
/// - With alpha-beta + move ordering: effective branching factor drops to ~√b ≈ 3–4.
/// - Time budget enforced at every node via `is_timeout`.
pub struct MinimaxAI {
    /// Maximum search depth allowed by iterative deepening.
    pub max_depth: i32,
    /// Hard time budget per move in milliseconds.
    pub time_limit_ms: u64,
    /// Wall-clock start of the current search (reset each call to `get_best_move`).
    start_time: Instant,
    /// Total nodes visited in the current search (for diagnostics).
    nodes_evaluated: u64,
    /// Transposition table — caches (hash → score) to avoid re-evaluating positions.
    tt: TranspositionTable,
    /// Deepest completed iteration of the last search.
    pub reached_depth: i32,
    /// Elapsed milliseconds for the last completed search.
    pub last_search_time_ms: u64,
    /// Node count of the last completed search.
    pub last_nodes: u64,
}

impl MinimaxAI {
    /// Create a new engine with the given depth limit and time budget (ms).
    pub fn new(max_depth: i32, time_limit_ms: u64) -> Self {
        MinimaxAI {
            max_depth,
            time_limit_ms,
            start_time: Instant::now(),
            nodes_evaluated: 0,
            tt: TranspositionTable::new(),
            reached_depth: 0,
            last_search_time_ms: 0,
            last_nodes: 0,
        }
    }

    /// Return the best move for the current player on `board`.
    ///
    /// Priority moves (immediate wins / blocks) are tried first; if there are
    /// 3 or fewer of them we search only those, otherwise we fall back to the
    /// full candidate list.
    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        let player = board.turn;

        let priority = get_priority_moves(board, player);
        let moves = if priority.len() <= 3 && !priority.is_empty() {
            priority
        } else {
            get_candidate_moves(board, player)
        };

        if moves.is_empty() {
            return (BOARD_SIZE / 2, BOARD_SIZE / 2);
        }

        self.iterative_deepening(board, &moves, player)
    }

    /// Reset all per-search state: timer, counters, transposition table.
    fn reset_search(&mut self) {
        self.start_time = Instant::now();
        self.nodes_evaluated = 0;
        self.tt.clear();
        self.reached_depth = 0;
    }

    /// Returns `true` if the elapsed time exceeds the time budget.
    fn is_timeout(&self) -> bool {
        self.start_time.elapsed().as_millis() as u64 > self.time_limit_ms
    }

    /// Run iterative deepening from depth 1 up to `max_depth`.
    ///
    /// Each completed iteration overwrites `best_move`.  A 50 ms safety margin
    /// prevents starting an iteration that is unlikely to finish in time.
    /// On timeout the last fully-completed iteration's result is returned.
    fn iterative_deepening(
        &mut self,
        board: &Board,
        moves: &[(usize, usize)],
        player: Cell,
    ) -> (usize, usize) {
        let mut best_move = moves[0];
        let safety_margin_ms = 50;

        for depth in 1..=self.max_depth {
            let elapsed = self.start_time.elapsed().as_millis() as u64;
            if elapsed + safety_margin_ms > self.time_limit_ms {
                break;
            }

            if let Some(current_best) = self.search_at_depth(board, moves, depth, player) {
                if !self.is_timeout() {
                    best_move = current_best;
                    self.reached_depth = depth;
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        self.last_search_time_ms = self.start_time.elapsed().as_millis() as u64;
        self.last_nodes = self.nodes_evaluated;

        let tt_hits = self.tt.hits;
        let tt_rate = if self.nodes_evaluated > 0 {
            tt_hits as f64 / self.nodes_evaluated as f64 * 100.0
        } else {
            0.0
        };

        eprintln!(
            "  Depth: {} | Time: {}ms | Nodes: {} | TT hits: {} ({:.1}%)",
            self.reached_depth, self.last_search_time_ms, self.nodes_evaluated, tt_hits, tt_rate
        );

        best_move
    }

    /// Evaluate all root `moves` at the given `depth` with a full alpha-beta window.
    ///
    /// Returns `None` if the time budget is exceeded before the first move is evaluated.
    fn search_at_depth(
        &mut self,
        board: &Board,
        moves: &[(usize, usize)],
        depth: i32,
        player: Cell,
    ) -> Option<(usize, usize)> {
        let mut best_move = moves[0];
        let mut best_value = i32::MIN;

        for &(x, y) in moves {
            if self.is_timeout() {
                return None;
            }

            let mut b = board.clone();
            let undo = b.make_move(x, y, player);
            let value = self.minimax(&b, depth - 1, i32::MIN, i32::MAX, false, player);
            b.undo_move(&undo);

            if value > best_value {
                best_value = value;
                best_move = (x, y);
            }
        }

        Some(best_move)
    }

    /// Recursive alpha-beta minimax.
    ///
    /// # Parameters
    /// - `depth` — remaining plies to search (counts down to 0).
    /// - `alpha` — best score the maximising player is guaranteed so far.
    /// - `beta`  — best score the minimising player is guaranteed so far.
    /// - `is_maximizing` — `true` when it is the AI player's turn.
    /// - `ai_player` — the Cell value of the AI (constant throughout a search).
    ///
    /// # Early exits (in order)
    /// 1. Terminal position (win/loss) — returns ±10 000 ± depth bonus.
    /// 2. `depth == 0` → delegates to `quiescence_search` to resolve tactics.
    /// 3. Timeout → static evaluation (best-effort result).
    /// 4. Transposition table hit with sufficient depth → cached score.
    ///
    /// # Alpha-beta pruning
    /// The `alpha`/`beta` bounds are tightened after each child.  When
    /// `beta ≤ alpha` the remaining siblings cannot affect the parent's choice
    /// and the loop breaks (cut-off).
    fn minimax(
        &mut self,
        board: &Board,
        depth: i32,
        mut alpha: i32,
        mut beta: i32,
        is_maximizing: bool,
        ai_player: Cell,
    ) -> i32 {
        self.nodes_evaluated += 1;

        // 1. Terminal check
        let victory = check_victory_fast(board);
        if victory != Victory::None {
            return match victory {
                Victory::Win(w) if w == ai_player => 10_000 + depth,
                Victory::Win(_) => -10_000 - depth,
                Victory::None => 0,
            };
        }

        // 2. Horizon / timeout
        if depth <= 0 || self.is_timeout() {
            if depth == 0 {
                return self.quiescence_search(board, alpha, beta, 3, ai_player);
            }
            return heuristic::evaluate_position(board, ai_player);
        }

        // 3. Transposition table lookup
        let hash = board.zobrist_hash;
        if let Some(cached) = self.tt.lookup(hash, depth) {
            return cached;
        }

        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        let moves = get_candidate_moves(board, current_player);

        // 4. Recursive search with alpha-beta pruning
        let value = if is_maximizing {
            let mut max_value = i32::MIN;
            for &(x, y) in &moves {
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                let v = self.minimax(&b, depth - 1, alpha, beta, false, ai_player);
                b.undo_move(&undo);
                max_value = max_value.max(v);
                alpha = alpha.max(v);
                if beta <= alpha {
                    break; // beta cut-off
                }
            }
            max_value
        } else {
            let mut min_value = i32::MAX;
            for &(x, y) in &moves {
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                let v = self.minimax(&b, depth - 1, alpha, beta, true, ai_player);
                b.undo_move(&undo);
                min_value = min_value.min(v);
                beta = beta.min(v);
                if beta <= alpha {
                    break; // alpha cut-off
                }
            }
            min_value
        };

        self.tt.store(hash, depth, value);
        value
    }

    /// Quiescence search — extends the horizon for tactical positions.
    ///
    /// Called at `depth == 0` to avoid the horizon effect: a position that
    /// looks good statically may have an immediate losing capture just beyond
    /// the search horizon.
    ///
    /// # Algorithm
    /// 1. Compute `stand_pat` (static evaluation).
    /// 2. If `stand_pat ≥ beta`, prune immediately (position is already too
    ///    good for the opponent to allow it).
    /// 3. Otherwise explore only *tactical* moves (captures and 4-threats),
    ///    up to 5 candidates and `max_depth` more plies.
    ///
    /// Uses a negamax frame (`-quiescence(-beta, -alpha)`) so the caller does
    /// not need to know which side is moving.
    fn quiescence_search(
        &mut self,
        board: &Board,
        mut alpha: i32,
        beta: i32,
        max_depth: i32,
        ai_player: Cell,
    ) -> i32 {
        self.nodes_evaluated += 1;

        let stand_pat = heuristic::evaluate_position(board, ai_player);

        if stand_pat >= beta {
            return beta;
        }
        if alpha < stand_pat {
            alpha = stand_pat;
        }

        if max_depth <= 0 || self.is_timeout() {
            return stand_pat;
        }

        let tactical = get_tactical_moves(board, board.turn);
        if tactical.is_empty() {
            return stand_pat;
        }

        for &(x, y) in tactical.iter().take(5) {
            let mut b = board.clone();
            let player = b.turn;
            let undo = b.make_move(x, y, player);
            let score = -self.quiescence_search(&b, -beta, -alpha, max_depth - 1, ai_player);
            b.undo_move(&undo);

            if score >= beta {
                return beta;
            }
            if score > alpha {
                alpha = score;
            }
        }

        alpha
    }
}
