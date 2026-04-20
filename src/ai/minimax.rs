use std::time::Instant;

use crate::board::*;
use crate::rules::{check_victory_fast, Victory};
use super::heuristic;
use super::transposition::{TranspositionTable, NodeType};
use super::move_gen::{get_priority_moves, get_tactical_moves};

const ASPIRATION_INIT_DELTA: i32 = 50;
const ASPIRATION_MAX_DELTA: i32 = 2000;

const MAX_KILLER_DEPTH: usize = 30;

const NULL_MOVE_R: i32 = 2;
const NULL_MOVE_HASH_XOR: u64 = 0x9E3779B97F4A7C15;

/// Minimax engine with alpha-beta pruning and iterative deepening.
///
/// # Key design: single mutable board with make/undo
///
/// Every internal function receives `board: &mut Board` and uses
/// `board.make_move` + `board.undo_move` instead of `board.clone()`.
/// This eliminates one ~400-byte memcpy per tree node.
///
/// The transposition table is a fixed-size array (4 M × 24 B ≈ 96 MB)
/// indexed by `hash & mask`; entries survive across moves for TT reuse.
pub struct MinimaxAI {
    pub max_depth: i32,
    pub time_limit_ms: u64,
    start_time: Instant,
    nodes_evaluated: u64,
    tt: TranspositionTable,
    killers: [[Option<(usize, usize)>; 2]; MAX_KILLER_DEPTH],
    history: [[[i32; BOARD_SIZE]; BOARD_SIZE]; 2],
    pub reached_depth: i32,
    pub last_search_time_ms: u64,
    pub last_nodes: u64,
}

impl MinimaxAI {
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

    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        let mut root = board.clone();
        heuristic::init_score_cache(&mut root);
        heuristic::init_capturable_cache(&mut root);
        heuristic::init_threat_cache(&mut root);

        let player = root.turn;
        let moves = get_priority_moves(&mut root, player);

        if moves.is_empty() {
            return (BOARD_SIZE / 2, BOARD_SIZE / 2);
        }

