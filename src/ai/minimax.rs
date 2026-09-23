use std::time::Instant;

use super::heuristic;
use super::move_gen::{
    get_priority_moves, get_priority_moves_with_width, get_tactical_moves, DEEP_CANDIDATES,
    MAX_CANDIDATES,
};
use super::transposition::{NodeType, TranspositionTable};
use crate::board::*;
use crate::rules::{check_victory_fast, last_move_in_five, Victory};

const ASPIRATION_INIT_DELTA: i32 = 50;
const ASPIRATION_MAX_DELTA: i32 = 2000;
const MAX_KILLER_DEPTH: usize = 30;
const NULL_MOVE_R: i32 = 2;
/// Nodes at a ply up to this one keep `MAX_CANDIDATES` quiet moves, deeper
/// nodes `DEEP_CANDIDATES` (issue #10).
const FULL_WIDTH_PLIES: i32 = 0;
const NULL_MOVE_HASH_XOR: u64 = 0x9E3779B97F4A7C15;
/// XORed into both TT keys when searching for White. Scores are stored from
/// `ai_player`'s point of view and the evaluation is not antisymmetric, so an
/// instance used for both colours (hotseat suggestions, self-play) must never
/// read back an entry written for the other colour (issue #12).
const PERSPECTIVE_KEY_WHITE: (u64, u64) = (0xD1B54A32D192ED03, 0x8CB92BA72F3D8DD7);

/// Bounds and best result of an interior node while its children are searched.
struct NodeState {
    alpha: i32,
    beta: i32,
    best: i32,
    best_move: Option<(usize, usize)>,
    searched: usize,
}

