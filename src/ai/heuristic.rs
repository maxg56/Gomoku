use std::sync::OnceLock;

use crate::board::*;

/// Pattern scores — distinguished by number of open ends (0, 1, or 2)
const SCORE_FIVE: i32 = 100_000;
const SCORE_FOUR_OPEN: i32 = 50_000; // Both ends free → win in 1 regardless
const SCORE_FOUR_CLOSED: i32 = 8_000; // One end free → win in 1 if not blocked
const SCORE_THREE_OPEN: i32 = 5_000; // Both ends free → creates double threat
const SCORE_THREE_CLOSED: i32 = 200; // One end free → easily blocked
const SCORE_TWO_OPEN: i32 = 100;
const SCORE_TWO_CLOSED: i32 = 10;

// ── Lookup table for 5-cell window patterns ────────────────────────────────
//
// A 5-cell window is encoded as a base-3 number:
//   cell i → digit i (least-significant first)
//   0 = empty, 1 = player stone, 2 = opponent stone (or wall)
// There are 3^5 = 243 distinct patterns.
//
// Score is determined by the longest consecutive run of player stones and how
// many open ends the run has *within* the window boundary:
//   - Run of 4 in a 5-cell window always has exactly 1 open end inside the
//     window. An open four on the board generates 2 such windows, so
//     2 × 25_000 ≈ SCORE_FOUR_OPEN; a closed four generates 1 window.
//   - Run of 3 with 2 open ends = "01110" scores SCORE_THREE_OPEN directly.

static PATTERN_TABLE: OnceLock<[i32; 243]> = OnceLock::new();

fn build_pattern_entry(idx: usize) -> i32 {
    // Decode 5 cells from base-3 index (cell 0 = units digit).
    let mut cells = [0u8; 5];
    let mut tmp = idx;
    for c in &mut cells {
        *c = (tmp % 3) as u8;
        tmp /= 3;
    }

    // Any opponent stone blocks the window entirely.
    if cells.iter().any(|&c| c == 2) {
        return 0;
    }

    // Find the longest consecutive run of player stones (value 1).
    let mut best_run = 0usize;
    let mut best_start = 0usize;
    let mut run = 0usize;
    let mut cur_start = 0usize;
    for i in 0..5 {
        if cells[i] == 1 {
            if run == 0 {
                cur_start = i;
            }
            run += 1;
            if run > best_run {
                best_run = run;
                best_start = cur_start;
            }
        } else {
            run = 0;
        }
    }

    if best_run == 0 {
        return 0;
    }

    let run_end = best_start + best_run;
    // Open end = there is at least one empty cell between the run and the
    // window boundary on that side.
    let left_open = best_start > 0;
    let right_open = run_end < 5;
    let open_ends = left_open as i32 + right_open as i32;

    match (best_run, open_ends) {
        (5, _) => SCORE_FIVE,
        // Run of 4: only open_ends == 1 is possible in a 5-cell window.
        // Value chosen so that open four (2 windows) ≈ SCORE_FOUR_OPEN.
        (4, _) => 25_000,
        (3, 2) => SCORE_THREE_OPEN,
        (3, 1) => SCORE_THREE_CLOSED,
        (2, 2) => SCORE_TWO_OPEN,
        (2, 1) => SCORE_TWO_CLOSED,
        _ => 0,
    }
}

fn get_pattern_table() -> &'static [i32; 243] {
    PATTERN_TABLE.get_or_init(|| {
        let mut table = [0i32; 243];
        for idx in 0..243 {
            table[idx] = build_pattern_entry(idx);
        }
        table
    })
}

/// Encode a 5-cell window starting at (sx, sy) in direction (dx, dy) for `player`.
#[inline]
fn window_key(board: &Board, sx: i32, sy: i32, dx: i32, dy: i32, player: Cell) -> usize {
    let mut key = 0usize;
    let mut mult = 1usize;
    for i in 0..5i32 {
        let nx = sx + dx * i;
        let ny = sy + dy * i;
        let cell = board.cells[ny as usize][nx as usize];
        let enc: usize = if cell == player {
            1
        } else if cell == Cell::Empty {
            0
        } else {
            2
        };
        key += enc * mult;
        mult *= 3;
    }
    key
}

/// Score one 5-cell window, applying the "capture breaks alignment" rule:
/// a SCORE_FIVE window is downgraded to SCORE_FOUR_OPEN if any stone in the
/// run is immediately capturable by the opponent.
#[inline]
fn score_window(board: &Board, sx: i32, sy: i32, dx: i32, dy: i32, player: Cell) -> i32 {
    let table = get_pattern_table();
    let key = window_key(board, sx, sy, dx, dy, player);
    let ws = table[key];
    if ws >= SCORE_FIVE {
        let capturable = (0..5i32).any(|i| {
            let nx = (sx + dx * i) as usize;
            let ny = (sy + dy * i) as usize;
            board.cells[ny][nx] == player && board.is_capturable(nx, ny)
        });
        if capturable {
            SCORE_FOUR_OPEN
        } else {
            ws
        }
    } else {
        ws
    }
}

