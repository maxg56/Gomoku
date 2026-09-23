use crate::board::*;

/// Result of checking victory
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Victory {
    None,
    Win(Cell),
}

/// Check if there is a line of 5+ starting at (x,y) in direction (dx,dy) for player
fn check_line(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> bool {
    if !Board::check_bounds(x, y, dx, dy, WIN_LINE as i32) {
        return false;
    }
    for i in 0..WIN_LINE as i32 {
        if board.cells[(y + i * dy) as usize][(x + i * dx) as usize] != player {
            return false;
        }
    }
    true
}

/// Check victory conditions on the board.
pub fn check_victory(board: &Board) -> Victory {
    // Win by captures
    if board.black_captures >= 5 {
        return Victory::Win(Cell::Black);
    }
    if board.white_captures >= 5 {
        return Victory::Win(Cell::White);
    }

    // `last_player`  = the player who just placed a stone (their turn is over).
    // `next_player`  = the player about to move (who could break the alignment).
    let last_player = board.turn.opponent();
    let next_player = board.turn;

    for &player in &[next_player, last_player] {
        for y in 0..BOARD_SIZE as i32 {
            for x in 0..BOARD_SIZE as i32 {
                for &(dx, dy) in &DIRECTIONS {
                    if check_line(board, x, y, dx, dy, player) {
                        if player == last_player {
                            // Endgame capture rule: the alignment wins only if the
                            // opponent cannot break it by capturing a stone in it.
                            let mut can_break = false;
                            for i in 0..WIN_LINE as i32 {
                                let sx = (x + dx * i) as usize;
                                let sy = (y + dy * i) as usize;
                                if board.is_capturable(sx, sy) {
                                    let mut test_board = board.clone();
                                    test_board.cells[sy][sx] = Cell::Empty;
                                    if check_victory_simple(&test_board) == Victory::None {
                                        can_break = true;
                                        break;
                                    }
                                }
                            }
                            // An opponent at 4 pairs may also capture any other pair
                            // of the aligned player: that 5th pair wins by capture.
                            if !can_break
                                && board.captures(next_player) >= 4
                                && has_capturable_pair(board, last_player)
                            {
                                can_break = true;
                            }
                            if can_break {
                                // The game goes on: the opponent must actually play the
                                // breaking capture. If they do and it is their 5th pair,
                                // the capture check above awards them the win on the next
                                // call; if they play anything else, the alignment is still
                                // on the board and wins on the next call (it is then
                                // found for `next_player`, without the capture test).
                                // We deliberately do NOT award an immediate victory to an
                                // opponent at 4 pairs: the capture has not been played.
                                return Victory::None;
                            }
                        }
                        return Victory::Win(player);
                    }
                }
            }
        }
    }
    Victory::None
}

/// Whether the opponent of `player` could capture a pair of `player` stones
/// anywhere on the board on their next move.
fn has_capturable_pair(board: &Board, player: Cell) -> bool {
    (0..BOARD_SIZE)
        .any(|y| (0..BOARD_SIZE).any(|x| board.cells[y][x] == player && board.is_capturable(x, y)))
}

/// Simple victory check (no endgame capture rule, used for recursion guard)
fn check_victory_simple(board: &Board) -> Victory {
    if board.black_captures >= 5 {
        return Victory::Win(Cell::Black);
    }
    if board.white_captures >= 5 {
        return Victory::Win(Cell::White);
    }
    for y in 0..BOARD_SIZE as i32 {
        for x in 0..BOARD_SIZE as i32 {
            let cell = board.cells[y as usize][x as usize];
            if cell == Cell::Empty {
                continue;
            }
            for &(dx, dy) in &DIRECTIONS {
                if check_line(board, x, y, dx, dy, cell) {
                    return Victory::Win(cell);
                }
            }
        }
    }
    Victory::None
}

#[cfg(test)]
fn match_pattern<const N: usize>(
    board: &Board,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    player: Cell,
    pattern: &[u8; N],
) -> bool {
    if !Board::check_bounds(x, y, dx, dy, N as i32) {
        return false;
    }
    for (i, &p) in pattern.iter().enumerate() {
        let nx = x + dx * i as i32;
        let ny = y + dy * i as i32;
        let expected = if p != 0 { player } else { Cell::Empty };
        if board.cells[ny as usize][nx as usize] != expected {
            return false;
        }
    }
    true
}

#[cfg(test)]
fn is_free_three(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> bool {
    FREE_THREES
        .iter()
        .any(|p| match_pattern(board, x, y, dx, dy, player, p))
}

/// Count how many distinct directions through (x,y) contain a pattern matched
/// by `detect`, where `len` is the pattern length.
///
/// Only windows that contain (x,y) are tested: a window of `len` cells contains
/// (x,y) iff it starts between `len - 1` cells before it and (x,y) itself.
/// Windows further back would detect patterns that already existed before the
/// move instead of patterns created by it.
#[cfg(test)]
fn count_patterns_through(
    board: &Board,
    x: usize,
    y: usize,
    player: Cell,
    len: i32,
    detect: fn(&Board, i32, i32, i32, i32, Cell) -> bool,
) -> usize {
    let xi = x as i32;
    let yi = y as i32;
    let span = len - 1;

    DIRECTIONS
        .iter()
        .filter(|&&(dx, dy)| {
            (0..=span).any(|back| detect(board, xi - dx * back, yi - dy * back, dx, dy, player))
        })
        .count()
}

/// `board` must already contain the stone played at (x,y).
/// Pattern-matching oracle for `creates_double_three` (tests only).
#[cfg(test)]
pub fn is_double_three_move(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    count_patterns_through(
        board,
        x,
        y,
        player,
        FREE_THREES[0].len() as i32,
        is_free_three,
    ) > 1
}

/// Check if a move is valid (not a double-three, unless it captures or makes
/// a five). Double-fours (and four-threes) are legal: the subject only forbids
/// double-threes.
///
/// A move that completes an alignment of 5+ is always legal (issue #38): the
/// win takes precedence over the double-three ban, whose purpose is to forbid
/// an unstoppable threat, not a move that already wins.
///
/// Allocation- and clone-free: the stone is placed virtually. Equivalent to
/// cloning the board, placing the stone and running `is_double_three_move`
/// (see `is_valid_move_reference`, checked by tests on random positions).
pub fn is_valid_move(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    if x >= BOARD_SIZE || y >= BOARD_SIZE {
        return false;
    }
    if board.cells[y][x] != Cell::Empty {
        return false;
    }
    // Captures exempt from forbidden-move rules. `capture_mask` does not read
    // (x,y), so the virtual stone does not matter.
    if board.capture_mask(x, y, player) != 0 {
        return true;
    }
    // The five test only runs on the rare double-three cells.
    !creates_double_three(board, x, y, player) || completes_five(board, x, y, player)
}

/// Whether playing `player` at the empty cell (x,y) makes an alignment of 5+
/// through it, the stone being placed virtually (no clone, no allocation).
fn completes_five(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    let (xi, yi) = (x as i32, y as i32);
    let is_player = |k: i32, dx: i32, dy: i32| {
        let (nx, ny) = (xi + k * dx, yi + k * dy);
        Board::in_bounds(nx, ny) && board.cells[ny as usize][nx as usize] == player
    };
    DIRECTIONS.iter().any(|&(dx, dy)| {
        let reach = |s: i32| {
            (1..WIN_LINE as i32)
                .take_while(|&k| is_player(s * k, dx, dy))
                .count()
        };
        1 + reach(1) + reach(-1) >= WIN_LINE
    })
}

/// Cell codes for the virtual line used by `creates_double_three`.
const V_EMPTY: u8 = 0;
const V_PLAYER: u8 = 1;
/// Opponent stone or off-board: never matches a free-three pattern cell.
const V_BLOCK: u8 = 2;

/// Whether playing `player` at the empty cell (x,y) creates two free-threes,
/// i.e. `is_double_three_move` on the board with the stone placed, without
/// modifying or cloning the board.
fn creates_double_three(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    const LEN: i32 = FREE_THREES[0].len() as i32; // 6
    const SPAN: i32 = LEN - 1; // windows containing (x,y) start 0..=5 cells before it
    let (xi, yi) = (x as i32, y as i32);
    let mut found = 0;
    for &(dx, dy) in &DIRECTIONS {
        // line[i] = cell at offset i - SPAN from (x,y), offsets -5..=5.
        let mut line = [V_BLOCK; (2 * SPAN + 1) as usize];
        for (i, slot) in line.iter_mut().enumerate() {
            let off = i as i32 - SPAN;
            let (nx, ny) = (xi + off * dx, yi + off * dy);
            if off == 0 {
                *slot = V_PLAYER;
            } else if Board::in_bounds(nx, ny) {
                let c = board.cells[ny as usize][nx as usize];
                *slot = if c == player {
                    V_PLAYER
                } else if c == Cell::Empty {
                    V_EMPTY
                } else {
                    V_BLOCK
                };
            }
        }
        let hit = (0..=SPAN as usize).any(|start| {
            let window = &line[start..start + LEN as usize];
            FREE_THREES
                .iter()
                .any(|p| p.iter().zip(window).all(|(&a, &b)| a == b))
        });
        if hit {
            found += 1;
            if found > 1 {
                return true;
            }
        }
    }
    false
}

/// Original clone-based implementation of `is_valid_move`, kept as a test oracle.
#[cfg(test)]
pub fn is_valid_move_reference(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    if x >= BOARD_SIZE || y >= BOARD_SIZE {
        return false;
    }
    if board.cells[y][x] != Cell::Empty {
        return false;
    }

    let mut test_board = board.clone();
    test_board.cells[y][x] = player;

    // Captures exempt from forbidden-move rules (per project spec)
    let captures = test_board.find_captures(x, y, player);
    if !captures.is_empty() {
        return true;
    }
    // A five is always legal (issue #38).
    if has_five_through(&test_board, x, y, player) {
        return true;
    }

    !is_double_three_move(&test_board, x, y, player)
}

/// Five-or-more alignment status through a given stone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FiveStatus {
    None,
    /// Every alignment through the stone may be broken by a single capture.
    Breakable,
    /// At least one alignment contains 5 consecutive non-capturable stones.
    Unbreakable,
}

/// Bounds of the run of `player` stones through (x,y) along (dx,dy):
/// returns the first cell of the run and its length.
fn run_through(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> (i32, i32, i32) {
    let is_player = |cx: i32, cy: i32| {
        Board::in_bounds(cx, cy) && board.cells[cy as usize][cx as usize] == player
    };
    let (mut sx, mut sy) = (x, y);
    while is_player(sx - dx, sy - dy) {
        sx -= dx;
        sy -= dy;
    }
    let mut len = 1;
    while is_player(sx + dx * len, sy + dy * len) {
        len += 1;
    }
    (sx, sy, len)
}

/// Whether (x,y) (a `player` stone) belongs to an alignment of 5+, and whether
/// the opponent could break it by capturing on their next move.
///
/// Conservative: an alignment is `Unbreakable` only if it contains 5 consecutive
/// stones none of which is capturable. Otherwise it is `Breakable`, even if no
/// single capture would actually break it; the search then simply continues
/// one more ply and the five is confirmed by the `prev_move` check.
fn five_status_through(board: &Board, x: usize, y: usize, player: Cell) -> FiveStatus {
    let mut status = FiveStatus::None;
    for &(dx, dy) in &DIRECTIONS {
        let (sx, sy, len) = run_through(board, x as i32, y as i32, dx, dy, player);
        if len < WIN_LINE as i32 {
            continue;
        }
        let mut safe = 0;
        for i in 0..len {
            let (cx, cy) = ((sx + dx * i) as usize, (sy + dy * i) as usize);
            if board.is_capturable(cx, cy) {
                safe = 0;
            } else {
                safe += 1;
                if safe >= WIN_LINE {
                    return FiveStatus::Unbreakable;
                }
            }
        }
        status = FiveStatus::Breakable;
    }
    status
}

/// Whether the stone at `board.last_move` is part of an alignment of 5+.
/// Once `check_victory_fast` returned `None`, such a five is a breakable one
/// (or the opponent is at 4 pairs with a pair to capture): the player to move
/// must break it, or win, by a capture or lose.
pub fn last_move_in_five(board: &Board) -> bool {
    let Some((lx, ly)) = board.last_move else {
        return false;
    };
    let cell = board.cells[ly][lx];
    cell != Cell::Empty && has_five_through(board, lx, ly, cell)
}

/// Whether (x,y) belongs to an alignment of 5+ `player` stones (no capture test).
pub fn has_five_through(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    DIRECTIONS.iter().any(|&(dx, dy)| {
        run_through(board, x as i32, y as i32, dx, dy, player).2 >= WIN_LINE as i32
    })
}

/// Whether an alignment of 5+ `player` stones goes through (x,y), or through a
/// neighbour of (x,y) if that stone has since been captured.
///
/// A captured pair can never lie along the run of a five (the flanking stone
/// would have to be inside the run), so when the stone at (x,y) was captured
/// out of a longer run, what is left of that run touches (x,y).
pub fn has_five_around(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    if board.cells[y][x] == player {
        return has_five_through(board, x, y, player);
    }
    let (xi, yi) = (x as i32, y as i32);
    DIRECTIONS.iter().any(|&(dx, dy)| {
        [1, -1].iter().any(|&s| {
            let (nx, ny) = (xi + dx * s, yi + dy * s);
            Board::in_bounds(nx, ny)
                && board.cells[ny as usize][nx as usize] == player
                && run_through(board, nx, ny, dx, dy, player).2 >= WIN_LINE as i32
        })
    })
}

/// Quick victory check used in the AI search, including the endgame capture rule.
///
/// When `board.last_move` is set, only the lines through the last two stones are
/// checked instead of scanning all 361 cells. `last_move` and `prev_move` are
/// saved/restored by `make_move`/`undo_move`, so this is safe inside the minimax
/// tree.
///
/// - A five made by the last move wins only if the opponent cannot break it by a
///   capture, nor capture any pair as their 5th. Otherwise the search continues
///   so the opponent can try (a 5th pair then wins via the capture count).
/// - A five through `prev_move` still on the board means the opponent just had
///   their chance to break it and did not: its owner wins.
pub fn check_victory_fast(board: &Board) -> Victory {
    if board.black_captures >= 5 {
        return Victory::Win(Cell::Black);
    }
    if board.white_captures >= 5 {
        return Victory::Win(Cell::White);
    }

    if let Some((lx, ly)) = board.last_move {
        let cell = board.cells[ly][lx];
        if cell == Cell::Empty {
            return Victory::None;
        }

        // Breakable five from the previous move that was not broken.
        if let Some((px, py)) = board.prev_move {
            let prev = cell.opponent();
            if has_five_around(board, px, py, prev) {
                return Victory::Win(prev);
            }
        }

        if five_status_through(board, lx, ly, cell) == FiveStatus::Unbreakable {
            // Opponent at 4 pairs with any pair to capture: the game goes on
            // (rare, so the full scan stays out of the common path).
            if board.captures(cell.opponent()) >= 4 && has_capturable_pair(board, cell) {
                return Victory::None;
            }
            return Victory::Win(cell);
        }
        return Victory::None;
    }

    // Fallback full scan when last_move is unavailable (e.g. initial board).
    for y in 0..BOARD_SIZE as i32 {
        for x in 0..BOARD_SIZE as i32 {
            let cell = board.cells[y as usize][x as usize];
            if cell == Cell::Empty {
                continue;
            }
            for &(dx, dy) in &DIRECTIONS {
                if check_line(board, x, y, dx, dy, cell) {
                    return Victory::Win(cell);
                }
            }
        }
    }
    Victory::None
}
