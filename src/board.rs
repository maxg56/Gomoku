use rand::Rng;

pub const BOARD_SIZE: usize = 19;
pub const WIN_LINE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Cell {
    Empty,
    Black,
    White,
}

impl Cell {
    pub fn opponent(self) -> Cell {
        match self {
            Cell::Black => Cell::White,
            Cell::White => Cell::Black,
            Cell::Empty => Cell::Empty,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Cell::Empty => 0,
            Cell::Black => 1,
            Cell::White => 2,
        }
    }
}

/// Number of threat classes tracked per player in `Board::threat_cache`.
pub const THREAT_KINDS: usize = 4;

/// The 4 main directions (we check both signs for each)
pub const DIRECTIONS: [(i32, i32); 4] = [
    (1, 0),  // Horizontal
    (0, 1),  // Vertical
    (1, 1),  // Diagonal \
    (1, -1), // Anti-diagonal /
];

/// Free-three patterns (6-cell windows): 1 = player stone, 0 = empty
pub const FREE_THREES: [[u8; 6]; 4] = [
    [0, 0, 1, 1, 1, 0],
    [0, 1, 1, 1, 0, 0],
    [0, 1, 0, 1, 1, 0],
    [0, 1, 1, 0, 1, 0],
];

/// Zobrist hashing table (lazily initialized, thread-safe)
use std::sync::OnceLock;

static ZOBRIST_TABLE: OnceLock<Box<[[[u64; 3]; BOARD_SIZE]; BOARD_SIZE]>> = OnceLock::new();
static ZOBRIST_TABLE2: OnceLock<Box<[[[u64; 3]; BOARD_SIZE]; BOARD_SIZE]>> = OnceLock::new();

fn get_zobrist_table() -> &'static [[[u64; 3]; BOARD_SIZE]; BOARD_SIZE] {
    ZOBRIST_TABLE.get_or_init(|| {
        let mut rng = rand::thread_rng();
        let mut table = Box::new([[[0u64; 3]; BOARD_SIZE]; BOARD_SIZE]);
        for x in 0..BOARD_SIZE {
            for y in 0..BOARD_SIZE {
                for c in 0..3 {
                    table[x][y][c] = rng.gen();
                }
            }
        }
        table
    })
}

fn get_zobrist_table2() -> &'static [[[u64; 3]; BOARD_SIZE]; BOARD_SIZE] {
    ZOBRIST_TABLE2.get_or_init(|| {
        let mut rng = rand::thread_rng();
        let mut table = Box::new([[[0u64; 3]; BOARD_SIZE]; BOARD_SIZE]);
        for x in 0..BOARD_SIZE {
            for y in 0..BOARD_SIZE {
                for c in 0..3 {
                    table[x][y][c] = rng.gen();
                }
            }
        }
        table
    })
}

/// Number of distinct capture-count keys per colour. Counts are clamped to
/// `CAPTURE_KEYS - 1` (a game ends at 5 pairs, but a search may overshoot).
const CAPTURE_KEYS: usize = 16;

/// Zobrist keys for capture counts: `[hash_no][colour][pairs]`.
/// `pairs == 0` maps to 0 so a capture-free position hashes like before.
static ZOBRIST_CAPTURES: OnceLock<[[[u64; CAPTURE_KEYS]; 2]; 2]> = OnceLock::new();

fn get_zobrist_captures() -> &'static [[[u64; CAPTURE_KEYS]; 2]; 2] {
    ZOBRIST_CAPTURES.get_or_init(|| {
        let mut rng = rand::thread_rng();
        let mut keys = [[[0u64; CAPTURE_KEYS]; 2]; 2];
        for per_hash in keys.iter_mut() {
            for per_colour in per_hash.iter_mut() {
                for key in per_colour.iter_mut().skip(1) {
                    *key = rng.gen();
                }
            }
        }
        keys
    })
}

/// Zobrist keys (primary, secondary) for `pairs` captured by colour `idx`
/// (0 = Black, 1 = White).
#[inline]
fn capture_keys(idx: usize, pairs: u8) -> (u64, u64) {
    let keys = get_zobrist_captures();
    let n = (pairs as usize).min(CAPTURE_KEYS - 1);
    (keys[0][idx][n], keys[1][idx][n])
}

