use super::patterns::{eval_player_around, evaluate_player};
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
    board.capturable_cache[0] = (board.capturable_cache[0] + new_local[0] - old_local[0]).max(0);
    board.capturable_cache[1] = (board.capturable_cache[1] + new_local[1] - old_local[1]).max(0);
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
        board.threat_cache[0][i] =
            (board.threat_cache[0][i] + new_black[i] - old_local[0][i]).max(0);
        board.threat_cache[1][i] =
            (board.threat_cache[1][i] + new_white[i] - old_local[1][i]).max(0);
    }
    board.threat_cache_valid = true;
}

pub fn make_move_with_caches(board: &mut Board, x: usize, y: usize, player: Cell) -> MoveUndo {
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
