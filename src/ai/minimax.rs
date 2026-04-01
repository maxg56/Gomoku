use std::time::Instant;

use crate::board::*;
use crate::rules::{check_victory_fast, Victory};
use super::heuristic;
use super::transposition::{TranspositionTable, NodeType};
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
    /// `get_priority_moves` already falls back to `get_candidate_moves` when no
    /// tactical priority exists, so we always use its result directly.
    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        // Initialise the incremental score cache on a working copy so that all
        // descendant nodes can use the O(window) update path instead of O(board).
        let mut root = board.clone();
        heuristic::init_score_cache(&mut root);

        let player = root.turn;
        let moves = get_priority_moves(&root, player);

        if moves.is_empty() {
            return (BOARD_SIZE / 2, BOARD_SIZE / 2);
        }

        self.iterative_deepening(&root, &moves, player)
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

            let old_local = heuristic::local_scores(board, x as i32, y as i32);
            let mut b = board.clone();
            let undo = b.make_move(x, y, player);
            heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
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
    /// 1. Timeout → static evaluation (avoids wasted work).
    /// 2. Terminal position (win/loss) — returns ±10 000 ± depth bonus.
    /// 3. `depth == 0` → delegates to `quiescence_search`.
    /// 4. Transposition table hit with sufficient depth and compatible bound → cached score.
    ///
    /// # Alpha-beta pruning
    /// The `alpha`/`beta` bounds are tightened after each child.  When
    /// `beta ≤ alpha` the remaining siblings cannot affect the parent's choice
    /// and the loop breaks (cut-off).
    ///
    /// # Transposition table bound types
    /// After the search the node type is determined by comparing the result
    /// against the original window:
    /// - `value >= original_beta`  → LowerBound (beta cut-off occurred).
    /// - `value <= original_alpha` → UpperBound (no child improved alpha).
    /// - otherwise                 → Exact.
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

        // 1. Timeout — return a static evaluation rather than garbage.
        if self.is_timeout() {
            return heuristic::evaluate_position(board, ai_player);
        }

        // 2. Terminal check
        // Terminal values must be larger than any heuristic score so the AI
        // always prefers a forced win over a tactically rich non-terminal position.
        let victory = check_victory_fast(board);
        if victory != Victory::None {
            return match victory {
                Victory::Win(w) if w == ai_player => i32::MAX / 2 + depth,
                Victory::Win(_) => -(i32::MAX / 2) - depth,
                Victory::None => 0,
            };
        }

        // 3. Horizon — delegate to quiescence search
        if depth <= 0 {
            return self.quiescence_search(board, alpha, beta, 3, is_maximizing, ai_player);
        }

        // 4. Transposition table lookup
        let hash = board.zobrist_hash;
        if let Some(cached) = self.tt.lookup(hash, depth, alpha, beta) {
            return cached;
        }

        let original_alpha = alpha;
        let original_beta = beta;
        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        let moves = get_candidate_moves(board, current_player);

        // 5. Recursive search with alpha-beta pruning
        let value = if is_maximizing {
            let mut max_value = i32::MIN;
            for &(x, y) in &moves {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                let v = self.minimax(&b, depth - 1, alpha, beta, false, ai_player);
                b.undo_move(&undo);
                if v > max_value {
                    max_value = v;
                }
                if v > alpha {
                    alpha = v;
                }
                if beta <= alpha {
                    break; // beta cut-off
                }
            }
            max_value
        } else {
            let mut min_value = i32::MAX;
            for &(x, y) in &moves {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                let v = self.minimax(&b, depth - 1, alpha, beta, true, ai_player);
                b.undo_move(&undo);
                if v < min_value {
                    min_value = v;
                }
                if v < beta {
                    beta = v;
                }
                if beta <= alpha {
                    break; // alpha cut-off
                }
            }
            min_value
        };

        // 6. Store in transposition table with the correct bound type.
        let node_type = if value >= original_beta {
            NodeType::LowerBound
        } else if value <= original_alpha {
            NodeType::UpperBound
        } else {
            NodeType::Exact
        };
        self.tt.store(hash, depth, value, node_type);

        value
    }

    /// Quiescence search — extends the horizon for tactical positions.
    ///
    /// Called at `depth == 0` to avoid the horizon effect: a position that
    /// looks good statically may have an immediate losing capture just beyond
    /// the search horizon.
    ///
    /// Uses the same minimax frame as the main search (not negamax), so that
    /// `evaluate_position(board, ai_player)` — which is always from the AI's
    /// perspective — stays consistent with the alpha/beta window passed down
    /// from the caller.
    ///
    /// # Algorithm
    /// 1. Compute `stand_pat` (static evaluation from `ai_player`'s perspective).
    /// 2. For the maximiser: if `stand_pat >= beta`, prune immediately.
    ///    For the minimiser: if `stand_pat <= alpha`, prune immediately.
    /// 3. Otherwise explore only *tactical* moves (captures and 4-threats),
    ///    up to 5 candidates and `max_depth` more plies.
    fn quiescence_search(
        &mut self,
        board: &Board,
        mut alpha: i32,
        mut beta: i32,
        max_depth: i32,
        is_maximizing: bool,
        ai_player: Cell,
    ) -> i32 {
        self.nodes_evaluated += 1;

        let stand_pat = heuristic::evaluate_position(board, ai_player);

        if self.is_timeout() || max_depth <= 0 {
            return stand_pat;
        }

        // Stand-pat pruning: if the static score is already outside the window,
        // there is no need to look at tactical moves.
        if is_maximizing {
            if stand_pat >= beta {
                return beta;
            }
            if stand_pat > alpha {
                alpha = stand_pat;
            }
        } else {
            if stand_pat <= alpha {
                return alpha;
            }
            if stand_pat < beta {
                beta = stand_pat;
            }
        }

        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        let tactical = get_tactical_moves(board, current_player);

        if tactical.is_empty() {
            return stand_pat;
        }

        if is_maximizing {
            let mut max_value = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                let score = self.quiescence_search(&b, alpha, beta, max_depth - 1, false, ai_player);
                b.undo_move(&undo);
                if score > max_value {
                    max_value = score;
                }
                if score > alpha {
                    alpha = score;
                }
                if beta <= alpha {
                    break;
                }
            }
            max_value
        } else {
            let mut min_value = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                let score = self.quiescence_search(&b, alpha, beta, max_depth - 1, true, ai_player);
                b.undo_move(&undo);
                if score < min_value {
                    min_value = score;
                }
                if score < beta {
                    beta = score;
                }
                if beta <= alpha {
                    break;
                }
            }
            min_value
        }
    }
}
