//! Per-node line bitmasks ("bitboards") for fast move probing (issue #10).
//!
//! For each colour and each of the 4 directions, every board line is stored
//! as a `u32` whose bit `pos + OFFSET` is set when the line holds a stone of
//! that colour at position `pos`. Reading the 11 cells centred on a cell
//! along a direction is then a shift and a mask instead of 11 bounds-checked
//! array reads.
//!
//! The masks are built from `Board::cells` (one pass over the board) at the
//! start of move generation, so `cells` stays the single source of truth:
//! code that edits `cells` directly (tests, GUI) can never desynchronise them.

use crate::board::*;

/// Number of lines per direction (diagonals: 2 * 19 - 1).
const LINES: usize = 2 * BOARD_SIZE - 1;
/// Bit of position 0 on a line; leaves room for 5 off-board cells below it.
const OFFSET: u32 = 8;
/// Bit of the centre cell in an 11-cell neighbourhood (offsets -5..=5).
pub const C: u32 = 5;
const N11: u32 = 0x7FF;

/// Line index and position of (x, y) along direction `d` (index in `DIRECTIONS`).
#[inline]
fn line_pos(x: usize, y: usize, d: usize) -> (usize, u32) {
    match d {
        0 => (y, x as u32),                      // (1, 0)
        1 => (x, y as u32),                      // (0, 1)
        2 => (x + BOARD_SIZE - 1 - y, x as u32), // (1, 1)
        _ => (x + y, x as u32),                  // (1, -1)
    }
}

/// Mask of the on-board positions of each line (with `OFFSET` applied).
const fn valid_masks() -> [[u32; LINES]; 4] {
    let mut v = [[0u32; LINES]; 4];
    let n = BOARD_SIZE as i32;
    let mut l = 0;
    while l < LINES {
        let full = ((1u32 << BOARD_SIZE) - 1) << OFFSET;
        if l < BOARD_SIZE {
            v[0][l] = full;
            v[1][l] = full;
        }
        // Both diagonals: x ranges over [max(0, l - 18), min(18, l)].
        let li = l as i32;
        let lo = if li - (n - 1) > 0 { li - (n - 1) } else { 0 };
        let hi = if li < n - 1 { li } else { n - 1 };
        let bits = ((1u32 << (hi - lo + 1)) - 1) << (lo as u32 + OFFSET);
        v[2][l] = bits;
        v[3][l] = bits;
        l += 1;
    }
    v
}

const VALID: [[u32; LINES]; 4] = valid_masks();

/// Stones of one colour minus nothing: `own`, `opp`, `off` masks of the 11
/// cells centred on a cell (bit `C + k` = offset `k`), from `own`'s viewpoint.
#[derive(Clone, Copy)]
pub struct Around {
    pub own: u32,
    pub opp: u32,
    pub off: u32,
}

impl Around {
    #[inline]
    pub fn swap(self) -> Around {
        Around {
            own: self.opp,
            opp: self.own,
            off: self.off,
        }
    }

    #[inline]
    pub fn empty(&self) -> u32 {
        !(self.own | self.opp | self.off) & N11
    }
}

pub struct LineMasks {
    /// `[colour (0 = Black, 1 = White)][direction][line]`.
    bits: [[[u32; LINES]; 4]; 2],
}

impl LineMasks {
    pub fn new(board: &Board) -> Self {
        let mut bits = [[[0u32; LINES]; 4]; 2];
        for (y, row) in board.cells.iter().enumerate() {
            for (x, &c) in row.iter().enumerate() {
                let ci = match c {
                    Cell::Empty => continue,
                    Cell::Black => 0,
                    Cell::White => 1,
                };
                for (d, lines) in bits[ci].iter_mut().enumerate() {
                    let (l, p) = line_pos(x, y, d);
                    lines[l] |= 1 << (p + OFFSET);
                }
            }
        }
        LineMasks { bits }
    }

    /// Occupied cells of row `y` (bit x set when (x, y) holds a stone).
    #[inline]
    pub fn row_occupancy(&self, y: usize) -> u32 {
        (self.bits[0][0][y] | self.bits[1][0][y]) >> OFFSET
    }

