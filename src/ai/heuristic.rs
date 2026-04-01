use crate::board::*;

/// Pattern scores — distinguished by number of open ends (0, 1, or 2)
const SCORE_FIVE: i32 = 100_000;
const SCORE_FOUR_OPEN: i32 = 50_000; // Both ends free → win in 1 regardless
const SCORE_FOUR_CLOSED: i32 = 8_000; // One end free → win in 1 if not blocked
const SCORE_THREE_OPEN: i32 = 5_000; // Both ends free → creates double threat
const SCORE_THREE_CLOSED: i32 = 200; // One end free → easily blocked
const SCORE_TWO_OPEN: i32 = 100;
const SCORE_TWO_CLOSED: i32 = 10;

// ── Incremental cache helpers ──────────────────────────────────────────────

/// Index into board.score_cache for a player (Black=0, White=1).
#[inline]
fn cache_idx(player: Cell) -> usize {
    match player {
        Cell::Black => 0,
        _ => 1,
    }
}

/// Run scores for `player` within a window of ±5 cells from (lx, ly) in each
/// of the 4 directions.  Only run-starts inside the window are counted, but
/// `evaluate_run` already filters non-starts via the `is_line_start` guard, so
/// each run is counted at most once.  Any run whose start falls outside the
/// window cannot be affected by a move at (lx, ly) (runs are ≤5 stones long).
pub fn eval_player_around(board: &Board, lx: i32, ly: i32, player: Cell) -> i32 {
    let mut score = 0;
    for &(dx, dy) in &DIRECTIONS {
        for offset in -5i32..=5 {
            let sx = lx + offset * dx;
            let sy = ly + offset * dy;
            if !Board::in_bounds(sx, sy) {
                continue;
            }
            if board.cells[sy as usize][sx as usize] != player {
                continue;
            }
            score += evaluate_run(board, sx, sy, dx, dy, player);
        }
    }
    score
}

/// Full-board scan to initialise the score cache.  Call once per search at the
/// root position; all descendant nodes are updated incrementally afterwards.
pub fn init_score_cache(board: &mut Board) {
    board.score_cache[0] = evaluate_player(board, Cell::Black);
    board.score_cache[1] = evaluate_player(board, Cell::White);
    board.score_cache_valid = true;
}

/// Capture the local run scores around (lx, ly) *before* a move is made.
/// Must be called with the board in its pre-move state.
pub fn local_scores(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    [
        eval_player_around(board, lx, ly, Cell::Black),
        eval_player_around(board, lx, ly, Cell::White),
    ]
}

/// Update the score cache after a move was placed at (lx, ly).
/// `old_local` must come from `local_scores` called *before* `make_move`.
pub fn update_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_black = eval_player_around(board, lx, ly, Cell::Black);
    let new_white = eval_player_around(board, lx, ly, Cell::White);
    board.score_cache[0] += new_black - old_local[0];
    board.score_cache[1] += new_white - old_local[1];
}

// ── Threat structures ──────────────────────────────────────────────────────

struct ThreatCount {
    fours_open: i32,
    fours_closed: i32,
    threes_open: i32,
}

/// Evaluate a board position from the perspective of `player`.
///
/// Uses `board.score_cache` when valid (maintained incrementally by
/// `update_cache` in minimax), falling back to a full board scan otherwise.
pub fn evaluate_position(board: &Board, player: Cell) -> i32 {
    let opponent = player.opponent();
    let pidx = cache_idx(player);
    let oidx = 1 - pidx;

    // Prefer the O(window) incremental value; fall back to O(board) full scan.
    let (player_score, opponent_score) = if board.score_cache_valid {
        (board.score_cache[pidx], board.score_cache[oidx])
    } else {
        (evaluate_player(board, player), evaluate_player(board, opponent))
    };

    // Exponential capture score: each additional pair is worth much more than the last.
    // At 4 pairs (one away from winning) the bonus is already very large.
    let capture_score = capture_pair_score(board.captures(player));
    let opp_capture_score = capture_pair_score(board.captures(opponent));

    // Count how many of my stones are at immediate capture risk (pairs that
    // the opponent can flank in a single move). is_capturable() is defined in
    // board.rs and already handles all 4 directions × 2 orientations.
    let my_at_risk = count_capturable_stones(board, player) / 2; // pairs
    let capture_risk_penalty = my_at_risk * 400;

    // Count opponent pairs I can capture on my next move — capture opportunity.
    let opp_at_risk = count_capturable_stones(board, opponent) / 2;
    let capture_opportunity = opp_at_risk * 400;

    let opponent_threats = detect_critical_threats(board, opponent);
    let defense_penalty = opponent_threats * 25_000;

    // Bonus for holding 2+ simultaneous threats the opponent cannot all block
    let player_threat_counts = count_threats(board, player);
    let double_bonus = double_threat_bonus(&player_threat_counts);

    // Penalty for opponent double-threats against us
    let opp_threat_counts = count_threats(board, opponent);
    let double_penalty = double_threat_bonus(&opp_threat_counts);

    player_score - (opponent_score * 12 / 10)
        + capture_score - opp_capture_score
        + capture_opportunity - capture_risk_penalty
        - defense_penalty
        + double_bonus
        - double_penalty
}

