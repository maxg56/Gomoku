use std::collections::HashMap;
use std::time::Instant;

use crate::board::*;
use crate::rules::{check_victory_fast, is_valid_move, Victory};
use super::heuristic;

const MAX_CANDIDATES: usize = 10;

/// Transposition table entry
#[derive(Clone)]
struct TTEntry {
    depth: i32,
    value: i32,
}

pub struct MinimaxAI {
    pub max_depth: i32,
    pub time_limit_ms: u64,
    start_time: Instant,
    nodes_evaluated: u64,
    tt_hits: u64,
    transposition_table: HashMap<u64, TTEntry>,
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
            tt_hits: 0,
            transposition_table: HashMap::new(),
            reached_depth: 0,
            last_search_time_ms: 0,
            last_nodes: 0,
        }
    }

    /// Get the best move for the current player
    pub fn get_best_move(&mut self, board: &Board) -> (usize, usize) {
        self.reset_search();

        let player = board.turn;

        // Priority moves: winning or critical defense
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

    fn reset_search(&mut self) {
        self.start_time = Instant::now();
        self.nodes_evaluated = 0;
        self.tt_hits = 0;
        self.transposition_table.clear();
        self.reached_depth = 0;
    }

    fn is_timeout(&self) -> bool {
        self.start_time.elapsed().as_millis() as u64 > self.time_limit_ms
    }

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

        let tt_rate = if self.nodes_evaluated > 0 {
            self.tt_hits as f64 / self.nodes_evaluated as f64 * 100.0
        } else {
            0.0
        };

        eprintln!(
            "  Depth: {} | Time: {}ms | Nodes: {} | TT hits: {} ({:.1}%)",
            self.reached_depth, self.last_search_time_ms, self.nodes_evaluated, self.tt_hits, tt_rate
        );

        best_move
    }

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

        // Terminal conditions
        let victory = check_victory_fast(board);
        if victory != Victory::None {
            return match victory {
                Victory::Win(w) if w == ai_player => 10_000 + depth,
                Victory::Win(_) => -10_000 - depth,
                Victory::None => 0,
            };
        }

        if depth <= 0 || self.is_timeout() {
            if depth == 0 {
                return self.quiescence_search(board, alpha, beta, 3, ai_player);
            }
            return heuristic::evaluate_position(board, ai_player);
        }

        // Transposition table lookup
        let hash = board.zobrist_hash;
        if let Some(entry) = self.transposition_table.get(&hash) {
            if entry.depth >= depth {
                self.tt_hits += 1;
                return entry.value;
            }
        }

        let current_player = if is_maximizing {
            ai_player
        } else {
            ai_player.opponent()
        };

        let moves = get_candidate_moves(board, current_player);

        let value = if is_maximizing {
            let mut max_value = i32::MIN;
            for &(x, y) in &moves {
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                let value = self.minimax(&b, depth - 1, alpha, beta, false, ai_player);
                b.undo_move(&undo);
                max_value = max_value.max(value);
                alpha = alpha.max(value);
                if beta <= alpha {
                    break;
                }
            }
            max_value
        } else {
            let mut min_value = i32::MAX;
            for &(x, y) in &moves {
                let mut b = board.clone();
                let undo = b.make_move(x, y, current_player);
                let value = self.minimax(&b, depth - 1, alpha, beta, true, ai_player);
                b.undo_move(&undo);
                min_value = min_value.min(value);
                beta = beta.min(value);
                if beta <= alpha {
                    break;
                }
            }
            min_value
        };

        // Store in transposition table
        self.transposition_table.insert(hash, TTEntry { depth, value });

        value
    }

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

        // Only look at tactical moves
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

/// Generate candidate moves sorted by tactical score
fn get_candidate_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let candidates = board.find_nearby_moves(2);

    if candidates.is_empty() {
        return vec![(BOARD_SIZE / 2, BOARD_SIZE / 2)];
    }

    // Filter valid moves and score them
    let mut scored: Vec<((usize, usize), i32)> = candidates
        .into_iter()
        .filter(|&(x, y)| is_valid_move(board, x, y, player))
        .map(|(x, y)| {
            let score = score_move_tactically(board, x, y, player);
            ((x, y), score)
        })
        .collect();

    if scored.is_empty() {
        return vec![(BOARD_SIZE / 2, BOARD_SIZE / 2)];
    }

    // Sort by score descending
    scored.sort_by(|a, b| b.1.cmp(&a.1));

    scored
        .into_iter()
        .take(MAX_CANDIDATES)
        .map(|(pos, _)| pos)
        .collect()
}

