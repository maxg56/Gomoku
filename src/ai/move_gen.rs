use crate::board::*;
use crate::rules::is_valid_move;
use super::heuristic;

const MAX_CANDIDATES: usize = 10;

/// Generate candidate moves sorted by tactical score.
pub fn get_candidate_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let candidates = board.find_nearby_moves(2);
    if candidates.is_empty() {
        return vec![(BOARD_SIZE / 2, BOARD_SIZE / 2)];
    }

    let valid: Vec<(usize, usize)> = candidates
        .into_iter()
        .filter(|&(x, y)| is_valid_move(board, x, y, player))
        .collect();

    if valid.is_empty() {
        return vec![];
    }

    let mut scored: Vec<((usize, usize), i32)> = valid
        .into_iter()
        .map(|(x, y)| {
            let score = score_move_tactically(board, x, y, player);
            ((x, y), score)
        })
        .collect();

    scored.sort_by(|a, b| b.1.cmp(&a.1));
    scored.into_iter().take(MAX_CANDIDATES).map(|(pos, _)| pos).collect()
}

/// Score a move tactically using make/undo on the shared mutable board.
fn score_move_tactically(board: &mut Board, x: usize, y: usize, player: Cell) -> i32 {
    let xi = x as i32;
    let yi = y as i32;
    let quick = heuristic::quick_move_score(board, x, y, player) / 10;

    let undo = board.make_move(x, y, player);
    let mut score = quick;

    // Immediate win by alignment
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) >= 5 {
            score += 1_000_000;
            break;
        }
    }
    if board.captures(player) >= 5 {
        score += 1_000_000;
    }

    let captured_count = undo.captured.len();
    if captured_count > 0 {
        score += captured_count as i32 * 5_000;
    }
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) == 4 {
            score += 50_000;
        }
    }
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) == 3 {
            score += 2_000;
        }
    }

    board.undo_move(&undo);
    score
}

/// Get priority moves (winning, blocking, threatening). All moves are valid.
pub fn get_priority_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let opponent = player.opponent();

    let winning = find_winning_moves(board, player);
    if !winning.is_empty() {
        return winning;
    }

    let blocking = find_winning_moves(board, opponent);
    if !blocking.is_empty() {
        return blocking;
    }

    let threats4 = find_threat_moves(board, player, 4);
    let defense4 = find_threat_moves(board, opponent, 4);
    if !threats4.is_empty() || !defense4.is_empty() {
        let mut combined = threats4;
        for m in defense4 {
            if !combined.contains(&m) {
                combined.push(m);
            }
        }
        return combined;
    }

    let threats3 = find_threat_moves(board, player, 3);
    if !threats3.is_empty() {
        return threats3.into_iter().take(5).collect();
    }

    get_candidate_moves(board, player)
}

/// Find moves that immediately win. Only returns valid moves.
pub fn find_winning_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let mut winning = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates {
        if !is_valid_move(board, x, y, player) {
            continue;
        }
        let undo = board.make_move(x, y, player);
        let xi = x as i32;
        let yi = y as i32;
        let mut is_winning = false;
        for &(dx, dy) in &DIRECTIONS {
            if board.count_consecutive(xi, yi, dx, dy, player) >= 5 {
                is_winning = true;
                break;
            }
        }
        if !is_winning && board.captures(player) >= 5 {
            is_winning = true;
        }
        board.undo_move(&undo);
        if is_winning {
            winning.push((x, y));
        }
    }
    winning
}

/// Find moves that create threats of `target_length`. Only returns valid moves.
pub fn find_threat_moves(board: &mut Board, player: Cell, target_length: i32) -> Vec<(usize, usize)> {
    let mut threats = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates.into_iter().take(50) {
        if !is_valid_move(board, x, y, player) {
            continue;
        }
        let undo = board.make_move(x, y, player);
        let xi = x as i32;
        let yi = y as i32;
        let mut creates_threat = false;
        for &(dx, dy) in &DIRECTIONS {
            if board.count_consecutive(xi, yi, dx, dy, player) >= target_length {
                creates_threat = true;
                break;
            }
        }
        board.undo_move(&undo);
        if creates_threat {
            threats.push((x, y));
        }
    }
    threats
}

/// Get only tactical moves (captures and 4-threats) for quiescence search.
pub fn get_tactical_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let candidates = board.find_nearby_moves(2);
    let mut tactical: Vec<((usize, usize), i32)> = Vec::new();

    for (x, y) in candidates.into_iter().take(30) {
        if !is_valid_move(board, x, y, player) {
            continue;
        }
        let undo = board.make_move(x, y, player);
        let xi = x as i32;
        let yi = y as i32;
        let captures = undo.captured.len();
        let mut max_line = 0i32;
        for &(dx, dy) in &DIRECTIONS {
            let len = board.count_consecutive(xi, yi, dx, dy, player);
            if len > max_line {
                max_line = len;
            }
        }
        let is_win = max_line >= 5 || board.captures(player) >= 5;
        board.undo_move(&undo);

        if captures > 0 || max_line >= 4 {
            let score = if is_win {
                1_000_000
            } else {
                captures as i32 * 10_000 + max_line * 1_000
            };
            tactical.push(((x, y), score));
        }
    }

    tactical.sort_by(|a, b| b.1.cmp(&a.1));
    tactical.into_iter().map(|(pos, _)| pos).collect()
}