/// Exponential score for captured pairs (0-5 pairs, 5 = win).
/// Each additional pair is worth roughly 3× more than the previous one.
fn capture_pair_score(pairs: u8) -> i32 {
    match pairs {
        0 => 0,
        1 => 300,
        2 => 900,
        3 => 2_500,
        4 => 8_000,
        _ => SCORE_FIVE, // 5 pairs = 10 stones = win
    }
}

/// Count how many stones of `player` are capturable by the opponent on the next move.
/// Each vulnerable pair contributes 2 to the count; divide by 2 to get pairs.
fn count_capturable_stones(board: &Board, player: Cell) -> i32 {
    let mut count = 0i32;
    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] == player && board.is_capturable(x, y) {
                count += 1;
            }
        }
    }
    count
}

/// Count distinct open/half-open threats by category, each run counted once.
fn count_threats(board: &Board, player: Cell) -> ThreatCount {
    let mut fours_open = 0i32;
    let mut fours_closed = 0i32;
    let mut threes_open = 0i32;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] != player {
                continue;
            }
            let xi = x as i32;
            let yi = y as i32;

            for &(dx, dy) in &DIRECTIONS {
                let prev_x = xi - dx;
                let prev_y = yi - dy;
                let is_line_start = !Board::in_bounds(prev_x, prev_y)
                    || board.cells[prev_y as usize][prev_x as usize] != player;

                if !is_line_start {
                    continue;
                }

                let count = board.count_consecutive(xi, yi, dx, dy, player);

                let left_open = Board::in_bounds(prev_x, prev_y)
                    && board.cells[prev_y as usize][prev_x as usize] == Cell::Empty;

                let end_x = xi + count * dx;
                let end_y = yi + count * dy;
                let right_open = Board::in_bounds(end_x, end_y)
                    && board.cells[end_y as usize][end_x as usize] == Cell::Empty;

                let open_ends = left_open as i32 + right_open as i32;

                match (count, open_ends) {
                    (4, 2) => fours_open += 1,
                    (4, 1) => fours_closed += 1,
                    (3, 2) => threes_open += 1,
                    _ => {}
                }
            }
        }
    }

    ThreatCount {
        fours_open,
        fours_closed,
        threes_open,
    }
}

/// Bonus for simultaneous threats that the opponent cannot all block in one move.
fn double_threat_bonus(t: &ThreatCount) -> i32 {
    // 2+ open-fours → both winning squares can't be covered simultaneously
    if t.fours_open >= 2 {
        return 45_000;
    }
    // Open-four + any other active threat → opponent forced to cover the four,
    // leaving the other threat uncontested
    if t.fours_open >= 1 && (t.fours_closed >= 1 || t.threes_open >= 1) {
        return 40_000;
    }
    // 2+ open-threes → opponent blocks one, the other becomes an open-four next turn
    if t.threes_open >= 2 {
        return 20_000;
    }
    // Open-three + closed-four → still requires two blocking moves
    if t.threes_open >= 1 && t.fours_closed >= 1 {
        return 10_000;
    }
    0
}

/// Evaluate all runs for a player, counting each run exactly once
fn evaluate_player(board: &Board, player: Cell) -> i32 {
    let mut score = 0i32;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] == player {
                for &(dx, dy) in &DIRECTIONS {
                    score += evaluate_run(board, x as i32, y as i32, dx, dy, player);
                }
            }
        }
    }

    score
}