/// Score a move based on tactical criteria
fn score_move_tactically(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let mut score = 0;
    let xi = x as i32;
    let yi = y as i32;

    // Simulate the move
    let mut b = board.clone();
    let undo = b.make_move(x, y, player);

    // 1. Immediate win
    for &(dx, dy) in &DIRECTIONS {
        if b.count_consecutive(xi, yi, dx, dy, player) >= 5 {
            score += 1_000_000;
            break;
        }
    }

    // Win by captures
    if b.captures(player) >= 5 {
        score += 1_000_000;
    }

    // 2. Captures
    let captured_count = undo.captured.len();
    if captured_count > 0 {
        score += captured_count as i32 * 5_000;
    }

    // 3. Threats of 4
    for &(dx, dy) in &DIRECTIONS {
        let consecutive = b.count_consecutive(xi, yi, dx, dy, player);
        if consecutive == 4 {
            score += 50_000;
        }
    }

    // 4. Threats of 3
    for &(dx, dy) in &DIRECTIONS {
        let consecutive = b.count_consecutive(xi, yi, dx, dy, player);
        if consecutive == 3 {
            score += 2_000;
        }
    }

    // 5. Centrality
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    score += (20 - distance) * 10;

    // 6. Quick heuristic
    score += heuristic::quick_move_score(board, x, y, player) / 10;

    b.undo_move(&undo);
    score
}

/// Get priority moves (winning, blocking, threatening)
fn get_priority_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let opponent = player.opponent();

    // 1. Winning moves
    let winning = find_winning_moves(board, player);
    if !winning.is_empty() {
        return winning;
    }

    // 2. Block opponent winning moves
    let blocking = find_winning_moves(board, opponent);
    if !blocking.is_empty() {
        return blocking;
    }

    // 3. Create 4-in-a-row threats
    let threats4 = find_threat_moves(board, player, 4);
    if !threats4.is_empty() {
        return threats4;
    }

    // 4. Block opponent 4-in-a-row
    let defense4 = find_threat_moves(board, opponent, 4);
    if !defense4.is_empty() {
        return defense4;
    }

    // 5. Create 3-in-a-row threats
    let threats3 = find_threat_moves(board, player, 3);
    if !threats3.is_empty() {
        return threats3.into_iter().take(5).collect();
    }

    // Fall back to candidates
    get_candidate_moves(board, player)
}

/// Find moves that immediately win
fn find_winning_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let mut winning = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates {
        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let mut is_winning = false;

        // Win by alignment
        for &(dx, dy) in &DIRECTIONS {
            if b.count_consecutive(x as i32, y as i32, dx, dy, player) >= 5 {
                is_winning = true;
                break;
            }
        }

        // Win by captures
        if !is_winning && b.captures(player) >= 5 {
            is_winning = true;
        }

        b.undo_move(&undo);

        if is_winning {
            winning.push((x, y));
        }
    }
    winning
}

/// Find moves that create threats of `target_length`
fn find_threat_moves(board: &Board, player: Cell, target_length: i32) -> Vec<(usize, usize)> {
    let mut threats = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates.into_iter().take(50) {
        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let mut creates_threat = false;
        for &(dx, dy) in &DIRECTIONS {
            if b.count_consecutive(x as i32, y as i32, dx, dy, player) >= target_length {
                creates_threat = true;
                break;
            }
        }

        b.undo_move(&undo);

        if creates_threat {
            threats.push((x, y));
        }
    }
    threats
}

/// Get only tactical moves (captures and 4-threats) for quiescence search
fn get_tactical_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let mut tactical = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates.into_iter().take(30) {
        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let mut is_tactical = false;

        // Capture
        if !undo.captured.is_empty() {
            is_tactical = true;
        }

        // 4+ threat
        if !is_tactical {
            for &(dx, dy) in &DIRECTIONS {
                if b.count_consecutive(x as i32, y as i32, dx, dy, player) >= 4 {
                    is_tactical = true;
                    break;
                }
            }
        }

        b.undo_move(&undo);

        if is_tactical {
            tactical.push((x, y));
        }
    }
    tactical
}
