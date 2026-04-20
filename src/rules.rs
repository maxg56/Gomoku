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
                            if can_break {
                                // If capturing would give the opponent their 5th pair,
                                // the opponent wins by capture instead of a draw.
                                if board.captures(next_player) >= 4 {
                                    return Victory::Win(next_player);
                                }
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

fn is_free_three(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> bool {
    FREE_THREES
        .iter()
        .any(|p| match_pattern(board, x, y, dx, dy, player, p))
}

fn is_four(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> bool {
    FREE_FOURS
        .iter()
        .any(|p| match_pattern(board, x, y, dx, dy, player, p))
}

/// Check if placing a stone at (x,y) creates a double-three (forbidden move)
pub fn is_double_three_move(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    let xi = x as i32;
    let yi = y as i32;
    let mut free_three_count = 0;

    // Horizontal
    for col in (xi - 6).max(0)..=xi {
        if is_free_three(board, col, yi, 1, 0, player) {
            free_three_count += 1;
            break;
        }
    }

    // Vertical
    for row in (yi - 6).max(0)..=yi {
        if is_free_three(board, xi, row, 0, 1, player) {
            free_three_count += 1;
            break;
        }
    }

    // Diagonal \ (col and row increase together)
    for offset in 0..7 {
        let col = xi - 6 + offset;
        let row = yi - 6 + offset;
        if col < 0 || row < 0 {
            continue;
        }
        if is_free_three(board, col, row, 1, 1, player) {
            free_three_count += 1;
            break;
        }
    }

    // Anti-diagonal / (col increases, row decreases)
    for offset in 0..7 {
        let col = xi - 6 + offset;
        let row = yi + 6 - offset;
        if col < 0 || row < 0 || row >= BOARD_SIZE as i32 {
            continue;
        }
        if is_free_three(board, col, row, 1, -1, player) {
            free_three_count += 1;
            break;
        }
    }

    free_three_count > 1
}

/// Check if placing a stone at (x,y) creates a double-four (forbidden move)
pub fn is_double_four_move(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    let xi = x as i32;
    let yi = y as i32;
    let mut four_count = 0;

    // Horizontal
    for col in (xi - 4).max(0)..=xi {
        if is_four(board, col, yi, 1, 0, player) {
            four_count += 1;
            break;
        }
    }

    // Vertical
    for row in (yi - 4).max(0)..=yi {
        if is_four(board, xi, row, 0, 1, player) {
            four_count += 1;
            break;
        }
    }

    // Diagonal \
    for offset in 0..5 {
        let col = xi - 4 + offset;
        let row = yi - 4 + offset;
        if col < 0 || row < 0 {
            continue;
        }
        if is_four(board, col, row, 1, 1, player) {
            four_count += 1;
            break;
        }
    }

    // Anti-diagonal /
    for offset in 0..5 {
        let col = xi - 4 + offset;
        let row = yi + 4 - offset;
        if col < 0 || row < 0 || row >= BOARD_SIZE as i32 {
            continue;
        }
        if is_four(board, col, row, 1, -1, player) {
            four_count += 1;
            break;
        }
    }

    four_count > 1
}

/// Check if a move is valid (not double-three/double-four, unless it captures)
pub fn is_valid_move(board: &Board, x: usize, y: usize, player: Cell) -> bool {
    if x >= BOARD_SIZE || y >= BOARD_SIZE {
        return false;
    }
    if board.cells[y][x] != Cell::Empty {
        return false;
    }

    let mut test_board = board.clone();
    test_board.cells[y][x] = player;

    // Captures exempt from forbidden-move rules (per project spec)
    let captures = test_board.find_captures_at(x, y, player);
    if !captures.is_empty() {
        return true;
    }

    !is_double_three_move(&test_board, x, y, player)
        && !is_double_four_move(&test_board, x, y, player)
}

/// Quick victory check used in the AI search (no endgame capture rule for speed).
///
/// When `board.last_move` is set, only the 4 directions through the last stone
/// are checked — at most 4 × 5 = 20 `check_line` calls instead of scanning all
/// 361 cells.  `last_move` is correctly saved/restored by `make_move`/`undo_move`,
/// so this is safe inside the minimax tree.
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
        let lxi = lx as i32;
        let lyi = ly as i32;
        for &(dx, dy) in &DIRECTIONS {
            // Try all starting positions that include (lx, ly) in a 5-line.
            for back in 0..WIN_LINE as i32 {
                let sx = lxi - dx * back;
                let sy = lyi - dy * back;
                if check_line(board, sx, sy, dx, dy, cell) {
                    return Victory::Win(cell);
                }
            }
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
