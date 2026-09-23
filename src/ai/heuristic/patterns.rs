//! Line-based pattern evaluation.
//!
//! Every board line (row, column, diagonal) is read once into two bitmasks
//! (black stones, white stones) and classified for each player:
//!
//! * a **positional score**: sum over the opponent-free 5-cell windows of the
//!   line of `WINDOW_WEIGHT[own stones in the window]` — a smooth gradient that
//!   rewards building room-rich shapes;
//! * at most **one threat class** per line, derived from the whole line and not
//!   from isolated 5-cell windows, so `_XXXX_` (open four) and `OXXXX_`
//!   (closed four) are told apart and a single four is counted once, not once
//!   per window that contains it:
//!   - `FIVE`: 5+ consecutive own stones;
//!   - `FOUR_OPEN`: ≥ 2 distinct cells that complete a five (cannot be blocked);
//!   - `FOUR`: exactly 1 such cell (includes broken fours `XX_XX`, `XXX_X`);
//!   - `THREE_OPEN`: one move makes a straight four `_XXXX_`, i.e. a 6-cell
//!     window `_ ???? _` whose 4 middle cells hold 3 own stones and 1 empty
//!     (includes broken threes `_X_XX_`, and a three touching the board edge
//!     is correctly *not* open).
//!
//! A line only depends on its own cells, so the caches can be updated exactly
//! by re-evaluating the lines through every changed cell.

use crate::board::*;

/// Score of an unbreakable five (or 5 captured pairs). Strictly above every
/// other heuristic value; minimax terminal values (≈ `i32::MAX / 2`) stay
/// separate and above it.
pub const SCORE_FIVE: i32 = 1_000_000;

/// Threat-count indices (see module doc).
pub const FIVE: usize = 0;
pub const FOUR_OPEN: usize = 1;
pub const FOUR: usize = 2;
pub const THREE_OPEN: usize = 3;

pub type Threats = [i32; THREAT_KINDS];

/// Positional weight of an opponent-free 5-window holding `n` own stones.
/// Fours and fives are valued through their threat class instead.
const WINDOW_WEIGHT: [i32; 6] = [0, 4, 40, 400, 1_500, 1_500];

/// Evaluation of one line for both players (index 0 = Black, 1 = White).
#[derive(Clone, Copy, Default)]
pub struct LineEval {
    pub score: [i32; 2],
    pub threats: [Threats; 2],
}

impl LineEval {
    #[inline]
    pub fn add(&mut self, other: &LineEval) {
        for p in 0..2 {
            self.score[p] += other.score[p];
            for k in 0..THREAT_KINDS {
                self.threats[p][k] += other.threats[p][k];
            }
        }
    }
}

/// Read the full line starting at canonical cell `(sx, sy)` in direction
/// `(dx, dy)`: (black bits, white bits, length).
#[inline]
fn read_line(board: &Board, sx: i32, sy: i32, dx: i32, dy: i32) -> (u32, u32, u32) {
    let (mut black, mut white, mut len) = (0u32, 0u32, 0u32);
    let (mut x, mut y) = (sx, sy);
    while Board::in_bounds(x, y) {
        match board.cells[y as usize][x as usize] {
            Cell::Black => black |= 1 << len,
            Cell::White => white |= 1 << len,
            Cell::Empty => {}
        }
        len += 1;
        x += dx;
        y += dy;
    }
    (black, white, len)
}

/// Positional score and threat class of `own` stones on a line of `len` cells.
#[inline]
fn eval_side(own: u32, opp: u32, len: u32) -> (i32, Threats) {
    let mut threats = [0; THREAT_KINDS];
    if own == 0 || len < 5 {
        return (0, threats);
    }
    let full = (1u32 << len) - 1;
    let empty = full & !(own | opp);

    let mut score = 0;
    // Empty cells completing a five (4 own stones + that cell in a free window).
    let mut completions = 0u32;
    for s in 0..=len - 5 {
        let w = 0x1F << s;
        if opp & w != 0 {
            continue;
        }
        let n = (own & w).count_ones() as usize;
        score += WINDOW_WEIGHT[n];
        if n == 4 {
            completions |= empty & w;
        }
    }

    if own & (own >> 1) & (own >> 2) & (own >> 3) & (own >> 4) != 0 {
        threats[FIVE] = 1;
    } else if completions != 0 {
        if completions.count_ones() >= 2 {
            threats[FOUR_OPEN] = 1;
        } else {
            threats[FOUR] = 1;
        }
    } else if len >= 6 {
        for s in 0..=len - 6 {
            let ends = (1u32 << s) | (1u32 << (s + 5));
            let mid = 0xFu32 << (s + 1);
            if empty & ends == ends && opp & mid == 0 && (own & mid).count_ones() == 3 {
                threats[THREE_OPEN] = 1;
                break;
            }
        }
    }
    (score, threats)
}

