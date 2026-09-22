use super::patterns::{
    eval_player_around, evaluate_player, get_pattern_table, score_window_t, SCORE_FOUR_OPEN,
};
use crate::board::*;

#[inline]
pub fn cache_idx(player: Cell) -> usize {
    match player {
        Cell::Black => 0,
        _ => 1,
    }
}

pub struct ThreatCount {
    pub fours_open: i32,
    pub fours_closed: i32,
    pub threes_open: i32,
}

// ── Score cache ────────────────────────────────────────────────────────────

pub fn init_score_cache(board: &mut Board) {
    board.score_cache[0] = evaluate_player(board, Cell::Black);
    board.score_cache[1] = evaluate_player(board, Cell::White);
    board.score_cache_valid = true;
}

pub fn local_scores(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    [
        eval_player_around(board, lx, ly, Cell::Black),
        eval_player_around(board, lx, ly, Cell::White),
    ]
}

pub fn update_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_black = eval_player_around(board, lx, ly, Cell::Black);
    let new_white = eval_player_around(board, lx, ly, Cell::White);
    board.score_cache[0] += new_black - old_local[0];
    board.score_cache[1] += new_white - old_local[1];
}

// ── Capturable cache ───────────────────────────────────────────────────────

pub fn count_capturable_stones(board: &Board, player: Cell) -> i32 {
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

pub fn init_capturable_cache(board: &mut Board) {
    board.capturable_cache[0] = count_capturable_stones(board, Cell::Black);
    board.capturable_cache[1] = count_capturable_stones(board, Cell::White);
    board.capturable_cache_valid = true;
}

pub fn local_capturable(board: &Board, lx: i32, ly: i32) -> [i32; 2] {
    capturable_in_area(board, lx, ly)
}

pub fn update_capturable_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_local = capturable_in_area(board, lx, ly);
    board.capturable_cache[0] += new_local[0] - old_local[0];
    board.capturable_cache[1] += new_local[1] - old_local[1];
    board.capturable_cache_valid = true;
}

// ── Threat cache ───────────────────────────────────────────────────────────

