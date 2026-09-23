use super::patterns::{
    eval_all_lines, eval_line, line_start, LineEval, Threats, FOUR, FOUR_OPEN, THREE_OPEN,
};
use crate::board::*;

#[inline]
pub fn cache_idx(player: Cell) -> usize {
    match player {
        Cell::Black => 0,
        _ => 1,
    }
}

// ── Line caches (positional score + threat counts) ─────────────────────────
//
// `score_cache[p]` is the sum over every board line of the positional score of
// player `p`, and `threat_cache[p]` the sum of the per-line threat classes (see
// `patterns`). A line's evaluation only depends on the cells of that line, so
// after a move the caches are updated exactly by diffing the evaluation of
// every line through a changed cell (the played stone and, for a capturing
// move, each captured stone), deduplicated so a shared line is counted once.

pub fn init_score_cache(board: &mut Board) {
    let all = eval_all_lines(board);
    board.score_cache = all.score;
    board.score_cache_valid = true;
}

pub fn init_threat_cache(board: &mut Board) {
    let all = eval_all_lines(board);
    board.threat_cache = all.threats;
    board.threat_cache_valid = true;
}

/// Full (uncached) line evaluation: positional scores and threat counts.
pub fn full_line_eval(board: &Board) -> ([i32; 2], [Threats; 2]) {
    let all = eval_all_lines(board);
    (all.score, all.threats)
}

/// Per-player threat counts (one class per line, see `patterns`), for display.
pub struct ThreatCount {
    pub fours_open: i32,
    pub fours_closed: i32,
    pub threes_open: i32,
}

/// Full (uncached) threat count of `player`, used by the GUI debug panel.
pub fn count_threats(board: &Board, player: Cell) -> ThreatCount {
    let t = eval_all_lines(board).threats[cache_idx(player)];
    ThreatCount {
        fours_open: t[FOUR_OPEN],
        fours_closed: t[FOUR],
        threes_open: t[THREE_OPEN],
    }
}

/// Every distinct board line (canonical start cell, direction index)
/// passing through at least one of `cells`.
fn affected_lines(cells: &[(i32, i32)]) -> Vec<(i32, i32, usize)> {
    let mut lines: Vec<(i32, i32, usize)> = Vec::with_capacity(cells.len() * 4);
    for &(cx, cy) in cells {
        for d in 0..DIRECTIONS.len() {
            let (sx, sy) = line_start(cx, cy, d);
            if !lines.contains(&(sx, sy, d)) {
                lines.push((sx, sy, d));
            }
        }
    }
    lines
}

#[inline]
fn lines_eval(board: &Board, lines: &[(i32, i32, usize)]) -> LineEval {
    let mut total = LineEval::default();
    for &(sx, sy, d) in lines {
        total.add(&eval_line(board, sx, sy, d));
    }
    total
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

/// Capturable stones (per colour) among (cx, cy) and the cells at distance 1
/// and 2 from it on the 4 lines. `is_capturable(s)` only reads the cells at
/// distance 1 and 2 from `s` on the lines through `s`, so when only (cx, cy)
/// changes, every stone whose capturability can change is in this star.
fn capturable_star(board: &Board, cx: i32, cy: i32) -> [i32; 2] {
    let mut counts = [0i32; 2];
    let mut visit = |x: i32, y: i32| {
        if !Board::in_bounds(x, y) {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        let cell = board.cells[uy][ux];
        if cell != Cell::Empty && board.is_capturable(ux, uy) {
            counts[cache_idx(cell)] += 1;
        }
    };
    visit(cx, cy);
    for &(dx, dy) in &SIGNED_DIRECTIONS {
        visit(cx + dx, cy + dy);
        visit(cx + 2 * dx, cy + 2 * dy);
    }
    counts
}

fn update_capturable_cache(board: &mut Board, lx: i32, ly: i32, old_local: [i32; 2]) {
    let new_local = capturable_in_area(board, lx, ly);
    board.capturable_cache[0] += new_local[0] - old_local[0];
    board.capturable_cache[1] += new_local[1] - old_local[1];
    board.capturable_cache_valid = true;
}

// ── Move with incremental update ───────────────────────────────────────────

/// Play a move and keep `score_cache`, `capturable_cache` and `threat_cache`
/// consistent with a full recomputation. `Board::undo_move` restores the
/// caches from the snapshot stored in the returned `MoveUndo`.
pub fn make_move_with_caches(board: &mut Board, x: usize, y: usize, player: Cell) -> MoveUndo {
    let (xi, yi) = (x as i32, y as i32);
    if board.capture_mask(x, y, player) == 0 {
        return make_quiet_move_with_caches(board, x, y, player);
    }
    let captured = board.find_captures(x, y, player);
    let mut changed = Vec::with_capacity(captured.len() + 1);
    changed.push((xi, yi));
    changed.extend(captured.iter().map(|&(cx, cy)| (cx as i32, cy as i32)));
    let lines = affected_lines(&changed);

    let old = lines_eval(board, &lines);
    // Captured stones are within distance 2 of (x, y) and capturability only
    // depends on cells within distance 2 of a stone, so the radius-5 area
    // around the played stone covers every stone whose status may change.
    let old_cap = capturable_in_area(board, xi, yi);

    let undo = board.make_move(x, y, player);

    let new = lines_eval(board, &lines);
    for p in 0..2 {
        board.score_cache[p] += new.score[p] - old.score[p];
        for k in 0..new.threats[p].len() {
            board.threat_cache[p][k] += new.threats[p][k] - old.threats[p][k];
        }
    }
    board.threat_cache_valid = true;
    update_capturable_cache(board, xi, yi, old_cap);
    undo
}

/// Non-capturing move (the common case in the search, issue #10): only the
/// played cell changes, so the 4 lines through it and the capturability star
/// around it are the whole update. Allocation-free.
fn make_quiet_move_with_caches(board: &mut Board, x: usize, y: usize, player: Cell) -> MoveUndo {
    let (xi, yi) = (x as i32, y as i32);
    let lines: [(i32, i32, usize); 4] = std::array::from_fn(|d| {
        let (sx, sy) = line_start(xi, yi, d);
        (sx, sy, d)
    });
    let old = lines_eval(board, &lines);
    let old_cap = capturable_star(board, xi, yi);

    let undo = board.make_move(x, y, player);

    let new = lines_eval(board, &lines);
    let new_cap = capturable_star(board, xi, yi);
    for p in 0..2 {
        board.score_cache[p] += new.score[p] - old.score[p];
        for k in 0..new.threats[p].len() {
            board.threat_cache[p][k] += new.threats[p][k] - old.threats[p][k];
        }
        board.capturable_cache[p] += new_cap[p] - old_cap[p];
    }
    board.threat_cache_valid = true;
    board.capturable_cache_valid = true;
    undo
}
