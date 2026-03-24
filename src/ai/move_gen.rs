use crate::board::*;
use crate::rules::is_valid_move;
use super::heuristic;

const MAX_CANDIDATES: usize = 10;

/// Generate candidate moves sorted by tactical score
pub fn get_candidate_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let candidates = board.find_nearby_moves(2);

    if candidates.is_empty() {
        return vec![(BOARD_SIZE / 2, BOARD_SIZE / 2)];
    }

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

    scored.sort_by(|a, b| b.1.cmp(&a.1));

    scored
        .into_iter()
        .take(MAX_CANDIDATES)
        .map(|(pos, _)| pos)
        .collect()
}

/// Score a move based on tactical criteria
pub fn score_move_tactically(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let mut score = 0;
    let xi = x as i32;
    let yi = y as i32;

    let mut b = board.clone();
    let undo = b.make_move(x, y, player);

    // 1. Immediate win by alignment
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
        if b.count_consecutive(xi, yi, dx, dy, player) == 4 {
            score += 50_000;
        }
    }

    // 4. Threats of 3
    for &(dx, dy) in &DIRECTIONS {
        if b.count_consecutive(xi, yi, dx, dy, player) == 3 {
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

    get_candidate_moves(board, player)
}

/// Find moves that immediately win
pub fn find_winning_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let mut winning = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates {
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

/// Find moves that create threats of `target_length`
pub fn find_threat_moves(board: &Board, player: Cell, target_length: i32) -> Vec<(usize, usize)> {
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
pub fn get_tactical_moves(board: &Board, player: Cell) -> Vec<(usize, usize)> {
    let mut tactical = Vec::new();
    let candidates = board.find_nearby_moves(2);

    for (x, y) in candidates.into_iter().take(30) {
        let mut b = board.clone();
        let undo = b.make_move(x, y, player);

        let mut is_tactical = !undo.captured.is_empty();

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
