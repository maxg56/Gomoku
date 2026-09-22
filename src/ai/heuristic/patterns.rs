use crate::board::*;
use std::sync::OnceLock;

pub const SCORE_FIVE: i32 = 100_000;
/// Open four (both ends free). Not produced by the 5-cell pattern table:
/// a 5-cell window cannot see the ends of a four, so every four scores a flat
/// 25 000 there. Used by `quick_move_score` (move ordering, which scans the
/// real line ends) and as the downgraded value of a capturable five.
pub const SCORE_FOUR_OPEN: i32 = 50_000;
/// Closed four (one end free). Like `SCORE_FOUR_OPEN`, only used by
/// `quick_move_score`; the pattern table does not distinguish it (see #19).
pub const SCORE_FOUR_CLOSED: i32 = 8_000;
pub const SCORE_THREE_OPEN: i32 = 5_000;
pub const SCORE_THREE_CLOSED: i32 = 200;
pub const SCORE_TWO_OPEN: i32 = 100;
pub const SCORE_TWO_CLOSED: i32 = 10;

static PATTERN_TABLE: OnceLock<[i32; 243]> = OnceLock::new();

fn build_pattern_entry(idx: usize) -> i32 {
    let mut cells = [0u8; 5];
    let mut tmp = idx;
    for c in &mut cells {
        *c = (tmp % 3) as u8;
        tmp /= 3;
    }

    if cells.contains(&2) {
        return 0;
    }

    let mut best_run = 0usize;
    let mut best_start = 0usize;
    let mut run = 0usize;
    let mut cur_start = 0usize;
    for (i, &cell) in cells.iter().enumerate() {
        if cell == 1 {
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

pub fn get_pattern_table() -> &'static [i32; 243] {
    PATTERN_TABLE.get_or_init(|| {
        let mut table = [0i32; 243];
        for (idx, entry) in table.iter_mut().enumerate() {
            *entry = build_pattern_entry(idx);
        }
        table
    })
}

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

#[inline]
pub fn score_window_t(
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
        if capturable {
            SCORE_FOUR_OPEN
        } else {
            ws
        }
    } else {
        ws
    }
}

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

pub fn evaluate_player(board: &Board, player: Cell) -> i32 {
    let table = get_pattern_table();
    let mut score = 0i32;
    let n = BOARD_SIZE as i32;

    for sy in 0..n {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, 0, player, table);
        }
    }
    for sy in 0..=n - 5 {
        for sx in 0..n {
            score += score_window_t(board, sx, sy, 0, 1, player, table);
        }
    }
    for sy in 0..=n - 5 {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, 1, player, table);
        }
    }
    for sy in 4..n {
        for sx in 0..=n - 5 {
            score += score_window_t(board, sx, sy, 1, -1, player, table);
        }
    }
    score
}