/// The 8 signed directions, in the order used by capture bitmasks:
/// bit `2 * d` is `DIRECTIONS[d]`, bit `2 * d + 1` is its opposite.
pub const SIGNED_DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
];

/// Stones removed by one move: at most 2 per signed direction (16).
/// Fixed-size so that `make_move` never allocates. All captured stones have
/// the colour of the opponent of the player who moved.
#[derive(Clone, Copy)]
pub struct Captured {
    cells: [(u8, u8); 16],
    len: u8,
}

impl Captured {
    pub const EMPTY: Captured = Captured {
        cells: [(0, 0); 16],
        len: 0,
    };

    #[inline]
    pub fn push(&mut self, x: usize, y: usize) {
        self.cells[self.len as usize] = (x as u8, y as u8);
        self.len += 1;
    }

    /// Number of captured stones (twice the number of pairs).
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Captured stone coordinates `(x, y)`.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.cells[..self.len as usize]
            .iter()
            .map(|&(x, y)| (x as usize, y as usize))
    }
}

/// Fixed-capacity list of board cells (never allocates; at most 361 entries).
#[derive(Clone)]
pub struct MoveList {
    moves: [(u8, u8); BOARD_SIZE * BOARD_SIZE],
    len: usize,
}

impl MoveList {
    pub fn new() -> Self {
        MoveList {
            moves: [(0, 0); BOARD_SIZE * BOARD_SIZE],
            len: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, x: usize, y: usize) {
        self.moves[self.len] = (x as u8, y as u8);
        self.len += 1;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn get(&self, i: usize) -> (usize, usize) {
        let (x, y) = self.moves[i];
        (x as usize, y as usize)
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.moves[..self.len]
            .iter()
            .map(|&(x, y)| (x as usize, y as usize))
    }
}

impl Default for MoveList {
    fn default() -> Self {
        Self::new()
    }
}

/// Data needed to undo a move
#[derive(Clone, Copy)]
pub struct MoveUndo {
    pub x: usize,
    pub y: usize,
    pub player: Cell,
    pub captured: Captured,
    pub old_black_captures: u8,
    pub old_white_captures: u8,
    pub old_hash: u64,
    pub old_last_move: Option<(usize, usize)>,
    pub old_prev_move: Option<(usize, usize)>,
    pub old_score_cache: [i32; 2],
    pub old_score_cache_valid: bool,
    pub old_capturable_cache: [i32; 2],
    pub old_capturable_cache_valid: bool,
    pub old_hash2: u64,
    pub old_threat_cache: [[i32; THREAT_KINDS]; 2],
    pub old_threat_cache_valid: bool,
}

#[derive(Clone)]
pub struct Board {
    pub cells: [[Cell; BOARD_SIZE]; BOARD_SIZE],
    pub black_captures: u8, // number of pairs captured by Black
    pub white_captures: u8,
    pub turn: Cell,
    pub zobrist_hash: u64,
    /// Second independent Zobrist hash for TT collision verification.
    pub zobrist_hash2: u64,
    pub move_count: u32,
    pub last_move: Option<(usize, usize)>,
    /// Move played just before `last_move` (by the other player). Used by
    /// `rules::check_victory_fast` to detect a breakable five that the
    /// opponent failed to break on their turn.
    pub prev_move: Option<(usize, usize)>,
    /// Incremental positional-score cache: [black_score, white_score].
    /// Maintained by heuristic::make_move_with_caches.
    pub score_cache: [i32; 2],
    pub score_cache_valid: bool,
    /// Incremental capturable-stone cache: [black_capturable, white_capturable].
    /// Maintained by heuristic::make_move_with_caches.
    pub capturable_cache: [i32; 2],
    pub capturable_cache_valid: bool,
    /// Incremental threat cache: [player_idx][five, four_open, four, three_open]
    /// (per-line threat classes, see `ai::heuristic::patterns`).
    /// Maintained by heuristic::make_move_with_caches.
    pub threat_cache: [[i32; THREAT_KINDS]; 2],
    pub threat_cache_valid: bool,
}

impl Board {
    pub fn new() -> Self {
        let mut board = Board {
            cells: [[Cell::Empty; BOARD_SIZE]; BOARD_SIZE],
            black_captures: 0,
            white_captures: 0,
            turn: Cell::Black,
            zobrist_hash: 0,
            zobrist_hash2: 0,
            move_count: 0,
            last_move: None,
            prev_move: None,
            score_cache: [0; 2],
            score_cache_valid: false,
            capturable_cache: [0; 2],
            capturable_cache_valid: false,
            threat_cache: [[0; THREAT_KINDS]; 2],
            threat_cache_valid: false,
        };
        let _ = get_zobrist_table();
        let _ = get_zobrist_table2();
        board.recompute_hash();
        board
    }

    /// Recompute both Zobrist hashes from scratch (stones + capture counts).
    /// Needed after editing `cells` or capture counts directly instead of via `make_move`.
    pub fn recompute_hash(&mut self) {
        let table = get_zobrist_table();
        let table2 = get_zobrist_table2();
        let (b1, b2) = capture_keys(0, self.black_captures);
        let (w1, w2) = capture_keys(1, self.white_captures);
        self.zobrist_hash = b1 ^ w1;
        self.zobrist_hash2 = b2 ^ w2;
        for x in 0..BOARD_SIZE {
            for y in 0..BOARD_SIZE {
                let c = self.cells[y][x];
                if c != Cell::Empty {
                    self.zobrist_hash ^= table[x][y][c.index()];
                    self.zobrist_hash2 ^= table2[x][y][c.index()];
                }
            }
        }
    }

    pub fn in_bounds(x: i32, y: i32) -> bool {
        x >= 0 && x < BOARD_SIZE as i32 && y >= 0 && y < BOARD_SIZE as i32
    }

    #[cfg(test)]
    pub fn get(&self, x: i32, y: i32) -> Cell {
        if Self::in_bounds(x, y) {
            self.cells[y as usize][x as usize]
        } else {
            Cell::Empty // out of bounds treated as empty for safety
        }
    }

    /// Check bounds for a line of `length` cells starting at (x,y) in direction (dx,dy)
    pub fn check_bounds(x: i32, y: i32, dx: i32, dy: i32, length: i32) -> bool {
        let ex = x + dx * (length - 1);
        let ey = y + dy * (length - 1);
        Self::in_bounds(x, y) && Self::in_bounds(ex, ey)
    }

    /// Find all captures when placing `player` at (x,y)
    /// Returns list of (cx, cy) positions that get captured
    pub fn find_captures(&self, x: usize, y: usize, player: Cell) -> Vec<(usize, usize)> {
        let mask = self.capture_mask(x, y, player);
        let mut captures = Vec::new();
        for (bit, &(dx, dy)) in SIGNED_DIRECTIONS.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                for k in 1..=2 {
                    captures.push(((x as i32 + k * dx) as usize, (y as i32 + k * dy) as usize));
                }
            }
        }
        captures
    }

