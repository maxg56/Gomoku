//! Original (pre-issue-#10) move generator, kept as a test oracle: the
//! optimised `move_gen` must return exactly the same moves, in the same order.
//! Behaviour changes are made here too, in the same straightforward
//! make/undo style (issues #48, #50, #51).

use super::heuristic;
use crate::board::*;
use crate::rules::{
    check_victory_fast, has_five_around, is_valid_move_reference as is_valid_move,
    last_move_in_five, Victory,
};

const MAX_CANDIDATES: usize = 10;
/// Number of own 3-threats kept at a node (ranked by tactical score, not scan order).
const MAX_THREE_THREATS: usize = 5;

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

    scored.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    scored
        .into_iter()
        .take(MAX_CANDIDATES)
        .map(|(pos, _)| pos)
        .collect()
}

/// Score a move tactically using make/undo on the shared mutable board.
fn score_move_tactically(board: &mut Board, x: usize, y: usize, player: Cell) -> i32 {
    let xi = x as i32;
    let yi = y as i32;
    let quick = heuristic::quick_move_score(board, x, y, player) / 10;

    let undo = board.make_move(x, y, player);
    let mut score = quick;

    // Immediate win by alignment
    if max_line_through(board, xi, yi, player) >= 5 || board.captures(player) >= 5 {
        score += 1_000_000;
    }

    let captured_count = undo.captured.len();
    if captured_count > 0 {
        score += captured_count as i32 * 5_000;
    }
    for &(dx, dy) in &DIRECTIONS {
        match board.best_window_count(xi, yi, dx, dy, player) {
            4 => score += 50_000,
            3 => score += 2_000,
            _ => {}
        }
    }

    board.undo_move(&undo);
    score
}

/// Get priority moves (winning, blocking, threatening). All moves are valid.
pub fn get_priority_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let opponent = player.opponent();

    // The opponent just completed a (breakable) five: only a capture that
    // breaks it avoids losing, so search those first and only.
    let breaking = find_five_breaking_moves(board, player);
    if !breaking.is_empty() {
        return breaking;
    }

    // Only the fives / 5th pairs that win at once are exclusive (issue #50).
    // A five or a 5th pair is always legal: no legality test for either side.
    let (winning, fives): (Vec<_>, Vec<_>) = fives_and_fifth_pairs(board, player)
        .into_iter()
        .partition(|&(x, y)| {
            let undo = board.make_move(x, y, player);
            let win = check_victory_fast(board) == Victory::Win(player);
            board.undo_move(&undo);
            win
        });
    if !winning.is_empty() {
        return winning;
    }

    // Blocks are the opponent's threat cells, but the side to move plays them.
    let mut blocking = fives_and_fifth_pairs(board, opponent);
    blocking.retain(|&(x, y)| is_valid_move(board, x, y, player));
    // Captures after which a cell no longer completes a five (issue #51).
    let opp_fives = scan_candidates(board, opponent, |b, x, y, p| {
        max_line_through(b, x as i32, y as i32, p) >= 5
    });
    if !opp_fives.is_empty() {
        for (x, y) in board.find_nearby_moves(2) {
            if blocking.contains(&(x, y)) {
                continue;
            }
            let undo = board.make_move(x, y, player);
            let breaks = !undo.captured.is_empty()
                && opp_fives.iter().any(|&(fx, fy)| {
                    if (fx, fy) == (x, y) {
                        return false;
                    }
                    let u = board.make_move(fx, fy, opponent);
                    let line = max_line_through(board, fx as i32, fy as i32, opponent);
                    board.undo_move(&u);
                    line < 5
                });
            board.undo_move(&undo);
            if breaks {
                blocking.push((x, y));
            }
        }
    }
    if !blocking.is_empty() {
        for m in fives {
            if !blocking.contains(&m) {
                blocking.push(m);
            }
        }
        return blocking;
    }

    let threats4 = find_threat_moves(board, player, 4);
    let mut defense4 = find_threat_moves(board, opponent, 4);
    defense4.retain(|&(x, y)| is_valid_move(board, x, y, player));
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
        return top_by_tactical_score(board, threats3, player, MAX_THREE_THREATS);
    }

    get_candidate_moves(board, player)
}

/// Keep the `n` best moves of `moves` according to `score_move_tactically`.
fn top_by_tactical_score(
    board: &mut Board,
    moves: Vec<(usize, usize)>,
    player: Cell,
    n: usize,
) -> Vec<(usize, usize)> {
    let mut scored: Vec<((usize, usize), i32)> = moves
        .into_iter()
        .map(|(x, y)| ((x, y), score_move_tactically(board, x, y, player)))
        .collect();
    scored.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    scored.into_iter().take(n).map(|(pos, _)| pos).collect()
}