        self.iterative_deepening(&mut root, &moves, player)
    }

    fn reset_search(&mut self) {
        self.start_time = Instant::now();
        self.nodes_evaluated = 0;
        self.tt.clear();
        self.killers = [[None; 2]; MAX_KILLER_DEPTH];
        self.history = [[[0; BOARD_SIZE]; BOARD_SIZE]; 2];
        self.reached_depth = 0;
    }

    #[inline]
    fn is_timeout(&self) -> bool {
        self.start_time.elapsed().as_millis() as u64 > self.time_limit_ms
    }

    fn iterative_deepening(
        &mut self,
        board: &mut Board,
        moves: &[(usize, usize)],
        player: Cell,
    ) -> (usize, usize) {
        let mut best_move = moves[0];
        let mut prev_score: Option<i32> = None;
        let mut ordered_moves: Vec<(usize, usize)> = moves.to_vec();
        let safety_margin_ms = 50;

        'outer: for depth in 1..=self.max_depth {
            let elapsed = self.start_time.elapsed().as_millis() as u64;
            if elapsed + safety_margin_ms > self.time_limit_ms {
                break;
            }

            let (mut alpha, mut beta, mut delta) = match prev_score {
                Some(s) if depth > 1 && s.abs() < i32::MAX / 4 => (
                    s.saturating_sub(ASPIRATION_INIT_DELTA),
                    s.saturating_add(ASPIRATION_INIT_DELTA),
                    ASPIRATION_INIT_DELTA,
                ),
                _ => (i32::MIN, i32::MAX, 0),
            };

            loop {
                if self.is_timeout() {
                    break 'outer;
                }

                match self.search_at_depth(board, &ordered_moves, depth, player, alpha, beta) {
                    None => break 'outer,
                    Some((mv, score)) => {
                        if delta > 0 && score <= alpha {
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                alpha = i32::MIN;
                                beta = i32::MAX;
                                delta = 0;
                            } else {
                                alpha = prev_score.unwrap().saturating_sub(delta);
                            }
                        } else if delta > 0 && score >= beta {
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                alpha = i32::MIN;
                                beta = i32::MAX;
                                delta = 0;
                            } else {
                                beta = prev_score.unwrap().saturating_add(delta);
                            }
                        } else {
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
            self.reached_depth,
            self.last_search_time_ms,
            self.nodes_evaluated,
            tt_hits,
            tt_rate
        );

        best_move
    }

    fn search_at_depth(
        &mut self,
        board: &mut Board,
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

            let xi = x as i32;
            let yi = y as i32;
            let old_local = heuristic::local_scores(board, xi, yi);
            let old_cap   = heuristic::local_capturable(board, xi, yi);
            let old_threat = heuristic::local_threat_counts(board, xi, yi);
            let undo = board.make_move(x, y, player);
            heuristic::update_cache(board, xi, yi, old_local);
            heuristic::update_capturable_cache(board, xi, yi, old_cap);
            heuristic::update_threat_cache(board, xi, yi, old_threat);

            let value = self.minimax(board, depth - 1, alpha, beta, false, player, true);

            board.undo_move(&undo);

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

    fn minimax(
        &mut self,
        board: &mut Board,
        depth: i32,
        mut alpha: i32,
        mut beta: i32,
        is_maximizing: bool,
        ai_player: Cell,
        allow_null_move: bool,
    ) -> i32 {
        self.nodes_evaluated += 1;

        if self.is_timeout() {
            return heuristic::evaluate_position(board, ai_player);
        }

        let victory = check_victory_fast(board);
        if victory != Victory::None {
            return match victory {
                Victory::Win(w) if w == ai_player => i32::MAX / 2 + depth,
                Victory::Win(_) => -(i32::MAX / 2) - depth,
                _ => unreachable!(),
            };
        }

        if depth <= 0 {
            return self.quiescence_search(board, alpha, beta, 3, is_maximizing, ai_player);
        }

        let hash  = board.zobrist_hash;
        let hash2 = board.zobrist_hash2;
        if let Some(cached) = self.tt.lookup(hash, hash2, depth, alpha, beta) {
            return cached;
        }

        let original_alpha = alpha;
        let original_beta  = beta;
        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        let pidx = usize::from(!is_maximizing);

        // Null-move pruning: temporarily pass the turn without placing a stone.
        if allow_null_move && depth >= NULL_MOVE_R + 1 {
            let old_turn  = board.turn;
            let old_hash  = board.zobrist_hash;
            board.turn         = current_player.opponent();
            board.zobrist_hash ^= NULL_MOVE_HASH_XOR;

            let prune = if is_maximizing {
                let s = self.minimax(board, depth - NULL_MOVE_R - 1, beta - 1, beta, false, ai_player, false);
                s >= beta
            } else {
                let s = self.minimax(board, depth - NULL_MOVE_R - 1, alpha, alpha + 1, true, ai_player, false);
                s <= alpha
            };

            board.turn         = old_turn;
            board.zobrist_hash = old_hash;

            if prune {
                return if is_maximizing { beta } else { alpha };
            }
        }

        let mut moves = get_priority_moves(board, current_player);
        if moves.is_empty() {
            return 0;
        }

        // Move ordering: TT move → killers → history sort.
        let mut insert_pos = 0;
        if let Some(tt_move) = self.tt.get_best_move(hash, hash2) {
            if let Some(pos) = moves.iter().position(|&m| m == tt_move) {
                moves.swap(0, pos);
                insert_pos = 1;
            }
        }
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
        {
            let history = &self.history;
            moves[insert_pos..].sort_unstable_by(|&(ax, ay), &(bx, by)| {
                history[pidx][bx][by].cmp(&history[pidx][ax][ay])
            });
        }

        let mut best_move_found: Option<(usize, usize)> = None;

        let value = if is_maximizing {
            let mut max_value = i32::MIN;
            for (move_idx, &(x, y)) in moves.iter().enumerate() {
                let xi = x as i32;
                let yi = y as i32;
                let old_local  = heuristic::local_scores(board, xi, yi);
                let old_cap    = heuristic::local_capturable(board, xi, yi);
                let old_threat = heuristic::local_threat_counts(board, xi, yi);
                let undo = board.make_move(x, y, current_player);
                heuristic::update_cache(board, xi, yi, old_local);
                heuristic::update_capturable_cache(board, xi, yi, old_cap);
                heuristic::update_threat_cache(board, xi, yi, old_threat);

                let v = if move_idx == 0 {
                    self.minimax(board, depth - 1, alpha, beta, false, ai_player, true)
                } else {
                    let nw = self.minimax(board, depth - 1, alpha, alpha + 1, false, ai_player, true);
                    if nw > alpha && nw < beta {
                        self.minimax(board, depth - 1, alpha, beta, false, ai_player, true)
                    } else {
                        nw
                    }
                };

                board.undo_move(&undo);

                if v > max_value {
                    max_value = v;
                    best_move_found = Some((x, y));
                }
                if v > alpha {
                    alpha = v;
                }
                if beta <= alpha {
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
                let xi = x as i32;
                let yi = y as i32;
                let old_local  = heuristic::local_scores(board, xi, yi);
                let old_cap    = heuristic::local_capturable(board, xi, yi);
                let old_threat = heuristic::local_threat_counts(board, xi, yi);
                let undo = board.make_move(x, y, current_player);
                heuristic::update_cache(board, xi, yi, old_local);
                heuristic::update_capturable_cache(board, xi, yi, old_cap);
                heuristic::update_threat_cache(board, xi, yi, old_threat);

                let v = if move_idx == 0 {
                    self.minimax(board, depth - 1, alpha, beta, true, ai_player, true)
                } else {
                    let nw = self.minimax(board, depth - 1, beta - 1, beta, true, ai_player, true);
                    if nw < beta && nw > alpha {
                        self.minimax(board, depth - 1, alpha, beta, true, ai_player, true)
                    } else {
                        nw
                    }
                };

                board.undo_move(&undo);

                if v < min_value {
                    min_value = v;
                    best_move_found = Some((x, y));
                }
                if v < beta {
                    beta = v;
                }
                if beta <= alpha {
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

    fn quiescence_search(
        &mut self,
        board: &mut Board,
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

        if is_maximizing {
            if stand_pat >= beta { return beta; }
            if stand_pat > alpha { alpha = stand_pat; }
        } else {
            if stand_pat <= alpha { return alpha; }
            if stand_pat < beta  { beta = stand_pat; }
        }

        let current_player = if is_maximizing { ai_player } else { ai_player.opponent() };
        let tactical = get_tactical_moves(board, current_player);
        if tactical.is_empty() {
            return stand_pat;
        }

        if is_maximizing {
            let mut max_value = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let xi = x as i32;
                let yi = y as i32;
                let old_local  = heuristic::local_scores(board, xi, yi);
                let old_cap    = heuristic::local_capturable(board, xi, yi);
                let old_threat = heuristic::local_threat_counts(board, xi, yi);
                let undo = board.make_move(x, y, current_player);
                heuristic::update_cache(board, xi, yi, old_local);
                heuristic::update_capturable_cache(board, xi, yi, old_cap);
                heuristic::update_threat_cache(board, xi, yi, old_threat);

                let score = self.quiescence_search(board, alpha, beta, max_depth - 1, false, ai_player);
                board.undo_move(&undo);

                if score > max_value { max_value = score; }
                if score > alpha { alpha = score; }
                if beta <= alpha { break; }
            }
            max_value
        } else {
            let mut min_value = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let xi = x as i32;
                let yi = y as i32;
                let old_local  = heuristic::local_scores(board, xi, yi);
                let old_cap    = heuristic::local_capturable(board, xi, yi);
                let old_threat = heuristic::local_threat_counts(board, xi, yi);
                let undo = board.make_move(x, y, current_player);
                heuristic::update_cache(board, xi, yi, old_local);
                heuristic::update_capturable_cache(board, xi, yi, old_cap);
                heuristic::update_threat_cache(board, xi, yi, old_threat);

                let score = self.quiescence_search(board, alpha, beta, max_depth - 1, true, ai_player);
                board.undo_move(&undo);

                if score < min_value { min_value = score; }
                if score < beta { beta = score; }
                if beta <= alpha { break; }
            }
            min_value
        }
    }
}