    /// Bitmask of the signed directions (see `SIGNED_DIRECTIONS`) in which
    /// placing `player` at (x,y) captures a pair. Only reads the cells at
    /// distance 1..=3 from (x,y), never (x,y) itself, so it gives the same
    /// answer whether or not the stone is already on the board.
    #[inline]
    pub fn capture_mask(&self, x: usize, y: usize, player: Cell) -> u8 {
        let opponent = player.opponent();
        let xi = x as i32;
        let yi = y as i32;
        let mut mask = 0u8;
        for (bit, &(dx, dy)) in SIGNED_DIRECTIONS.iter().enumerate() {
            let (x3, y3) = (xi + 3 * dx, yi + 3 * dy);
            if !Self::in_bounds(x3, y3) {
                continue;
            }
            if self.cells[(yi + dy) as usize][(xi + dx) as usize] == opponent
                && self.cells[(yi + 2 * dy) as usize][(xi + 2 * dx) as usize] == opponent
                && self.cells[y3 as usize][x3 as usize] == player
            {
                mask |= 1 << bit;
            }
        }
        mask
    }

    /// Place a stone and perform captures. Returns undo data.
    pub fn make_move(&mut self, x: usize, y: usize, player: Cell) -> MoveUndo {
        let table = get_zobrist_table();
        let table2 = get_zobrist_table2();
        let undo = MoveUndo {
            x,
            y,
            player,
            captured: Captured::EMPTY,
            old_black_captures: self.black_captures,
            old_white_captures: self.white_captures,
            old_hash: self.zobrist_hash,
            old_hash2: self.zobrist_hash2,
            old_last_move: self.last_move,
            old_prev_move: self.prev_move,
            old_score_cache: self.score_cache,
            old_score_cache_valid: self.score_cache_valid,
            old_capturable_cache: self.capturable_cache,
            old_capturable_cache_valid: self.capturable_cache_valid,
            old_threat_cache: self.threat_cache,
            old_threat_cache_valid: self.threat_cache_valid,
        };

        // Place stone
        self.cells[y][x] = player;
        self.zobrist_hash ^= table[x][y][player.index()];
        self.zobrist_hash2 ^= table2[x][y][player.index()];

        // Find and apply captures
        let mask = self.capture_mask(x, y, player);
        let mut undo = undo;
        if mask != 0 {
            let opp = player.opponent().index();
            for (bit, &(dx, dy)) in SIGNED_DIRECTIONS.iter().enumerate() {
                if mask & (1 << bit) == 0 {
                    continue;
                }
                for k in 1..=2 {
                    let cx = (x as i32 + k * dx) as usize;
                    let cy = (y as i32 + k * dy) as usize;
                    undo.captured.push(cx, cy);
                    self.zobrist_hash ^= table[cx][cy][opp];
                    self.zobrist_hash2 ^= table2[cx][cy][opp];
                    self.cells[cy][cx] = Cell::Empty;
                }
            }
        }

        // Capturable and threat caches are stale until the heuristic update helpers are called.
        self.capturable_cache_valid = false;
        self.threat_cache_valid = false;

        // Update capture counts
        let pairs = mask.count_ones() as u8;
        if pairs > 0 {
            let (idx, count) = match player {
                Cell::Black => (0, &mut self.black_captures),
                _ => (1, &mut self.white_captures),
            };
            let (old1, old2) = capture_keys(idx, *count);
            *count += pairs;
            let (new1, new2) = capture_keys(idx, *count);
            self.zobrist_hash ^= old1 ^ new1;
            self.zobrist_hash2 ^= old2 ^ new2;
        }

        self.move_count += 1;
        self.prev_move = self.last_move;
        self.last_move = Some((x, y));
        self.turn = player.opponent();

        undo
    }