pub struct MinimaxAI {
    pub max_depth: i32,
    pub time_limit_ms: u64,
    start_time: Instant,
    nodes_evaluated: u64,
    tt: TranspositionTable,
    killers: [[Option<(usize, usize)>; 2]; MAX_KILLER_DEPTH],
    history: [[[i32; BOARD_SIZE]; BOARD_SIZE]; 2],
    /// Set as soon as the time (or node) budget is exceeded. Sticky for the
    /// rest of the search: every node on the path back to the root sees it and
    /// skips its TT store, so partial results never reach the table (issue #12).
    aborted: bool,
    /// Optional node budget (tests use it for deterministic aborts).
    node_limit: u64,
    /// XOR mask applied to the board hashes for TT access (see `PERSPECTIVE_KEY_WHITE`).
    tt_key: (u64, u64),
    /// Nominal depth of the current iterative-deepening iteration (the ply of
    /// a node is `iter_depth - depth`).
    iter_depth: i32,
    pub reached_depth: i32,
    pub last_search_time_ms: u64,
    pub last_nodes: u64,
    /// Score of the last completed iteration, from the mover's point of view.
    pub last_score: i32,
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
            aborted: false,
            node_limit: u64::MAX,
            tt_key: (0, 0),
            iter_depth: 0,
            reached_depth: 0,
            last_search_time_ms: 0,
            last_nodes: 0,
            last_score: 0,
        }
    }

    /// Abort the search after `limit` nodes (in addition to the time limit).
    #[cfg(test)]
    pub fn set_node_limit(&mut self, limit: u64) {
        self.node_limit = limit;
    }

    #[cfg(test)]
    pub(crate) fn tt(&self) -> &TranspositionTable {
        &self.tt
    }

    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        let mut root = board.clone();
        // Boards built by editing `cells` directly may carry a stale hash.
        root.recompute_hash();
        heuristic::init_score_cache(&mut root);
        heuristic::init_capturable_cache(&mut root);
        heuristic::init_threat_cache(&mut root);

        let player = root.turn;
        self.tt_key = if player == Cell::White {
            PERSPECTIVE_KEY_WHITE
        } else {
            (0, 0)
        };
        let moves = get_priority_moves(&mut root, player);

        if moves.is_empty() {
            return (BOARD_SIZE / 2, BOARD_SIZE / 2);
        }

        self.iterative_deepening(&mut root, &moves, player)
    }

    fn reset_search(&mut self) {
        self.start_time = Instant::now();
        self.nodes_evaluated = 0;
        self.aborted = false;
        self.tt.new_search();
        self.killers = [[None; 2]; MAX_KILLER_DEPTH];
        self.history = [[[0; BOARD_SIZE]; BOARD_SIZE]; 2];
        self.reached_depth = 0;
    }

    /// Returns true once the time or node budget is exhausted, and latches
    /// `self.aborted` so the rest of the search unwinds without storing.
    #[inline]
    fn check_abort(&mut self) -> bool {
        if !self.aborted
            && (self.nodes_evaluated > self.node_limit
                || self.start_time.elapsed().as_millis() as u64 > self.time_limit_ms)
        {
            self.aborted = true;
        }
        self.aborted
    }

    /// Record a beta/alpha cutoff: update killers and history tables.
    #[inline]
    fn update_cutoff_heuristics(&mut self, d: usize, x: usize, y: usize, pidx: usize, depth: i32) {
        if d < MAX_KILLER_DEPTH {
            let mv = (x, y);
            if self.killers[d][0] != Some(mv) {
                self.killers[d][1] = self.killers[d][0];
                self.killers[d][0] = Some(mv);
            }
        }
        self.history[pidx][x][y] += depth * depth;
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

        'outer: for depth in 1..=self.max_depth {
            if self.start_time.elapsed().as_millis() as u64 + 50 > self.time_limit_ms {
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
                if self.check_abort() {
                    break 'outer;
                }

                match self.search_at_depth(board, &ordered_moves, depth, player, alpha, beta) {
                    None => break 'outer,
                    Some((mv, score)) => {
                        if delta > 0 && score <= alpha {
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                (alpha, beta, delta) = (i32::MIN, i32::MAX, 0);
                            } else {
                                alpha = prev_score.unwrap().saturating_sub(delta);
                            }
                        } else if delta > 0 && score >= beta {
                            delta = delta.saturating_mul(2);
                            if delta >= ASPIRATION_MAX_DELTA {
                                (alpha, beta, delta) = (i32::MIN, i32::MAX, 0);
                            } else {
                                beta = prev_score.unwrap().saturating_add(delta);
                            }
                        } else {
                            if !self.aborted {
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
        #[cfg(feature = "debug")]
        eprintln!(
            "  Depth: {} | Time: {}ms | Nodes: {} | TT hits: {} ({:.1}%)",
            self.reached_depth,
            self.last_search_time_ms,
            self.nodes_evaluated,
            self.tt.hits,
            self.tt.hits as f64 / self.nodes_evaluated.max(1) as f64 * 100.0,
        );

        self.last_score = prev_score.unwrap_or(0);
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
        self.iter_depth = depth;
        let mut best_move = moves[0];
        let mut best_value = i32::MIN;

        for &(x, y) in moves {
            if self.check_abort() {
                return None;
            }

            let undo = heuristic::make_move_with_caches(board, x, y, player);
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

        if self.aborted {
            return None;
        }
        Some((best_move, best_value))
    }

    #[allow(clippy::too_many_arguments)]
    fn minimax(
        &mut self,
        board: &mut Board,
        depth: i32,
        alpha: i32,
        beta: i32,
        is_maximizing: bool,
        ai_player: Cell,
        allow_null_move: bool,
    ) -> i32 {
        self.nodes_evaluated += 1;

        if self.check_abort() {
            // The value is irrelevant: `aborted` makes every caller discard it.
            return 0;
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

        let hash = board.zobrist_hash ^ self.tt_key.0;
        let hash2 = board.zobrist_hash2 ^ self.tt_key.1;
        if let Some(cached) = self.tt.lookup(hash, hash2, depth, alpha, beta) {
            return cached;
        }

        let original_alpha = alpha;
        let original_beta = beta;
        let current_player = if is_maximizing {
            ai_player
        } else {
            ai_player.opponent()
        };
        let pidx = usize::from(!is_maximizing);

        // Null-move pruning: skip a turn to get a cheap lower/upper bound.
        // Not after a breakable five: passing would hide the forced capture.
        let five_to_break = last_move_in_five(board);
        if allow_null_move && depth > NULL_MOVE_R && !five_to_break {
            let old_turn = board.turn;
            let old_hash = board.zobrist_hash;
            board.turn = current_player.opponent();
            board.zobrist_hash ^= NULL_MOVE_HASH_XOR;

            let prune = if is_maximizing {
                self.minimax(
                    board,
                    depth - NULL_MOVE_R - 1,
                    beta - 1,
                    beta,
                    false,
                    ai_player,
                    false,
                ) >= beta
            } else {
                self.minimax(
                    board,
                    depth - NULL_MOVE_R - 1,
                    alpha,
                    alpha + 1,
                    true,
                    ai_player,
                    false,
                ) <= alpha
            };

            board.turn = old_turn;
            board.zobrist_hash = old_hash;

            if self.aborted {
                return 0;
            }
            if prune {
                return if is_maximizing { beta } else { alpha };
            }
        }

        let d = depth as usize;
        let mut node = NodeState {
            alpha,
            beta,
            best: if is_maximizing { i32::MIN } else { i32::MAX },
            best_move: None,
            searched: 0,
        };

        // Staged move generation (issue #10): the TT move is the best or
        // cutting move an earlier search found at this very position, i.e. one
        // of the moves `get_priority_moves` returns here, so it is searched
        // before generating the others; a cutoff on it skips move generation.
        // Not after a breakable five: the move list then depends on
        // `last_move`, which the hash does not cover.
        let tt_move = self
            .tt
            .get_best_move(hash, hash2)
            .filter(|&(x, y)| board.cells[y][x] == Cell::Empty && !five_to_break);
        let mut cut = false;
        if let Some(mv) = tt_move {
            cut = self.search_child(board, mv, depth, is_maximizing, ai_player, &mut node);
        }

        if !cut {
            let width = if self.iter_depth - depth <= FULL_WIDTH_PLIES {
                MAX_CANDIDATES
            } else {
                DEEP_CANDIDATES
            };
            let mut moves = get_priority_moves_with_width(board, current_player, width);
            if let Some(mv) = tt_move {
                moves.retain(|&m| m != mv);
            }
            if moves.is_empty() && node.searched == 0 {
                return 0;
            }

            // Move ordering: killers → history sort (the TT move went first).
            let mut insert_pos = 0;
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
            let history = &self.history;
            moves[insert_pos..].sort_unstable_by(|&(ax, ay), &(bx, by)| {
                history[pidx][bx][by].cmp(&history[pidx][ax][ay])
            });

            for mv in moves {
                if self.search_child(board, mv, depth, is_maximizing, ai_player, &mut node) {
                    cut = true;
                    break;
                }
            }
        }
        if cut {
            if let Some((x, y)) = node.best_move {
                self.update_cutoff_heuristics(d, x, y, pidx, depth);
            }
        }
        let value = node.best;
        let best_move_found = node.best_move;

        // A timeout inside this subtree makes `value` meaningless: never store it.
        if self.aborted {
            return value;
        }

        let node_type = if value >= original_beta {
            NodeType::LowerBound
        } else if value <= original_alpha {
            NodeType::UpperBound
        } else {
            NodeType::Exact
        };
        self.tt
            .store(hash, hash2, depth, value, node_type, best_move_found);
        value
    }

    /// Search one child of an interior node with PVS (full window for the
    /// first child, null window + re-search for the others) and fold its value
    /// into `node`. Returns true on a beta (or alpha) cutoff.
    fn search_child(
        &mut self,
        board: &mut Board,
        (x, y): (usize, usize),
        depth: i32,
        is_maximizing: bool,
        ai_player: Cell,
        node: &mut NodeState,
    ) -> bool {
        let current_player = if is_maximizing {
            ai_player
        } else {
            ai_player.opponent()
        };
        let (alpha, beta) = (node.alpha, node.beta);
        let child_max = !is_maximizing;
        let undo = heuristic::make_move_with_caches(board, x, y, current_player);
        let v = if node.searched == 0 {
            self.minimax(board, depth - 1, alpha, beta, child_max, ai_player, true)
        } else {
            let (nw_alpha, nw_beta) = if is_maximizing {
                (alpha, alpha + 1)
            } else {
                (beta - 1, beta)
            };
            let nw = self.minimax(
                board,
                depth - 1,
                nw_alpha,
                nw_beta,
                child_max,
                ai_player,
                true,
            );
            if nw > alpha && nw < beta {
                self.minimax(board, depth - 1, alpha, beta, child_max, ai_player, true)
            } else {
                nw
            }
        };
        board.undo_move(&undo);
        node.searched += 1;

        if is_maximizing {
            if v > node.best {
                node.best = v;
                node.best_move = Some((x, y));
            }
            node.alpha = node.alpha.max(v);
        } else {
            if v < node.best {
                node.best = v;
                node.best_move = Some((x, y));
            }
            node.beta = node.beta.min(v);
        }
        if node.beta <= node.alpha {
            // The cutoff move is the one just searched.
            node.best_move = Some((x, y));
            return true;
        }
        false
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

        if self.check_abort() || max_depth <= 0 {
            return stand_pat;
        }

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

        let current_player = if is_maximizing {
            ai_player
        } else {
            ai_player.opponent()
        };
        let tactical = get_tactical_moves(board, current_player);
        if tactical.is_empty() {
            return stand_pat;
        }

        if is_maximizing {
            let mut best = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let undo = heuristic::make_move_with_caches(board, x, y, current_player);
                let score =
                    self.quiescence_search(board, alpha, beta, max_depth - 1, false, ai_player);
                board.undo_move(&undo);
                if score > best {
                    best = score;
                }
                if score > alpha {
                    alpha = score;
                }
                if beta <= alpha {
                    break;
                }
            }
            best
        } else {
            let mut best = stand_pat;
            for &(x, y) in tactical.iter().take(5) {
                let undo = heuristic::make_move_with_caches(board, x, y, current_player);
                let score =
                    self.quiescence_search(board, alpha, beta, max_depth - 1, true, ai_player);
                board.undo_move(&undo);
                if score < best {
                    best = score;
                }
                if score < beta {
                    beta = score;
                }
                if beta <= alpha {
                    break;
                }
            }
            best
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quiet middle-game position built with `make_move` (Black to move).
    fn midgame() -> Board {
        let mut b = Board::new();
        for &(x, y) in &[
            (9, 9),
            (10, 10),
            (9, 10),
            (10, 9),
            (8, 11),
            (11, 8),
            (7, 9),
            (12, 12),
        ] {
            b.make_move(x, y, b.turn);
        }
        b
    }

    #[test]
    fn new_ai_does_not_allocate_tt() {
        let ai = MinimaxAI::new(10, 500);
        assert!(!ai.tt().is_allocated());
    }

    /// Issue #12: a node whose subtree was cut by the time/node budget must
    /// not be stored. Iteration `depth` is aborted a few nodes into the first
    /// root child, so no node of that iteration completes; the only nodes with
    /// remaining depth `depth - 1` are the root children, hence none may be in
    /// the table.
    #[test]
    fn tt_not_polluted_by_aborted_iteration() {
        const DEPTH: i32 = 5;
        let b = midgame();

        let mut reference = MinimaxAI::new(DEPTH - 1, 600_000);
        let reference_move = reference.get_best_move(&b);
        let nodes_before_last_iteration = reference.last_nodes;

        // Sanity check: a complete iteration does store root children at DEPTH - 1.
        let mut full = MinimaxAI::new(DEPTH, 600_000);
        full.get_best_move(&b);
        assert_eq!(full.reached_depth, DEPTH);
        assert!(full.tt().count_depth(DEPTH - 1) > 0);

        let mut cut = MinimaxAI::new(DEPTH, 600_000);
        cut.set_node_limit(nodes_before_last_iteration + 5);
        let mv = cut.get_best_move(&b);
        assert_eq!(
            cut.reached_depth,
            DEPTH - 1,
            "last iteration must be aborted"
        );
        assert_eq!(
            cut.tt().count_depth(DEPTH - 1),
            0,
            "an aborted node was stored in the TT"
        );
        // The aborted iteration is discarded: result equals the reference one.
        assert_eq!(mv, reference_move);
    }

    /// Issue #49: in quiescence, Black (to move, with a four) facing a
    /// breakable white five must not count on completing its own five, which
    /// loses to the older white one. Breaking the five only delays: White
    /// refills the hole.
    #[test]
    fn quiescence_does_not_complete_a_five_against_a_pending_one() {
        let mut b = Board::new();
        for &(x, y) in &[(5, 9), (6, 9), (7, 9), (8, 9), (7, 10), (2, 15)] {
            b.cells[y][x] = Cell::White;
        }
        for &(x, y) in &[(7, 11), (3, 15), (4, 15), (5, 15), (6, 15)] {
            b.cells[y][x] = Cell::Black;
        }
        b.recompute_hash();
        b.make_move(0, 18, Cell::Black);
        b.make_move(9, 9, Cell::White);
        heuristic::init_score_cache(&mut b);
        heuristic::init_capturable_cache(&mut b);
        heuristic::init_threat_cache(&mut b);

        let mut ai = MinimaxAI::new(10, 600_000);
        ai.reset_search();
        let v = ai.quiescence_search(&mut b, -i32::MAX, i32::MAX, 3, true, Cell::Black);
        assert!(v < 0, "Black is lost here, quiescence says {v}");
    }

    /// Issue #12: a single instance used for both colours (hotseat
    /// suggestions) must give the same answer as a fresh instance.
    #[test]
    fn same_ai_for_black_then_white_is_consistent() {
        let before = midgame();
        let black_move = MinimaxAI::new(4, 600_000).get_best_move(&before);
        let mut after = before.clone();
        after.make_move(black_move.0, black_move.1, Cell::Black);
        assert_eq!(after.turn, Cell::White);

        let mut fresh = MinimaxAI::new(4, 600_000);
        let fresh_move = fresh.get_best_move(&after);
        let fresh_score = fresh.last_score;

        let mut shared = MinimaxAI::new(4, 600_000);
        shared.get_best_move(&before); // fills the TT from Black's perspective
        let shared_move = shared.get_best_move(&after);
        assert_eq!(shared_move, fresh_move);
        assert_eq!(shared.last_score, fresh_score);
    }
}