// ── Incremental cache helpers ──────────────────────────────────────────────

/// Index into board.score_cache for a player (Black=0, White=1).
#[inline]
fn cache_idx(player: Cell) -> usize {
    match player {
        Cell::Black => 0,
        _ => 1,
    }
}

/// Sum scores for all 5-cell windows in each direction that pass through
/// (lx, ly) for `player`.  A window that includes (lx, ly) can start at
/// offsets 0..=4 behind (lx, ly) along the direction.
pub fn eval_player_around(board: &Board, lx: i32, ly: i32, player: Cell) -> i32 {
    let mut score = 0i32;
    for &(dx, dy) in &DIRECTIONS {
        for back in 0..5i32 {
            let sx = lx - back * dx;
            let sy = ly - back * dy;
            if !Board::check_bounds(sx, sy, dx, dy, 5) {
                continue;
            }
            score += score_window(board, sx, sy, dx, dy, player);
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

/// Capture the local window scores around (lx, ly) *before* a move is made.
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
    // the opponent can flank in a single move). Use the incremental cache when
    // available to avoid an O(board) scan on every node.
    let (my_capturable, opp_capturable) = if board.capturable_cache_valid {
        (board.capturable_cache[pidx], board.capturable_cache[oidx])
    } else {
        (count_capturable_stones(board, player), count_capturable_stones(board, opponent))
    };
    let my_at_risk = my_capturable / 2; // pairs
    let capture_risk_penalty = my_at_risk * 400;

    // Count opponent pairs I can capture on my next move — capture opportunity.
    let opp_at_risk = opp_capturable / 2;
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
/// Full O(board) scan — only called from `init_capturable_cache`.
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

/// Radius around a move within which `is_capturable` status can change.
/// Placed stone at P → flanks stones ≤3 away. Captures ≤2 from P → affect
/// stones ≤3 from them → max total distance = 5.
const CAPTURABLE_RADIUS: i32 = 5;

/// Count capturable stones of each player within CAPTURABLE_RADIUS of (cx, cy).
/// Returns [black_count, white_count].
fn capturable_in_area(board: &Board, cx: i32, cy: i32) -> [i32; 2] {
    let mut counts = [0i32; 2];
    let mut seen = [[false; BOARD_SIZE]; BOARD_SIZE];
    for dy in -CAPTURABLE_RADIUS..=CAPTURABLE_RADIUS {
        for dx in -CAPTURABLE_RADIUS..=CAPTURABLE_RADIUS {
            let nx = cx + dx;
            let ny = cy + dy;
            if !Board::in_bounds(nx, ny) {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            if seen[uy][ux] {
                continue;
            }
            seen[uy][ux] = true;
            let cell = board.cells[uy][ux];
            if cell == Cell::Empty {
                continue;
            }
            if board.is_capturable(ux, uy) {
                counts[if cell == Cell::Black { 0 } else { 1 }] += 1;
            }
        }
    }
    counts
}

/// Full-board initialisation of the capturable cache. Call once per search at root.
pub fn init_capturable_cache(board: &mut Board) {
    board.capturable_cache[0] = count_capturable_stones(board, Cell::Black);
    board.capturable_cache[1] = count_capturable_stones(board, Cell::White);
    board.capturable_cache_valid = true;
}

/// Capture the local capturable counts around (lx, ly) *before* a move is made.
/// Must be called with the board in its pre-move state.
pub fn local_capturable(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    capturable_in_area(board, lx, ly)
}

/// Update the capturable cache after a move was placed at (lx, ly).
/// `old_local` must come from `local_capturable` called *before* `make_move`.
pub fn update_capturable_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_local = capturable_in_area(board, lx, ly);
    board.capturable_cache[0] = (board.capturable_cache[0] + new_local[0] - old_local[0]).max(0);
    board.capturable_cache[1] = (board.capturable_cache[1] + new_local[1] - old_local[1]).max(0);
    board.capturable_cache_valid = true;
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

/// Evaluate all 5-cell windows for `player`, scanning every valid starting
/// position in each of the 4 directions.  Each window is scored via the
/// precomputed PATTERN_TABLE with the "capture breaks alignment" correction.
fn evaluate_player(board: &Board, player: Cell) -> i32 {
    let mut score = 0i32;
    for &(dx, dy) in &DIRECTIONS {
        for sy in 0..BOARD_SIZE as i32 {
            for sx in 0..BOARD_SIZE as i32 {
                if !Board::check_bounds(sx, sy, dx, dy, 5) {
                    continue;
                }
                score += score_window(board, sx, sy, dx, dy, player);
            }
        }
    }
    score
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