    /// Undo a move
    pub fn undo_move(&mut self, undo: &MoveUndo) {
        // Restore captured stones
        let opponent = undo.player.opponent();
        for (cx, cy) in undo.captured.iter() {
            self.cells[cy][cx] = opponent;
        }

        // Remove placed stone
        self.cells[undo.y][undo.x] = Cell::Empty;

        // Restore state
        self.black_captures = undo.old_black_captures;
        self.white_captures = undo.old_white_captures;
        self.zobrist_hash = undo.old_hash;
        self.zobrist_hash2 = undo.old_hash2;
        self.move_count -= 1;
        self.turn = undo.player;
        self.last_move = undo.old_last_move;
        self.prev_move = undo.old_prev_move;
        self.score_cache = undo.old_score_cache;
        self.score_cache_valid = undo.old_score_cache_valid;
        self.capturable_cache = undo.old_capturable_cache;
        self.capturable_cache_valid = undo.old_capturable_cache_valid;
        self.threat_cache = undo.old_threat_cache;
        self.threat_cache_valid = undo.old_threat_cache_valid;
    }

    /// Count consecutive stones of `player` starting at (x,y) in direction (dx,dy)
    #[cfg(test)]
    pub fn count_consecutive(&self, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> i32 {
        let mut count = 0;
        for i in 0..WIN_LINE as i32 {
            let nx = x + i * dx;
            let ny = y + i * dy;
            if !Self::in_bounds(nx, ny) {
                break;
            }
            if self.cells[ny as usize][nx as usize] == player {
                count += 1;
            } else {
                break;
            }
        }
        count
    }

    /// Count consecutive stones of `player` through `(x, y)` in both signs of `(dx, dy)`.
    /// `(x, y)` itself must hold a `player` stone.
    #[cfg(test)]
    pub fn count_line_through(&self, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> i32 {
        self.count_consecutive(x, y, dx, dy, player)
            + self.count_consecutive(x, y, -dx, -dy, player)
            - 1
    }

    /// Best 5-cell window along `(dx, dy)` that contains `(x, y)` and no opponent stone:
    /// returns the number of `player` stones in it (0 if every window is blocked).
    /// Unlike `count_consecutive`, this is bidirectional and sees broken shapes such as
    /// `XX_XX` (4) or `X_XX` (3), i.e. real "fours" and "threes" in Gomoku terms.
    #[cfg(test)]
    pub fn best_window_count(&self, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> i32 {
        const SPAN: i32 = WIN_LINE as i32 - 1;
        // -1 = blocked (opponent or off-board), 0 = empty, 1 = player
        let mut line = [-1i8; 2 * SPAN as usize + 1];
        for (i, slot) in line.iter_mut().enumerate() {
            let off = i as i32 - SPAN;
            let (nx, ny) = (x + off * dx, y + off * dy);
            if !Self::in_bounds(nx, ny) {
                continue;
            }
            let c = self.cells[ny as usize][nx as usize];
            *slot = if c == player {
                1
            } else if c == Cell::Empty {
                0
            } else {
                -1
            };
        }

        let mut best = 0;
        for start in 0..WIN_LINE {
            let window = &line[start..start + WIN_LINE];
            if window.iter().any(|&c| c < 0) {
                continue;
            }
            let stones = window.iter().filter(|&&c| c == 1).count() as i32;
            best = best.max(stones);
        }
        best
    }

    /// Find empty cells within `radius` of any occupied cell
    #[cfg(test)]
    pub fn find_nearby_moves(&self, radius: i32) -> Vec<(usize, usize)> {
        self.nearby_moves(radius).iter().collect()
    }

    /// Allocation-free `find_nearby_moves`: same cells, same order (stones in
    /// row-major order, then their neighbourhood row by row). Returns the
    /// centre when the board is empty, nothing when it is full.
    pub fn nearby_moves(&self, radius: i32) -> MoveList {
        let mut seen = [0u32; BOARD_SIZE];
        let mut list = MoveList::new();

        for y in 0..BOARD_SIZE {
            for x in 0..BOARD_SIZE {
                if self.cells[y][x] == Cell::Empty {
                    continue;
                }
                let (x0, x1) = (
                    (x as i32 - radius).max(0) as usize,
                    (x as i32 + radius).min(BOARD_SIZE as i32 - 1) as usize,
                );
                let (y0, y1) = (
                    (y as i32 - radius).max(0) as usize,
                    (y as i32 + radius).min(BOARD_SIZE as i32 - 1) as usize,
                );
                for (uy, seen_row) in seen.iter_mut().enumerate().take(y1 + 1).skip(y0) {
                    for ux in x0..=x1 {
                        if self.cells[uy][ux] == Cell::Empty && *seen_row & (1 << ux) == 0 {
                            *seen_row |= 1 << ux;
                            list.push(ux, uy);
                        }
                    }
                }
            }
        }

        // Empty list: empty board (play the centre) or full board (no move;
        // the centre would be an occupied cell, issue #52).
        if list.is_empty() && self.cells.iter().flatten().all(|&c| c == Cell::Empty) {
            list.push(BOARD_SIZE / 2, BOARD_SIZE / 2);
        }
        list
    }

    /// Get the number of captures (pairs) for a player
    pub fn captures(&self, player: Cell) -> u8 {
        match player {
            Cell::Black => self.black_captures,
            Cell::White => self.white_captures,
            _ => 0,
        }
    }

    /// Check if a stone at (x,y) is capturable by the opponent on the next move
    pub fn is_capturable(&self, x: usize, y: usize) -> bool {
        let color = self.cells[y][x];
        if color == Cell::Empty {
            return false;
        }
        let opp = color.opponent();
        let xi = x as i32;
        let yi = y as i32;

        for &(ddx, ddy) in &SIGNED_DIRECTIONS {
            // Need 2 cells ahead and 1 behind on the board.
            let (ax, ay) = (xi + 2 * ddx, yi + 2 * ddy);
            let (bx, by) = (xi - ddx, yi - ddy);
            if !Self::in_bounds(ax, ay) || !Self::in_bounds(bx, by) {
                continue;
            }
            if self.cells[(yi + ddy) as usize][(xi + ddx) as usize] == color {
                let behind = self.cells[by as usize][bx as usize];
                let ahead2 = self.cells[ay as usize][ax as usize];
                if (behind == opp && ahead2 == Cell::Empty)
                    || (behind == Cell::Empty && ahead2 == opp)
                {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod hash_tests {
    use super::*;

    /// Original `is_capturable` (bounds-checked `get`), as an oracle.
    fn is_capturable_reference(b: &Board, x: usize, y: usize) -> bool {
        let color = b.cells[y][x];
        if color == Cell::Empty {
            return false;
        }
        let opp = color.opponent();
        let (xi, yi) = (x as i32, y as i32);
        for &(dx, dy) in &DIRECTIONS {
            for &sign in &[1i32, -1] {
                let (ddx, ddy) = (dx * sign, dy * sign);
                if !Board::check_bounds(xi, yi, ddx, ddy, 3)
                    || !Board::check_bounds(xi, yi, -ddx, -ddy, 2)
                {
                    continue;
                }
                if b.get(xi + ddx, yi + ddy) == color {
                    let behind = b.get(xi - ddx, yi - ddy);
                    let ahead2 = b.get(xi + 2 * ddx, yi + 2 * ddy);
                    if (behind == opp && ahead2 == Cell::Empty)
                        || (behind == Cell::Empty && ahead2 == opp)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    #[test]
    fn is_capturable_matches_reference() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(11);
        let mut hits = 0;
        for _ in 0..200 {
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
            for y in 0..BOARD_SIZE {
                for x in 0..BOARD_SIZE {
                    let r = is_capturable_reference(&b, x, y);
                    assert_eq!(b.is_capturable(x, y), r, "({x},{y})");
                    hits += usize::from(r);
                }
            }
        }
        assert!(hits > 1000);
    }

    /// Black at (5,9), White at (6,9),(7,9): Black playing (8,9) captures the pair.
    fn capture_setup() -> Board {
        let mut b = Board::new();
        b.make_move(5, 9, Cell::Black);
        b.make_move(6, 9, Cell::White);
        b.make_move(10, 3, Cell::Black);
        b.make_move(7, 9, Cell::White);
        b
    }

    #[test]
    fn hash_includes_capture_counts() {
        let mut a = Board::new();
        a.cells[9][9] = Cell::Black;
        a.cells[9][10] = Cell::White;
        a.recompute_hash();

        let mut b = a.clone();
        b.black_captures = 2;
        b.recompute_hash();
        assert_ne!(a.zobrist_hash, b.zobrist_hash);
        assert_ne!(a.zobrist_hash2, b.zobrist_hash2);

        let mut w = a.clone();
        w.white_captures = 2;
        w.recompute_hash();
        assert_ne!(
            w.zobrist_hash, b.zobrist_hash,
            "colours must not share keys"
        );
        assert_ne!(w.zobrist_hash, a.zobrist_hash);
    }

    #[test]
    fn capture_move_hash_matches_recompute_and_undo_restores() {
        let mut b = capture_setup();
        let (h1, h2) = (b.zobrist_hash, b.zobrist_hash2);

        let undo = b.make_move(8, 9, Cell::Black);
        assert_eq!(b.black_captures, 1);
        assert_eq!(b.cells[9][6], Cell::Empty);

        let mut fresh = b.clone();
        fresh.recompute_hash();
        assert_eq!(
            b.zobrist_hash, fresh.zobrist_hash,
            "incremental != recompute"
        );
        assert_eq!(b.zobrist_hash2, fresh.zobrist_hash2);

        b.undo_move(&undo);
        assert_eq!((b.zobrist_hash, b.zobrist_hash2), (h1, h2));
        let mut fresh = b.clone();
        fresh.recompute_hash();
        assert_eq!((fresh.zobrist_hash, fresh.zobrist_hash2), (h1, h2));
    }

    #[test]
    fn same_stones_after_capture_differ_by_hash() {
        // Reach a position by capturing, then rebuild the same stones without captures.
        let mut b = capture_setup();
        b.make_move(8, 9, Cell::Black);

        let mut same_stones = Board::new();
        same_stones.cells = b.cells;
        same_stones.recompute_hash();
        assert_ne!(b.zobrist_hash, same_stones.zobrist_hash);

        same_stones.black_captures = b.black_captures;
        same_stones.recompute_hash();
        assert_eq!(b.zobrist_hash, same_stones.zobrist_hash);
        assert_eq!(b.zobrist_hash2, same_stones.zobrist_hash2);
    }
}