/// Score a consecutive run starting at (x,y) in direction (dx,dy).
/// Returns 0 if (x,y) is not the first stone of the run (avoids double-counting).
fn evaluate_run(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> i32 {
    // Skip if not the start of the run
    let prev_x = x - dx;
    let prev_y = y - dy;
    if Board::in_bounds(prev_x, prev_y)
        && board.cells[prev_y as usize][prev_x as usize] == player
    {
        return 0;
    }

    // Count consecutive stones
    let mut count = 0i32;
    let mut cx = x;
    let mut cy = y;
    while Board::in_bounds(cx, cy) && board.cells[cy as usize][cx as usize] == player {
        count += 1;
        cx += dx;
        cy += dy;
    }

    // Left end: cell just before the run
    let left_open = Board::in_bounds(prev_x, prev_y)
        && board.cells[prev_y as usize][prev_x as usize] == Cell::Empty;

    // Right end: cell just after the run
    let right_open =
        Board::in_bounds(cx, cy) && board.cells[cy as usize][cx as usize] == Cell::Empty;

    let open_ends = left_open as i32 + right_open as i32;

    match (count, open_ends) {
        (n, _) if n >= 5 => SCORE_FIVE,
        (4, 2) => SCORE_FOUR_OPEN,
        (4, 1) => SCORE_FOUR_CLOSED,
        (3, 2) => SCORE_THREE_OPEN,
        (3, 1) => SCORE_THREE_CLOSED,
        (2, 2) => SCORE_TWO_OPEN,
        (2, 1) => SCORE_TWO_CLOSED,
        _ => 0,
    }
}

/// Detect open/half-open threats (3+ aligned) for a player.
/// Only threats with at least one open end are counted — closed threats are not real threats.
fn detect_critical_threats(board: &Board, player: Cell) -> i32 {
    let mut threats = 0;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] != player {
                continue;
            }
            let xi = x as i32;
            let yi = y as i32;

            for &(dx, dy) in &DIRECTIONS {
                let prev_x = xi - dx;
                let prev_y = yi - dy;
                let is_line_start = !Board::in_bounds(prev_x, prev_y)
                    || board.cells[prev_y as usize][prev_x as usize] != player;

                if !is_line_start {
                    continue;
                }

                let consecutive = board.count_consecutive(xi, yi, dx, dy, player);
                if consecutive < 3 {
                    continue;
                }

                let left_open = Board::in_bounds(prev_x, prev_y)
                    && board.cells[prev_y as usize][prev_x as usize] == Cell::Empty;

                let end_x = xi + consecutive * dx;
                let end_y = yi + consecutive * dy;
                let right_open = Board::in_bounds(end_x, end_y)
                    && board.cells[end_y as usize][end_x as usize] == Cell::Empty;

                let open_ends = left_open as i32 + right_open as i32;

                // Closed threats (0 open ends) are already contained — ignore them
                if open_ends >= 1 {
                    threats += (consecutive - 2) * open_ends;
                }
            }
        }
    }

    threats
}

/// Quick tactical score for a move (used for move ordering).
///
/// Combines offensive value (playing here for self) and defensive value
/// (blocking what the opponent would gain by playing here).  Defensive value
/// is weighted at 90 % so an equally good offensive move is preferred, but a
/// critical block is never buried below a weak attack.
pub fn quick_move_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let attack = directional_score(board, x, y, player);
    let defense = directional_score(board, x, y, player.opponent());

    // Centrality bonus
    let xi = x as i32;
    let yi = y as i32;
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    let centrality = (20 - distance) * 10;

    attack + defense * 9 / 10 + centrality
}

/// Compute the raw alignment score for `player` placing at (x, y).
/// Scans all 4 directions and scores the run that would result.
fn directional_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let mut score = 0;
    let xi = x as i32;
    let yi = y as i32;

    for &(dx, dy) in &DIRECTIONS {
        let mut count_pos = 0i32;
        for i in 1..5 {
            let nx = xi + dx * i;
            let ny = yi + dy * i;
            if Board::in_bounds(nx, ny) && board.cells[ny as usize][nx as usize] == player {
                count_pos += 1;
            } else {
                break;
            }
        }
        let mut count_neg = 0i32;
        for i in 1..5 {
            let nx = xi - dx * i;
            let ny = yi - dy * i;
            if Board::in_bounds(nx, ny) && board.cells[ny as usize][nx as usize] == player {
                count_neg += 1;
            } else {
                break;
            }
        }

        let total = 1 + count_pos + count_neg;

        let left_x = xi - (count_neg + 1) * dx;
        let left_y = yi - (count_neg + 1) * dy;
        let left_open = Board::in_bounds(left_x, left_y)
            && board.cells[left_y as usize][left_x as usize] == Cell::Empty;

        let right_x = xi + (count_pos + 1) * dx;
        let right_y = yi + (count_pos + 1) * dy;
        let right_open = Board::in_bounds(right_x, right_y)
            && board.cells[right_y as usize][right_x as usize] == Cell::Empty;

        let open_ends = left_open as i32 + right_open as i32;

        score += match (total, open_ends) {
            (n, _) if n >= 5 => 1_000_000,
            (4, 2) => SCORE_FOUR_OPEN,
            (4, 1) => SCORE_FOUR_CLOSED,
            (3, 2) => SCORE_THREE_OPEN,
            (3, 1) => SCORE_THREE_CLOSED,
            (2, 2) => SCORE_TWO_OPEN,
            (2, 1) => SCORE_TWO_CLOSED,
            _ => 0,
        };
    }
    score
}