/// Filter candidates that satisfy `pred` after the move is applied.
///
/// Every nearby cell is examined: truncating `find_nearby_moves` by scan order
/// silently dropped threats at the bottom of the board (issue #7). To keep a full
/// scan cheap, the predicate (make/undo + a few line reads) runs first and the
/// expensive `is_valid_move` (board clone + double-three scan) only runs on the
/// handful of cells that pass it.
fn scan_candidates(
    board: &mut Board,
    player: Cell,
    pred: impl Fn(&Board, usize, usize, Cell) -> bool,
) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    for (x, y) in board.find_nearby_moves(2) {
        let undo = board.make_move(x, y, player);
        let ok = pred(board, x, y, player);
        board.undo_move(&undo);
        if ok && is_valid_move(board, x, y, player) {
            result.push((x, y));
        }
    }
    result
}

/// Longest consecutive line of `player` through `(x, y)`, counted in both directions.
fn max_line_through(board: &Board, x: i32, y: i32, player: Cell) -> i32 {
    DIRECTIONS
        .iter()
        .map(|&(dx, dy)| board.count_line_through(x, y, dx, dy, player))
        .max()
        .unwrap_or(0)
}

/// Best unblocked 5-window through `(x, y)` over all directions (sees broken shapes).
fn max_window_through(board: &Board, x: i32, y: i32, player: Cell) -> i32 {
    DIRECTIONS
        .iter()
        .map(|&(dx, dy)| board.best_window_count(x, y, dx, dy, player))
        .max()
        .unwrap_or(0)
}

/// Captures that break the five the opponent just completed (endgame capture
/// rule), or win by reaching 5 pairs. Empty when the last move made no five,
/// so the common case costs only a few line reads.
fn find_five_breaking_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let opponent = player.opponent();
    let Some((lx, ly)) = board.last_move else {
        return Vec::new();
    };
    if board.cells[ly][lx] != opponent || !last_move_in_five(board) {
        return Vec::new();
    }
    let mut result = Vec::new();
    for (x, y) in board.find_nearby_moves(2) {
        let undo = board.make_move(x, y, player);
        let broken = !undo.captured.is_empty()
            && (board.captures(player) >= 5 || !has_five_around(board, lx, ly, opponent));
        board.undo_move(&undo);
        // Capturing moves are always legal (exempt from the double-three rule).
        if broken {
            result.push((x, y));
        }
    }
    result
}

/// Cells where `player` makes a five or reaches 5 pairs (always legal moves).
fn fives_and_fifth_pairs(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    for (x, y) in board.find_nearby_moves(2) {
        let undo = board.make_move(x, y, player);
        let win =
            max_line_through(board, x as i32, y as i32, player) >= 5 || board.captures(player) >= 5;
        board.undo_move(&undo);
        if win {
            result.push((x, y));
        }
    }
    result
}

pub fn find_winning_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    scan_candidates(board, player, |b, x, y, p| {
        max_line_through(b, x as i32, y as i32, p) >= 5 || b.captures(p) >= 5
    })
}

pub fn find_threat_moves(
    board: &mut Board,
    player: Cell,
    target_length: i32,
) -> Vec<(usize, usize)> {
    scan_candidates(board, player, |b, x, y, p| {
        max_window_through(b, x as i32, y as i32, p) >= target_length
    })
}

/// Get only tactical moves (captures and 4-threats) for quiescence search,
/// best first. All nearby cells are scanned (see `scan_candidates`).
pub fn get_tactical_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let mut tactical: Vec<((usize, usize), i32)> = Vec::new();

    for (x, y) in board.find_nearby_moves(2) {
        let undo = board.make_move(x, y, player);
        let xi = x as i32;
        let yi = y as i32;
        let captures = undo.captured.len();
        let max_line = max_window_through(board, xi, yi, player);
        let is_win = max_line_through(board, xi, yi, player) >= 5 || board.captures(player) >= 5;
        board.undo_move(&undo);

        if (captures > 0 || max_line >= 4) && is_valid_move(board, x, y, player) {
            let score = if is_win {
                1_000_000
            } else {
                captures as i32 * 10_000 + max_line * 1_000
            };
            tactical.push(((x, y), score));
        }
    }

    tactical.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    tactical.into_iter().map(|(pos, _)| pos).collect()
}
