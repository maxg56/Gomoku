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

static PATTERN_TABLE: OnceLock<[i32; 243]> = OnceLock::new();

fn build_pattern_entry(idx: usize) -> i32 {
    let mut cells = [0u8; 5];
    let mut tmp = idx;
    for c in &mut cells {
        *c = (tmp % 3) as u8;
        tmp /= 3;
    }

    if cells.iter().any(|&c| c == 2) {
        return 0;
    }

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
    let left_open = best_start > 0;
    let right_open = run_end < 5;
    let open_ends = left_open as i32 + right_open as i32;

    match (best_run, open_ends) {
        (5, _) => SCORE_FIVE,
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

/// Score one 5-cell window using a pre-fetched table reference (avoids OnceLock per call).
#[inline]
fn score_window_t(
    board: &Board,
    sx: i32,
    sy: i32,
    dx: i32,
    dy: i32,
    player: Cell,
    table: &[i32; 243],
) -> i32 {
    let key = window_key(board, sx, sy, dx, dy, player);
    let ws = table[key];
    if ws >= SCORE_FIVE {
        let capturable = (0..5i32).any(|i| {
            let nx = (sx + dx * i) as usize;
            let ny = (sy + dy * i) as usize;
            board.cells[ny][nx] == player && board.is_capturable(nx, ny)
        });
        if capturable { SCORE_FOUR_OPEN } else { ws }
    } else {
        ws
    }
}

// ── Incremental cache helpers ──────────────────────────────────────────────

#[inline]
fn cache_idx(player: Cell) -> usize {
    match player {
        Cell::Black => 0,
        _ => 1,
    }
}

/// Sum scores for all 5-cell windows that pass through (lx, ly) for `player`.
pub fn eval_player_around(board: &Board, lx: i32, ly: i32, player: Cell) -> i32 {
    let table = get_pattern_table();
    let mut score = 0i32;
    for &(dx, dy) in &DIRECTIONS {
        for back in 0..5i32 {
            let sx = lx - back * dx;
            let sy = ly - back * dy;
            if !Board::check_bounds(sx, sy, dx, dy, 5) {
                continue;
            }
            score += score_window_t(board, sx, sy, dx, dy, player, table);
        }
    }
    score
}

/// Full-board scan to initialise the score cache.
pub fn init_score_cache(board: &mut Board) {
    board.score_cache[0] = evaluate_player(board, Cell::Black);
    board.score_cache[1] = evaluate_player(board, Cell::White);
    board.score_cache_valid = true;
}

/// Capture the local window scores around (lx, ly) *before* a move is made.
pub fn local_scores(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    [
        eval_player_around(board, lx, ly, Cell::Black),
        eval_player_around(board, lx, ly, Cell::White),
    ]
}

/// Update the score cache after a move was placed at (lx, ly).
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

/// Scan the entire line passing through (cx, cy) in direction (dx, dy) and
/// count threats (run starts) for `player`.  Returns [fours_open, fours_closed, threes_open].
fn scan_line_threats(board: &Board, cx: i32, cy: i32, dx: i32, dy: i32, player: Cell) -> [i32; 3] {
    let mut fours_open = 0i32;
    let mut fours_closed = 0i32;
    let mut threes_open = 0i32;

    // Walk to the start of the line.
    let mut x = cx;
    let mut y = cy;
    while Board::in_bounds(x - dx, y - dy) {
        x -= dx;
        y -= dy;
    }

    while Board::in_bounds(x, y) {
        if board.cells[y as usize][x as usize] == player {
            let prev_x = x - dx;
            let prev_y = y - dy;
            let is_start = !Board::in_bounds(prev_x, prev_y)
                || board.cells[prev_y as usize][prev_x as usize] != player;

            if is_start {
                let count = board.count_consecutive(x, y, dx, dy, player);
                let left_open = Board::in_bounds(prev_x, prev_y)
                    && board.cells[prev_y as usize][prev_x as usize] == Cell::Empty;
                let end_x = x + count * dx;
                let end_y = y + count * dy;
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
        x += dx;
        y += dy;
    }

    [fours_open, fours_closed, threes_open]
}

/// Count threats for `player` on all 4 lines passing through (lx, ly).
/// Used for incremental threat cache updates (same locality principle as score cache).
fn count_threats_near(board: &Board, lx: i32, ly: i32, player: Cell) -> [i32; 3] {
    let mut result = [0i32; 3];
    for &(dx, dy) in &DIRECTIONS {
        let line = scan_line_threats(board, lx, ly, dx, dy, player);
        result[0] += line[0];
        result[1] += line[1];
        result[2] += line[2];
    }
    result
}

/// Full-board initialisation of the threat cache.  Call once per search at root.
pub fn init_threat_cache(board: &mut Board) {
    for pidx in 0..2 {
        let player = if pidx == 0 { Cell::Black } else { Cell::White };
        let tc = count_threats(board, player);
        board.threat_cache[pidx] = [tc.fours_open, tc.fours_closed, tc.threes_open];
    }
    board.threat_cache_valid = true;
}

/// Capture local threat counts around (lx, ly) *before* a move is made.
pub fn local_threat_counts(board: &Board, lx: i32, ly: i32) -> [[i32; 3]; 2] {
    [
        count_threats_near(board, lx, ly, Cell::Black),
        count_threats_near(board, lx, ly, Cell::White),
    ]
}

/// Update the threat cache after a move was placed at (lx, ly).
pub fn update_threat_cache(board: &mut Board, lx: i32, ly: i32, old_local: [[i32; 3]; 2]) {
    let new_black = count_threats_near(board, lx, ly, Cell::Black);
    let new_white = count_threats_near(board, lx, ly, Cell::White);
    for i in 0..3 {
        board.threat_cache[0][i] =
            (board.threat_cache[0][i] + new_black[i] - old_local[0][i]).max(0);
        board.threat_cache[1][i] =
            (board.threat_cache[1][i] + new_white[i] - old_local[1][i]).max(0);
    }
    board.threat_cache_valid = true;
}

// ── Capturable cache helpers ───────────────────────────────────────────────

/// Count how many stones of `player` are capturable by the opponent.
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

const CAPTURABLE_RADIUS: i32 = 5;

/// Count capturable stones of each player within CAPTURABLE_RADIUS of (cx, cy).
fn capturable_in_area(board: &Board, cx: i32, cy: i32) -> [i32; 2] {
    let mut counts = [0i32; 2];
    for dy in -CAPTURABLE_RADIUS..=CAPTURABLE_RADIUS {
        for dx in -CAPTURABLE_RADIUS..=CAPTURABLE_RADIUS {
            let nx = cx + dx;
            let ny = cy + dy;
            if !Board::in_bounds(nx, ny) {
                continue;
            }
            let (ux, uy) = (nx as usize, ny as usize);
            let cell = board.cells[uy][ux];
            if cell != Cell::Empty && board.is_capturable(ux, uy) {
                counts[if cell == Cell::Black { 0 } else { 1 }] += 1;
            }
        }
    }
    counts
}

/// Full-board initialisation of the capturable cache.
pub fn init_capturable_cache(board: &mut Board) {
    board.capturable_cache[0] = count_capturable_stones(board, Cell::Black);
    board.capturable_cache[1] = count_capturable_stones(board, Cell::White);
    board.capturable_cache_valid = true;
}

/// Capture local capturable counts around (lx, ly) *before* a move is made.
pub fn local_capturable(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    capturable_in_area(board, lx, ly)
}

/// Update the capturable cache after a move was placed at (lx, ly).
pub fn update_capturable_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_local = capturable_in_area(board, lx, ly);
    board.capturable_cache[0] = (board.capturable_cache[0] + new_local[0] - old_local[0]).max(0);
    board.capturable_cache[1] = (board.capturable_cache[1] + new_local[1] - old_local[1]).max(0);
    board.capturable_cache_valid = true;
}

/// Place a stone and update all three incremental caches atomically.
/// Returns the `MoveUndo` needed to reverse the move; caches are
/// automatically restored when `board.undo_move` is called on it.
pub fn make_move_with_caches(board: &mut Board, x: usize, y: usize, player: Cell) -> MoveUndo {
    let (xi, yi) = (x as i32, y as i32);
    let old_local  = local_scores(board, xi, yi);
    let old_cap    = local_capturable(board, xi, yi);
    let old_threat = local_threat_counts(board, xi, yi);
    let undo = board.make_move(x, y, player);
    update_cache(board, xi, yi, old_local);
    update_capturable_cache(board, xi, yi, old_cap);
    update_threat_cache(board, xi, yi, old_threat);
    undo
}

// ── Position evaluation ────────────────────────────────────────────────────

/// Evaluate a board position from the perspective of `player`.
pub fn evaluate_position(board: &Board, player: Cell) -> i32 {
    let opponent = player.opponent();
    let pidx = cache_idx(player);
    let oidx = 1 - pidx;

    let (player_score, opponent_score) = if board.score_cache_valid {
        (board.score_cache[pidx], board.score_cache[oidx])
    } else {
        (evaluate_player(board, player), evaluate_player(board, opponent))
    };

    let capture_score = capture_pair_score(board.captures(player));
    let opp_capture_score = capture_pair_score(board.captures(opponent));

    let (my_capturable, opp_capturable) = if board.capturable_cache_valid {
        (board.capturable_cache[pidx], board.capturable_cache[oidx])
    } else {
        (count_capturable_stones(board, player), count_capturable_stones(board, opponent))
    };
    let my_at_risk = my_capturable / 2;
    let capture_risk_penalty = my_at_risk * 400;
    let opp_at_risk = opp_capturable / 2;
    let capture_opportunity = opp_at_risk * 400;

    let (player_threat_counts, opp_threat_counts) = if board.threat_cache_valid {
        (
            ThreatCount {
                fours_open: board.threat_cache[pidx][0],
                fours_closed: board.threat_cache[pidx][1],
                threes_open: board.threat_cache[pidx][2],
            },
            ThreatCount {
                fours_open: board.threat_cache[oidx][0],
                fours_closed: board.threat_cache[oidx][1],
                threes_open: board.threat_cache[oidx][2],
            },
        )
    } else {
        (count_threats(board, player), count_threats(board, opponent))
    };

    let double_bonus = double_threat_bonus(&player_threat_counts);
    let defense_penalty = opp_threat_counts.fours_open * 80_000
        + opp_threat_counts.fours_closed * 25_000
        + opp_threat_counts.threes_open * 6_000;
    let double_penalty = double_threat_bonus(&opp_threat_counts);

    player_score - (opponent_score * 12 / 10)
        + capture_score - opp_capture_score
        + capture_opportunity - capture_risk_penalty
        - defense_penalty
        + double_bonus
        - double_penalty
}

fn capture_pair_score(pairs: u8) -> i32 {
    match pairs {
        0 => 0,
        1 => 300,
        2 => 900,
        3 => 2_500,
        4 => 8_000,
        _ => SCORE_FIVE,
    }
}

/// Count distinct open/half-open threats by category — full O(board) scan.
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

    ThreatCount { fours_open, fours_closed, threes_open }
}

fn double_threat_bonus(t: &ThreatCount) -> i32 {
    if t.fours_open >= 2 {
        return 120_000;
    }
    if t.fours_open >= 1 && (t.fours_closed >= 1 || t.threes_open >= 1) {
        return 90_000;
    }
    if t.threes_open >= 2 {
        return 55_000;
    }
    if t.threes_open >= 1 && t.fours_closed >= 1 {
        return 28_000;
    }
    0
}

/// Evaluate all 5-cell windows for `player` — full O(board) scan.
/// Iterates only valid starting positions per direction (no per-cell bounds check).
fn evaluate_player(board: &Board, player: Cell) -> i32 {
    let table = get_pattern_table();
    let mut score = 0i32;
    let n = BOARD_SIZE as i32;

    // Horizontal (1,0): sx ∈ [0, n-5], sy ∈ [0, n-1]
    for sy in 0..n {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, 0, player, table);
        }
    }
    // Vertical (0,1): sx ∈ [0, n-1], sy ∈ [0, n-5]
    for sy in 0..=n - 5 {
        for sx in 0..n {
            score += score_window_t(board, sx, sy, 0, 1, player, table);
        }
    }
    // Diagonal (1,1): sx ∈ [0, n-5], sy ∈ [0, n-5]
    for sy in 0..=n - 5 {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, 1, player, table);
        }
    }
    // Anti-diagonal (1,-1): sx ∈ [0, n-5], sy ∈ [4, n-1]
    for sy in 4..n {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, -1, player, table);
        }
    }
    score
}

// ── Move ordering score ────────────────────────────────────────────────────

/// Quick tactical score for a move (used for move ordering).
pub fn quick_move_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let attack = directional_score(board, x, y, player);
    let defense = directional_score(board, x, y, player.opponent());

    let xi = x as i32;
    let yi = y as i32;
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    let centrality = (20 - distance) * 10;

    attack + defense * 9 / 10 + centrality
}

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