fn scan_line_threats(board: &Board, cx: i32, cy: i32, dx: i32, dy: i32, player: Cell) -> [i32; 3] {
    let mut fours_open = 0i32;
    let mut fours_closed = 0i32;
    let mut threes_open = 0i32;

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

pub fn count_threats(board: &Board, player: Cell) -> ThreatCount {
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

pub fn init_threat_cache(board: &mut Board) {
    for pidx in 0..2 {
        let player = if pidx == 0 { Cell::Black } else { Cell::White };
        let tc = count_threats(board, player);
        board.threat_cache[pidx] = [tc.fours_open, tc.fours_closed, tc.threes_open];
    }
    board.threat_cache_valid = true;
}

pub fn local_threat_counts(board: &Board, lx: i32, ly: i32) -> [[i32; 3]; 2] {
    [
        count_threats_near(board, lx, ly, Cell::Black),
        count_threats_near(board, lx, ly, Cell::White),
    ]
}

pub fn update_threat_cache(board: &mut Board, lx: i32, ly: i32, old_local: [[i32; 3]; 2]) {
    let new_black = count_threats_near(board, lx, ly, Cell::Black);
    let new_white = count_threats_near(board, lx, ly, Cell::White);
    for i in 0..3 {
        board.threat_cache[0][i] += new_black[i] - old_local[0][i];
        board.threat_cache[1][i] += new_white[i] - old_local[1][i];
    }
    board.threat_cache_valid = true;
}

// ── Capture-aware incremental update ───────────────────────────────────────
//
// A capturing move changes the played cell *and* every captured cell. Each of
// those cells sits on 4 lines, most of which do not pass through the played
// stone, so the "4 lines through (x, y)" update above is not enough. Instead we
// collect the union of every 5-cell window / full line that contains at least
// one changed cell (deduplicated, so a window shared by two changed cells is
// counted once), and diff their contribution before and after the move.
//
// A second, subtler dependency: a five-window scores SCORE_FIVE only if none of
// its stones is capturable (otherwise SCORE_FOUR_OPEN), and capturability of a
// stone depends on cells up to 2 away on any line through it. So a move can
// change the score of an *untouched* five-window whose stones are within
// distance 2 of a changed cell. Those windows are added to the union too.

/// Direction index of `(dx, dy)` in `DIRECTIONS`, used as a bit in dedup masks.
const DIR_BITS: [u8; 4] = [1, 2, 4, 8];

/// Every distinct 5-cell window (start x, start y, direction index) containing
/// at least one of `cells`. When `with_fives` is set, also every five-window
/// (5 same-colour stones) holding a stone within distance 2 of one of `cells`,
/// whose capturability — hence the window score — the move may change.
fn affected_windows(
    board: &Board,
    cells: &[(i32, i32)],
    with_fives: bool,
) -> Vec<(i32, i32, usize)> {
    let mut seen = [[0u8; BOARD_SIZE]; BOARD_SIZE];
    let mut windows = Vec::with_capacity(cells.len() * 20);
    let mut push = |sx: i32, sy: i32, d: usize, windows: &mut Vec<(i32, i32, usize)>| {
        let mask = &mut seen[sy as usize][sx as usize];
        if *mask & DIR_BITS[d] == 0 {
            *mask |= DIR_BITS[d];
            windows.push((sx, sy, d));
        }
    };
    for &(cx, cy) in cells {
        for (d, &(dx, dy)) in DIRECTIONS.iter().enumerate() {
            for back in 0..5i32 {
                let sx = cx - back * dx;
                let sy = cy - back * dy;
                if Board::check_bounds(sx, sy, dx, dy, 5) {
                    push(sx, sy, d, &mut windows);
                }
            }
        }
    }
    if !with_fives {
        return windows;
    }
    // A five-window holding no changed cell has the same content before and
    // after the move, so detecting it on the pre-move board is enough (windows
    // holding a changed cell were already added above).
    for &(cx, cy) in cells {
        for &(ndx, ndy) in &DIRECTIONS {
            for off in -2..=2i32 {
                let (px, py) = (cx + off * ndx, cy + off * ndy);
                if !Board::in_bounds(px, py) {
                    continue;
                }
                let color = board.cells[py as usize][px as usize];
                if color == Cell::Empty {
                    continue;
                }
                for (d, &(dx, dy)) in DIRECTIONS.iter().enumerate() {
                    // Run of `color` through (px, py): `back` stones before it,
                    // `fwd` after it (capped at 4, enough for a 5-window).
                    let back = run_len(board, px, py, -dx, -dy, color);
                    let fwd = run_len(board, px, py, dx, dy, color);
                    if back + 1 + fwd < 5 {
                        continue;
                    }
                    // Windows starting k cells before (px, py) that stay in the run.
                    for k in (4 - fwd)..=back {
                        push(px - k * dx, py - k * dy, d, &mut windows);
                    }
                }
            }
        }
    }
    windows
}

/// Number of consecutive `color` stones after (x, y) in direction (dx, dy), capped at 4.
#[inline]
fn run_len(board: &Board, x: i32, y: i32, dx: i32, dy: i32, color: Cell) -> i32 {
    let mut n = 0;
    while n < 4 {
        let (nx, ny) = (x + (n + 1) * dx, y + (n + 1) * dy);
        if !Board::in_bounds(nx, ny) || board.cells[ny as usize][nx as usize] != color {
            break;
        }
        n += 1;
    }
    n
}

/// Every distinct full board line (canonical start cell, direction index)
/// passing through at least one of `cells`.
fn affected_lines(cells: &[(i32, i32)]) -> Vec<(i32, i32, usize)> {
    let mut lines: Vec<(i32, i32, usize)> = Vec::with_capacity(cells.len() * 4);
    for &(cx, cy) in cells {
        for (d, &(dx, dy)) in DIRECTIONS.iter().enumerate() {
            let (mut sx, mut sy) = (cx, cy);
            while Board::in_bounds(sx - dx, sy - dy) {
                sx -= dx;
                sy -= dy;
            }
            if !lines.contains(&(sx, sy, d)) {
                lines.push((sx, sy, d));
            }
        }
    }
    lines
}

fn windows_score(board: &Board, windows: &[(i32, i32, usize)]) -> [i32; 2] {
    let table = get_pattern_table();
    let mut scores = [0i32; 2];
    for &(sx, sy, d) in windows {
        let (dx, dy) = DIRECTIONS[d];
        scores[0] += score_window_t(board, sx, sy, dx, dy, Cell::Black, table);
        scores[1] += score_window_t(board, sx, sy, dx, dy, Cell::White, table);
    }
    scores
}

fn lines_threats(board: &Board, lines: &[(i32, i32, usize)]) -> [[i32; 3]; 2] {
    let mut counts = [[0i32; 3]; 2];
    for &(sx, sy, d) in lines {
        let (dx, dy) = DIRECTIONS[d];
        for (pidx, player) in [Cell::Black, Cell::White].into_iter().enumerate() {
            let line = scan_line_threats(board, sx, sy, dx, dy, player);
            for i in 0..3 {
                counts[pidx][i] += line[i];
            }
        }
    }
    counts
}

/// Exact (union-of-affected-windows) cache update, used for capturing moves
/// and whenever a five may be on the board.
fn make_move_with_caches_exact(
    board: &mut Board,
    x: usize,
    y: usize,
    player: Cell,
    captured: &[(usize, usize)],
    with_fives: bool,
) -> MoveUndo {
    let (xi, yi) = (x as i32, y as i32);
    let mut changed = Vec::with_capacity(captured.len() + 1);
    changed.push((xi, yi));
    changed.extend(captured.iter().map(|&(cx, cy)| (cx as i32, cy as i32)));

    let windows = affected_windows(board, &changed, with_fives);
    let lines = affected_lines(&changed);

    let old_score = windows_score(board, &windows);
    let old_threat = lines_threats(board, &lines);
    // Captured stones are within distance 2 of (x, y) and capturability only
    // depends on cells within distance 2 of a stone, so the radius-5 area
    // around the played stone already covers every affected stone.
    let old_cap = local_capturable(board, xi, yi);

    let undo = board.make_move(x, y, player);

    let new_score = windows_score(board, &windows);
    let new_threat = lines_threats(board, &lines);
    for p in 0..2 {
        board.score_cache[p] += new_score[p] - old_score[p];
        for i in 0..3 {
            board.threat_cache[p][i] += new_threat[p][i] - old_threat[p][i];
        }
    }
    board.threat_cache_valid = true;
    update_capturable_cache(board, xi, yi, old_cap);
    undo
}

/// Play a move and keep `score_cache`, `capturable_cache` and `threat_cache`
/// consistent with a full recomputation. `Board::undo_move` restores the
/// caches from the snapshot stored in the returned `MoveUndo`.
pub fn make_move_with_caches(board: &mut Board, x: usize, y: usize, player: Cell) -> MoveUndo {
    let captured = board.find_captures_at(x, y, player);
    // Any existing five-window scores at least SCORE_FOUR_OPEN (capturable
    // five), so below that threshold no untouched five can change score.
    let with_fives = board.score_cache_valid
        && board.score_cache[0].max(board.score_cache[1]) >= SCORE_FOUR_OPEN;
    if !captured.is_empty() || with_fives {
        return make_move_with_caches_exact(board, x, y, player, &captured, with_fives);
    }

    let (xi, yi) = (x as i32, y as i32);
    let old_local = local_scores(board, xi, yi);
    let old_cap = local_capturable(board, xi, yi);
    let old_threat = local_threat_counts(board, xi, yi);
    let undo = board.make_move(x, y, player);
    update_cache(board, xi, yi, old_local);
    update_capturable_cache(board, xi, yi, old_cap);
    update_threat_cache(board, xi, yi, old_threat);
    undo
}
