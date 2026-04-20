use std::time::Instant;

use crate::board::*;
use crate::rules::{check_victory_fast, Victory};
use super::heuristic;
use super::transposition::{TranspositionTable, NodeType};
use super::move_gen::{get_priority_moves, get_tactical_moves};

/// Initial half-width of the aspiration window (in heuristic score units).
const ASPIRATION_INIT_DELTA: i32 = 50;
/// When the window delta exceeds this value the search falls back to [-∞, +∞].
const ASPIRATION_MAX_DELTA: i32 = 2000;

/// Number of plies for which killer moves are tracked (depth index 0..MAX_KILLER_DEPTH).
const MAX_KILLER_DEPTH: usize = 30;

/// Null-move depth reduction (R in "depth - R - 1").
const NULL_MOVE_R: i32 = 2;

/// XORed into the Zobrist hash of null-move boards to prevent TT cross-contamination
/// with positions that have the same stone layout but a different side to move.
const NULL_MOVE_HASH_XOR: u64 = 0x9E3779B97F4A7C15;

/// Minimax engine with alpha-beta pruning and iterative deepening.
///
/// # Search pipeline
///
/// ```text
/// get_best_move
///   └── iterative_deepening      (depth 1 → max_depth, aspiration windows)
///         └── search_at_depth    (root: tracks best move + score)
///               └── minimax      (alpha-beta, TT + killer + history + NMP + PVS)
///                     └── quiescence_search   (at depth 0: tactical-only extension)
/// ```
///
/// # Move ordering (innermost first wins)
/// 1. TT best move (position 0)
/// 2. Killer moves (positions 1–2)
/// 3. History scores (sort remaining tail descending)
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
    /// Killer moves: up to 2 beta-cutoff moves per remaining-depth level.
    killers: [[Option<(usize, usize)>; 2]; MAX_KILLER_DEPTH],
    /// History heuristic: history[player_idx][x][y] counts how often move (x,y)
    /// caused a cutoff, weighted by depth².  player_idx 0 = maximizing (AI),
    /// 1 = minimizing (opponent).
    history: [[[i32; BOARD_SIZE]; BOARD_SIZE]; 2],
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
            killers: [[None; 2]; MAX_KILLER_DEPTH],
            history: [[[0; BOARD_SIZE]; BOARD_SIZE]; 2],
            reached_depth: 0,
            last_search_time_ms: 0,
            last_nodes: 0,
        }
    }

    /// Return the best move for the current player on `board`.
    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        // Initialise incremental caches on a working copy so that all descendant
        // nodes can use O(window/local) updates instead of O(board) full scans.
        let mut root = board.clone();
        heuristic::init_score_cache(&mut root);
        heuristic::init_capturable_cache(&mut root);
        heuristic::init_threat_cache(&mut root);

        let player = root.turn;
        let moves = get_priority_moves(&root, player);

        if moves.is_empty() {
            return (BOARD_SIZE / 2, BOARD_SIZE / 2);
        }

        self.iterative_deepening(&root, &moves, player)
    }

    /// Reset all per-search state: timer, counters, TT, killers, history.
    fn reset_search(&mut self) {
        self.start_time = Instant::now();
        self.nodes_evaluated = 0;
        self.tt.clear();
        self.killers = [[None; 2]; MAX_KILLER_DEPTH];
        self.history = [[[0; BOARD_SIZE]; BOARD_SIZE]; 2];
        self.reached_depth = 0;
    }

    /// Returns `true` if the elapsed time exceeds the time budget.
    fn is_timeout(&self) -> bool {
        self.start_time.elapsed().as_millis() as u64 > self.time_limit_ms
    }

    /// Run iterative deepening from depth 1 up to `max_depth`.
    ///
    /// Uses aspiration windows from depth 2 onward: the window starts at
    /// `[prev_score - δ, prev_score + δ]`.  On a fail-low or fail-high the
    /// delta is doubled and the search is retried; once `δ > ASPIRATION_MAX_DELTA`
    /// the fallback is a full `[-∞, +∞]` window.
    ///
    /// Each completed iteration also promotes `current_best` to the front of
    /// `ordered_moves` for PV move ordering at the root.
    fn iterative_deepening(
        &mut self,
        board: &Board,
        moves: &[(usize, usize)],
        player: Cell,
    ) -> (usize, usize) {
        let mut best_move = moves[0];
        let mut prev_score: Option<i32> = None;
        // Mutable copy so the best move from each completed iteration is placed
        // first in the next one (PV move ordering at the root).
        let mut ordered_moves: Vec<(usize, usize)> = moves.to_vec();
        let safety_margin_ms = 50;

        'outer: for depth in 1..=self.max_depth {
            let elapsed = self.start_time.elapsed().as_millis() as u64;
            if elapsed + safety_margin_ms > self.time_limit_ms {
                break;
            }

            // Build the initial aspiration window.
            // Depth 1 and positions near terminal always use the full window.
            let (mut alpha, mut beta, mut delta) = match prev_score {
                Some(s) if depth > 1 && s.abs() < i32::MAX / 4 => (
                    s.saturating_sub(ASPIRATION_INIT_DELTA),
                    s.saturating_add(ASPIRATION_INIT_DELTA),
                    ASPIRATION_INIT_DELTA,
                ),
                _ => (i32::MIN, i32::MAX, 0),
            };

            // Aspiration retry loop: widen on failure until full window.
            loop {
                if self.is_timeout() {
                    break 'outer;
                }

                match self.search_at_depth(board, &ordered_moves, depth, player, alpha, beta) {
                    None => break 'outer, // timeout inside the search
                    Some((mv, score)) => {
                        if delta > 0 && score <= alpha {
                            // Fail low — widen alpha toward -∞.
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                alpha = i32::MIN;
                                beta = i32::MAX;
                                delta = 0;
                            } else {
                                alpha = prev_score.unwrap().saturating_sub(delta);
                            }
                        } else if delta > 0 && score >= beta {
                            // Fail high — widen beta toward +∞.
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                alpha = i32::MIN;
                                beta = i32::MAX;
                                delta = 0;
                            } else {
                                beta = prev_score.unwrap().saturating_add(delta);
                            }
                        } else {
                            // Window hit — accept this result.
                            if !self.is_timeout() {
                                best_move = mv;
                                prev_score = Some(score);
                                self.reached_depth = depth;
                                if let Some(pos) = ordered_moves.iter().position(|&m| m == mv) {
                                    ordered_moves.swap(0, pos);
                                }
                            }
                            break;
                        }
                    }
                }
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

    /// Evaluate all root `moves` at the given `depth` within `[alpha, beta]`.
    ///
    /// Returns `None` if the time budget is exceeded before any move is evaluated.
    /// Otherwise returns `Some((best_move, best_score))` which the caller uses to
    /// detect aspiration window failures (score ≤ alpha or score ≥ beta).
    fn search_at_depth(
        &mut self,
        board: &Board,
        moves: &[(usize, usize)],
        depth: i32,
        player: Cell,
        mut alpha: i32,
        beta: i32,
    ) -> Option<((usize, usize), i32)> {
        let mut best_move = moves[0];
        let mut best_value = i32::MIN;

        for &(x, y) in moves {
            if self.is_timeout() {
                return None;
            }

            let old_local = heuristic::local_scores(board, x as i32, y as i32);
            let old_cap = heuristic::local_capturable(board, x as i32, y as i32);
            let old_threat = heuristic::local_threat_counts(board, x as i32, y as i32);
            let mut b = board.clone();
            b.make_move(x, y, player);
            heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
            heuristic::update_capturable_cache(&mut b, x as i32, y as i32, old_cap);
            heuristic::update_threat_cache(&mut b, x as i32, y as i32, old_threat);
            let value = self.minimax(&b, depth - 1, alpha, beta, false, player, true);

            if value > best_value {
                best_value = value;
                best_move = (x, y);
            }
            if value > alpha {
                alpha = value;
            }
        }

        Some((best_move, best_value))
    }

    /// Recursive alpha-beta minimax.
    ///
    /// # Parameters
    /// - `depth`            — remaining plies to search (counts down to 0).
    /// - `alpha`            — best score the maximising player is guaranteed so far.
    /// - `beta`             — best score the minimising player is guaranteed so far.
    /// - `is_maximizing`    — `true` when it is the AI player's turn.
    /// - `ai_player`        — the Cell value of the AI (constant throughout a search).
    /// - `allow_null_move`  — `false` to prevent consecutive null moves.
    ///
    /// # Early exits (in order)
    /// 1. Timeout → static evaluation.
    /// 2. Terminal position (win/loss) → ±MAX/2 ± depth bonus.
    /// 3. `depth == 0` → quiescence search.
    /// 4. Transposition table hit with sufficient depth and compatible bound.
    /// 5. Null move pruning (depth ≥ 3, allow_null_move = true).
    ///
    /// # Move ordering
    /// TT move → killers → history sort → rest.
    ///
    /// # PVS (Principal Variation Search)
    /// After the first child (searched with the full window), subsequent children
    /// are searched with a null window `[α, α+1]` (max) or `[β-1, β]` (min).
    /// A fail-high triggers a costly re-search with the full window.
    fn minimax(
        &mut self,
        board: &Board,
        depth: i32,
        mut alpha: i32,
        mut beta: i32,
        is_maximizing: bool,
        ai_player: Cell,
        allow_null_move: bool,
    ) -> i32 {
        self.nodes_evaluated += 1;

        // 1. Timeout — return a static evaluation rather than garbage.
        if self.is_timeout() {
            return heuristic::evaluate_position(board, ai_player);
        }

        // 2. Terminal check
        let victory = check_victory_fast(board);
        if victory != Victory::None {
            return match victory {
                Victory::Win(w) if w == ai_player => i32::MAX / 2 + depth,
                Victory::Win(_) => -(i32::MAX / 2) - depth,
                _ => unreachable!(),
            };
        }

        // 3. Horizon — delegate to quiescence search
        if depth <= 0 {
            return self.quiescence_search(board, alpha, beta, 3, is_maximizing, ai_player);
        }

        // 4. Transposition table lookup
        let hash = board.zobrist_hash;
        let hash2 = board.zobrist_hash2;
        if let Some(cached) = self.tt.lookup(hash, hash2, depth, alpha, beta) {
            return cached;
        }

        let original_alpha = alpha;
        let original_beta = beta;
        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        // player_idx: 0 = AI (maximizing), 1 = opponent (minimizing)
        let pidx = usize::from(!is_maximizing);

        // 5. Null move pruning
        // Skip if: last move was also a null move, depth is too shallow, or we are
        // at the maximizing node for the opponent's benefit check.
        if allow_null_move && depth >= NULL_MOVE_R + 1 {
            let mut null_board = board.clone();
            // Switch sides without placing a stone.
            null_board.turn = current_player.opponent();
            // XOR the hash to distinguish null-move positions from regular ones in the TT.
            null_board.zobrist_hash ^= NULL_MOVE_HASH_XOR;
            null_board.score_cache_valid = false;

            if is_maximizing {
                // Maximizer passes: opponent plays again at reduced depth.
                let null_score = self.minimax(
                    &null_board, depth - NULL_MOVE_R - 1,
                    beta - 1, beta,
                    false, ai_player, false,
                );
                if null_score >= beta {
                    return beta; // fail-high: position is strong enough without moving
                }
            } else {
                // Minimizer passes: AI plays again at reduced depth.
                let null_score = self.minimax(
                    &null_board, depth - NULL_MOVE_R - 1,
                    alpha, alpha + 1,
                    true, ai_player, false,
                );
                if null_score <= alpha {
                    return alpha; // fail-low
                }
            }
        }

        let mut moves = get_priority_moves(board, current_player);

        // Draw: no valid moves (full board or all moves rule-blocked)
        if moves.is_empty() {
            return 0;
        }

        // Move ordering — three layers in priority order.
        //
        // Layer 1: TT move → position 0.
        let mut insert_pos = 0;
        if let Some(tt_move) = self.tt.get_best_move(hash, hash2) {
            if let Some(pos) = moves.iter().position(|&m| m == tt_move) {
                moves.swap(0, pos);
                insert_pos = 1;
            }
        }

        // Layer 2: killer moves → positions insert_pos, insert_pos+1.
        let d = depth as usize;
        if d < MAX_KILLER_DEPTH {
            for &killer in &self.killers[d] {
                if let Some(kv) = killer {
                    if let Some(rel) = moves[insert_pos..].iter().position(|&m| m == kv) {
                        moves.swap(insert_pos, insert_pos + rel);
                        insert_pos += 1;
                    }
                }
            }
        }

        // Layer 3: history sort on the unordered tail.
        {
            let history = &self.history;
            moves[insert_pos..].sort_unstable_by(|&(ax, ay), &(bx, by)| {
                history[pidx][bx][by].cmp(&history[pidx][ax][ay])
            });
        }

        // 6. Recursive search with PVS and alpha-beta pruning.
        let mut best_move_found: Option<(usize, usize)> = None;
        let value = if is_maximizing {
            let mut max_value = i32::MIN;
            for (move_idx, &(x, y)) in moves.iter().enumerate() {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let old_cap = heuristic::local_capturable(board, x as i32, y as i32);
                let old_threat = heuristic::local_threat_counts(board, x as i32, y as i32);
                let mut b = board.clone();
                b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                heuristic::update_capturable_cache(&mut b, x as i32, y as i32, old_cap);
                heuristic::update_threat_cache(&mut b, x as i32, y as i32, old_threat);

                // PVS: first move uses full window; subsequent use null window,
                // re-searching only on a fail-high.
                let v = if move_idx == 0 {
                    self.minimax(&b, depth - 1, alpha, beta, false, ai_player, true)
                } else {
                    let nw = self.minimax(&b, depth - 1, alpha, alpha + 1, false, ai_player, true);
                    if nw > alpha && nw < beta {
                        self.minimax(&b, depth - 1, alpha, beta, false, ai_player, true)
                    } else {
                        nw
                    }
                };

                if v > max_value {
                    max_value = v;
                    best_move_found = Some((x, y));
                }
                if v > alpha {
                    alpha = v;
                }
                if beta <= alpha {
                    // Beta cut-off — update killers and history.
                    if d < MAX_KILLER_DEPTH {
                        let mv = (x, y);
                        if self.killers[d][0] != Some(mv) {
                            self.killers[d][1] = self.killers[d][0];
                            self.killers[d][0] = Some(mv);
                        }
                    }
                    self.history[pidx][x][y] += depth * depth;
                    break;
                }
            }
            max_value
        } else {
            let mut min_value = i32::MAX;
            for (move_idx, &(x, y)) in moves.iter().enumerate() {
                let old_local = heuristic::local_scores(board, x as i32, y as i32);
                let old_cap = heuristic::local_capturable(board, x as i32, y as i32);
                let old_threat = heuristic::local_threat_counts(board, x as i32, y as i32);
                let mut b = board.clone();
                b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                heuristic::update_capturable_cache(&mut b, x as i32, y as i32, old_cap);
                heuristic::update_threat_cache(&mut b, x as i32, y as i32, old_threat);

                // PVS: first move uses full window; subsequent use null window,
                // re-searching only on a fail-low.
                let v = if move_idx == 0 {
                    self.minimax(&b, depth - 1, alpha, beta, true, ai_player, true)
                } else {
                    let nw = self.minimax(&b, depth - 1, beta - 1, beta, true, ai_player, true);
                    if nw < beta && nw > alpha {
                        self.minimax(&b, depth - 1, alpha, beta, true, ai_player, true)
                    } else {
                        nw
                    }
                };

                if v < min_value {
                    min_value = v;
                    best_move_found = Some((x, y));
                }
                if v < beta {
                    beta = v;
                }
                if beta <= alpha {
                    // Alpha cut-off — update killers and history.
                    if d < MAX_KILLER_DEPTH {
                        let mv = (x, y);
                        if self.killers[d][0] != Some(mv) {
                            self.killers[d][1] = self.killers[d][0];
                            self.killers[d][0] = Some(mv);
                        }
                    }
                    self.history[pidx][x][y] += depth * depth;
                    break;
                }
            }
            min_value
        };

        // 7. Store in transposition table with the correct bound type and best move.
        let node_type = if value >= original_beta {
            NodeType::LowerBound
        } else if value <= original_alpha {
            NodeType::UpperBound
        } else {
            NodeType::Exact
        };
        self.tt.store(hash, hash2, depth, value, node_type, best_move_found);

        value
    }

    /// Quiescence search — extends the horizon for tactical positions.
    ///
    /// Called at `depth == 0` to avoid the horizon effect: a position that
    /// looks good statically may have an immediate losing capture just beyond
    /// the search horizon.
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
                let old_cap = heuristic::local_capturable(board, x as i32, y as i32);
                let old_threat = heuristic::local_threat_counts(board, x as i32, y as i32);
                let mut b = board.clone();
                b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                heuristic::update_capturable_cache(&mut b, x as i32, y as i32, old_cap);
                heuristic::update_threat_cache(&mut b, x as i32, y as i32, old_threat);
                let score = self.quiescence_search(&b, alpha, beta, max_depth - 1, false, ai_player);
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
                let old_cap = heuristic::local_capturable(board, x as i32, y as i32);
                let old_threat = heuristic::local_threat_counts(board, x as i32, y as i32);
                let mut b = board.clone();
                b.make_move(x, y, current_player);
                heuristic::update_cache(&mut b, x as i32, y as i32, old_local);
                heuristic::update_capturable_cache(&mut b, x as i32, y as i32, old_cap);
                heuristic::update_threat_cache(&mut b, x as i32, y as i32, old_threat);
                let score = self.quiescence_search(&b, alpha, beta, max_depth - 1, true, ai_player);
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
