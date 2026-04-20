use crate::board::*;
use crate::rules::is_valid_move;
use super::heuristic;

const MAX_CANDIDATES: usize = 10;

/// Generate candidate moves sorted by tactical score.
///
/// Uses a single board clone shared across all scoring calls instead of
/// cloning once per candidate.
pub fn get_candidate_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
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

    // Single clone reused for all make/undo scoring calls.
    let mut board_work = board.clone();
    let mut scored: Vec<((usize, usize), i32)> = valid
        .into_iter()
        .map(|(x, y)| {
            let score = score_move_tactically(&mut board_work, x, y, player);
            ((x, y), score)
        })
        .collect();

    scored.sort_by(|a, b| b.1.cmp(&a.1));

    scored
        .into_iter()
        .take(MAX_CANDIDATES)
        .map(|(pos, _)| pos)
        .collect()
}

/// Score a move tactically using make/undo on a shared mutable board.
///
/// `quick_move_score` is computed BEFORE `make_move` (it operates on the
/// board without the stone placed), then the stone is placed for alignment
/// and capture scoring, then undone.
fn score_move_tactically(board: &mut Board, x: usize, y: usize, player: Cell) -> i32 {
    let xi = x as i32;
    let yi = y as i32;

    // Compute on original board (no stone placed yet).
    let quick = heuristic::quick_move_score(board, x, y, player) / 10;

    let undo = board.make_move(x, y, player);

    let mut score = quick;

    // 1. Immediate win by alignment
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) >= 5 {
            score += 1_000_000;
            break;
        }
    }

    // Win by captures
    if board.captures(player) >= 5 {
        score += 1_000_000;
    }

    // 2. Captures made by this move
    let captured_count = undo.captured.len();
    if captured_count > 0 {
        score += captured_count as i32 * 5_000;
    }

    // 3. Threats of 4
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) == 4 {
            score += 50_000;
        }
    }

    // 4. Threats of 3
    for &(dx, dy) in &DIRECTIONS {
        if board.count_consecutive(xi, yi, dx, dy, player) == 3 {
            score += 2_000;
        }
    }

    board.undo_move(&undo);
    score
}

/// Get priority moves (winning, blocking, threatening).
///
/// All returned moves are guaranteed valid (no double-three violations).
pub fn get_priority_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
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

    // 3+4. Create 4-in-a-row threats and/or block opponent 4-in-a-row.
    // Evaluated together so the minimax can choose between attack and defense
    // when both sides have 4-threats simultaneously.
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

    // 5. Create 3-in-a-row threats
    let threats3 = find_threat_moves(board, player, 3);
    if !threats3.is_empty() {
        return threats3.into_iter().take(5).collect();
    }

    get_candidate_moves(board, player)
}

/// Find moves that immediately win. Only returns valid moves.
pub fn find_winning_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let mut winning = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates {
        if !is_valid_move(board, x, y, player) {
            continue;
        }

        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let mut is_winning = false;

        for &(dx, dy) in &DIRECTIONS {
            if b.count_consecutive(x as i32, y as i32, dx, dy, player) >= 5 {
                is_winning = true;
                break;
            }
        }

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

/// Find moves that create threats of `target_length`. Only returns valid moves.
pub fn find_threat_moves(board: &Board, player: Cell, target_length: i32) -> Vec<(usize, usize)> {
    let mut threats = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates.into_iter().take(50) {
        if !is_valid_move(board, x, y, player) {
            continue;
        }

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

/// Get only tactical moves (captures and 4-threats) for quiescence search.
///
/// Results are filtered for validity and sorted by tactical score so the
/// quiescence search sees the most critical moves first.
pub fn get_tactical_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let candidates = board.find_nearby_moves(2);
    let mut tactical: Vec<((usize, usize), i32)> = Vec::new();

    for (x, y) in candidates.into_iter().take(30) {
        if !is_valid_move(board, x, y, player) {
            continue;
        }

        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let captures = undo.captured.len();
        let mut max_line = 0i32;
        for &(dx, dy) in &DIRECTIONS {
            let len = b.count_consecutive(x as i32, y as i32, dx, dy, player);
            if len > max_line {
                max_line = len;
            }
        }

        b.undo_move(&undo);

        if captures > 0 || max_line >= 4 {
            // Score: wins first, then captures, then long lines.
            let score = if max_line >= 5 || b.captures(player) >= 5 {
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