    /// `Board::nearby_moves` from the masks: same cells, same order (stones
    /// in row-major order, then their neighbourhood row by row, left to right).
    pub fn nearby_moves(&self, radius: usize) -> MoveList {
        let occ: [u32; BOARD_SIZE] = std::array::from_fn(|y| self.row_occupancy(y));
        let mut seen = [0u32; BOARD_SIZE];
        let mut list = MoveList::new();
        for (y, &row) in occ.iter().enumerate() {
            let mut stones = row;
            while stones != 0 {
                let x = stones.trailing_zeros() as usize;
                stones &= stones - 1;
                let (x0, x1) = (x.saturating_sub(radius), (x + radius).min(BOARD_SIZE - 1));
                let span = ((1u32 << (x1 + 1)) - 1) & !((1u32 << x0) - 1);
                for uy in y.saturating_sub(radius)..=(y + radius).min(BOARD_SIZE - 1) {
                    let mut new = span & !occ[uy] & !seen[uy];
                    seen[uy] |= new;
                    while new != 0 {
                        list.push(new.trailing_zeros() as usize, uy);
                        new &= new - 1;
                    }
                }
            }
        }
        // Empty board: the centre. Full board: nothing (issue #52).
        if list.is_empty() && occ.iter().all(|&row| row == 0) {
            list.push(BOARD_SIZE / 2, BOARD_SIZE / 2);
        }
        list
    }

    /// The 11 cells centred on (x, y) along `DIRECTIONS[d]`, seen by `player`.
    #[inline]
    pub fn around(&self, x: usize, y: usize, d: usize, player: Cell) -> Around {
        let (l, p) = line_pos(x, y, d);
        let shift = p + OFFSET - C;
        let (pi, oi) = if player == Cell::Black {
            (0, 1)
        } else {
            (1, 0)
        };
        Around {
            own: (self.bits[pi][d][l] >> shift) & N11,
            opp: (self.bits[oi][d][l] >> shift) & N11,
            off: !(VALID[d][l] >> shift) & N11,
        }
    }
}

/// Signed-direction captures of a stone placed at the centre: returns
/// `(capture towards +d, capture towards -d)`.
#[inline]
pub fn captures(a: &Around) -> (bool, bool) {
    let pos = (a.opp >> (C + 1)) & 3 == 3 && (a.own >> (C + 3)) & 1 == 1;
    let neg = (a.opp >> (C - 2)) & 3 == 3 && (a.own >> (C - 3)) & 1 == 1;
    (pos, neg)
}

/// Own-stone cells at offsets -4..=4 except the centre.
const SPAN9_NO_CENTRE: u32 = 0x1EF << (C - 4);

/// Line length and best 5-window count through the centre after placing an
/// own stone there, with the pairs it captures along this line removed.
/// Returns `(run_length_capped_at_9, best_window_count)`, i.e. what
/// `count_line_through` and `best_window_count` read after `make_move`,
/// except that a window count below 3 may be reported as 0 and a run below
/// 5 as 1 unless `exact` is set: most uses only compare them with 3, 4 and 5.
#[inline]
pub fn line_after_move(a: &Around, cap: (bool, bool), exact: bool) -> (i32, i32) {
    // Fewer than 2 other own stones within reach: no window of 3+, no five.
    // Captures only remove opponent stones, so they cannot change this.
    if !exact && (a.own & SPAN9_NO_CENTRE).count_ones() < 2 {
        return (1, 0);
    }
    let own = a.own | (1 << C);
    let mut opp = a.opp;
    if cap.0 {
        opp &= !(3 << (C + 1));
    }
    if cap.1 {
        opp &= !(3 << (C - 2));
    }
    let blk = opp | a.off;

    let fwd = (own >> (C + 1)).trailing_ones().min(4);
    let back = (own << (31 - (C - 1))).leading_ones().min(4);
    let line = 1 + fwd + back;

    let mut best = 0;
    for s in (C - 4)..=C {
        let m = 0x1F << s;
        if blk & m == 0 {
            best = best.max((own & m).count_ones());
        }
    }
    (line as i32, best as i32)
}

/// Whether a free-three pattern (`FREE_THREES`) of the centre's owner goes
/// through the centre, the centre stone being placed.
#[inline]
pub fn free_three_through(a: &Around) -> bool {
    const PATTERNS: [u32; 4] = pattern_masks();
    let own = a.own | (1 << C);
    let empty = !(own | a.opp | a.off) & N11;
    (0..=C).any(|s| {
        let wo = (own >> s) & 0x3F;
        let we = (empty >> s) & 0x3F;
        PATTERNS.iter().any(|&p| wo == p && we == !p & 0x3F)
    })
}