/// Evaluate the line with canonical start `(sx, sy)` and direction index `d`.
#[inline]
pub fn eval_line(board: &Board, sx: i32, sy: i32, d: usize) -> LineEval {
    let (dx, dy) = DIRECTIONS[d];
    let (black, white, len) = read_line(board, sx, sy, dx, dy);
    let (bs, bt) = eval_side(black, white, len);
    let (ws, wt) = eval_side(white, black, len);
    LineEval {
        score: [bs, ws],
        threats: [bt, wt],
    }
}

/// Canonical start of the line through `(x, y)` in direction index `d`.
#[inline]
pub fn line_start(x: i32, y: i32, d: usize) -> (i32, i32) {
    let (dx, dy) = DIRECTIONS[d];
    let (mut sx, mut sy) = (x, y);
    while Board::in_bounds(sx - dx, sy - dy) {
        sx -= dx;
        sy -= dy;
    }
    (sx, sy)
}

/// Evaluate every line of the board.
pub fn eval_all_lines(board: &Board) -> LineEval {
    let n = BOARD_SIZE as i32;
    let mut total = LineEval::default();
    for i in 0..n {
        total.add(&eval_line(board, 0, i, 0)); // rows
        total.add(&eval_line(board, i, 0, 1)); // columns
        total.add(&eval_line(board, 0, i, 2)); // "\" from the left edge
        total.add(&eval_line(board, 0, i, 3)); // "/" from the left edge
        if i > 0 {
            total.add(&eval_line(board, i, 0, 2)); // "\" from the top edge
            total.add(&eval_line(board, i, n - 1, 3)); // "/" from the bottom edge
        }
    }
    total
}

/// True if `player` has 5 aligned stones none of which can be captured —
/// a five the opponent cannot break (endgame capture rule). Full scan, only
/// called when the threat cache reports a five (rare).
pub fn has_unbreakable_five(board: &Board, player: Cell) -> bool {
    for y in 0..BOARD_SIZE as i32 {
        for x in 0..BOARD_SIZE as i32 {
            if board.cells[y as usize][x as usize] != player {
                continue;
            }
            for &(dx, dy) in &DIRECTIONS {
                if !Board::check_bounds(x, y, dx, dy, 5) {
                    continue;
                }
                let solid = (0..5).all(|i| {
                    let (nx, ny) = ((x + i * dx) as usize, (y + i * dy) as usize);
                    board.cells[ny][nx] == player && !board.is_capturable(nx, ny)
                });
                if solid {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Classify a single row written as a string ('X' own, 'O' opponent,
    /// '_' empty); the row is the whole line (edges are board edges).
    fn classify(row: &str) -> (i32, Threats) {
        let (mut own, mut opp) = (0u32, 0u32);
        for (i, c) in row.chars().enumerate() {
            match c {
                'X' => own |= 1 << i,
                'O' => opp |= 1 << i,
                _ => {}
            }
        }
        eval_side(own, opp, row.len() as u32)
    }

    fn class(row: &str) -> Option<usize> {
        let t = classify(row).1;
        (0..THREAT_KINDS).find(|&k| t[k] > 0)
    }

    #[test]
    fn fours_open_vs_closed() {
        assert_eq!(class("__XXXX__"), Some(FOUR_OPEN));
        assert_eq!(class("_OXXXX__"), Some(FOUR));
        assert_eq!(class("XXXX____"), Some(FOUR)); // edge-blocked
        assert_eq!(class("__XX_XX_"), Some(FOUR)); // broken four
        assert_eq!(class("_XXX_X__"), Some(FOUR));
        assert_eq!(class("X_XXX_X_"), Some(FOUR_OPEN)); // two completion cells
        assert_eq!(class("_OXXXXO_"), None); // dead four
    }

    #[test]
    fn threes_open_vs_closed() {
        assert_eq!(class("___XXX___"), Some(THREE_OPEN));
        assert_eq!(class("__X_XX___"), Some(THREE_OPEN));
        assert_eq!(class("_OXXX____"), None); // closed three
        assert_eq!(class("XXX______"), None); // edge-blocked three
        assert_eq!(class("_XXX_____"), Some(THREE_OPEN)); // _XXX__ fits
        assert_eq!(class("O_XXX_O__"), None); // no room for _XXXX_
    }

    #[test]
    fn five_detected_and_four_counted_once() {
        assert_eq!(class("_XXXXX_"), Some(FIVE));
        let (_, t) = classify("___XXXX___");
        assert_eq!(
            t,
            [0, 1, 0, 0],
            "an open four is one threat, not one per window"
        );
    }

    #[test]
    fn open_shapes_score_more_than_closed_ones() {
        assert!(classify("___XXX___").0 > classify("__OXXX___").0);
        assert!(classify("___XX____").0 > classify("__OXX____").0);
    }
}