const fn pattern_masks() -> [u32; 4] {
    let mut out = [0u32; 4];
    let mut i = 0;
    while i < FREE_THREES.len() {
        let mut j = 0;
        while j < 6 {
            if FREE_THREES[i][j] != 0 {
                out[i] |= 1 << j;
            }
            j += 1;
        }
        i += 1;
    }
    out
}

/// `heuristic::quick_move_score`'s per-direction term (`directional_score`)
/// for the owner of `a`, on the board before the move.
#[inline]
pub fn directional_term(a: &Around) -> i32 {
    use super::heuristic::{
        SCORE_FOUR_CLOSED, SCORE_FOUR_OPEN, SCORE_THREE_CLOSED, SCORE_THREE_OPEN, SCORE_TWO_CLOSED,
        SCORE_TWO_OPEN,
    };
    // No adjacent own stone: a run of 1 scores 0.
    if a.own & (0b101 << (C - 1)) == 0 {
        return 0;
    }
    let pos = (a.own >> (C + 1)).trailing_ones().min(4);
    let neg = (a.own << (31 - (C - 1))).leading_ones().min(4);
    let total = 1 + pos + neg;
    let empty = a.empty();
    let left_open = (empty >> (C - neg - 1)) & 1 == 1;
    let right_open = (empty >> (C + pos + 1)) & 1 == 1;
    match (total, left_open as u32 + right_open as u32) {
        (n, _) if n >= 5 => 1_000_000,
        (4, 2) => SCORE_FOUR_OPEN,
        (4, 1) => SCORE_FOUR_CLOSED,
        (3, 2) => SCORE_THREE_OPEN,
        (3, 1) => SCORE_THREE_CLOSED,
        (2, 2) => SCORE_TWO_OPEN,
        (2, 1) => SCORE_TWO_CLOSED,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    #[test]
    fn nearby_moves_matches_board() {
        let mut rng = StdRng::seed_from_u64(8);
        assert_eq!(
            LineMasks::new(&Board::new())
                .nearby_moves(2)
                .iter()
                .collect::<Vec<_>>(),
            vec![(9, 9)]
        );
        for _ in 0..200 {
            let mut b = Board::new();
            let density = rng.gen_range(0.0..0.3);
            for row in b.cells.iter_mut() {
                for c in row.iter_mut() {
                    if rng.gen_bool(density) {
                        *c = if rng.gen_bool(0.5) {
                            Cell::Black
                        } else {
                            Cell::White
                        };
                    }
                }
            }
            let lm = LineMasks::new(&b);
            for r in 1..=2 {
                let a: Vec<_> = lm.nearby_moves(r).iter().collect();
                let e: Vec<_> = b.nearby_moves(r as i32).iter().collect();
                assert_eq!(a, e);
            }
        }
    }

    #[test]
    fn around_matches_cells() {
        let mut rng = StdRng::seed_from_u64(7);
        for _ in 0..50 {
            let mut b = Board::new();
            for row in b.cells.iter_mut() {
                for c in row.iter_mut() {
                    *c = match rng.gen_range(0..3) {
                        0 => Cell::Empty,
                        1 => Cell::Black,
                        _ => Cell::White,
                    };
                }
            }
            let lm = LineMasks::new(&b);
            for y in 0..BOARD_SIZE {
                for x in 0..BOARD_SIZE {
                    for (d, &(dx, dy)) in DIRECTIONS.iter().enumerate() {
                        let a = lm.around(x, y, d, Cell::Black);
                        for k in -5..=5i32 {
                            let bit = (k + C as i32) as u32;
                            let (nx, ny) = (x as i32 + k * dx, y as i32 + k * dy);
                            let expect = if Board::in_bounds(nx, ny) {
                                b.cells[ny as usize][nx as usize]
                            } else {
                                Cell::Empty
                            };
                            let off = !Board::in_bounds(nx, ny);
                            assert_eq!((a.off >> bit) & 1 == 1, off, "off ({x},{y}) d{d} k{k}");
                            assert_eq!((a.own >> bit) & 1 == 1, expect == Cell::Black);
                            assert_eq!((a.opp >> bit) & 1 == 1, expect == Cell::White);
                        }
                    }
                }
            }
        }
    }
}
