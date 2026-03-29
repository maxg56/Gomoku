use crate::board::*;

/// Pattern scores for alignments
const SCORE_FIVE: i32 = 100_000;
const SCORE_FOUR: i32 = 50_000;
const SCORE_THREE: i32 = 2_000;
const SCORE_TWO: i32 = 100;

/// Evaluate a board position from the perspective of `player`
pub fn evaluate_position(board: &Board, player: Cell) -> i32 {
    let opponent = player.opponent();

    let player_score = evaluate_player(board, player);
    let opponent_score = evaluate_player(board, opponent);

    // Capture bonus
    let capture_bonus = board.captures(player) as i32 * 50;

    // Penalty for opponent threats — more opponent threats = worse for player.
    let opponent_threats = detect_critical_threats(board, opponent);
    let defense_penalty = opponent_threats * 25_000;

    // Attack potential
    let attack_bonus = calculate_attack_potential(board, player);

    player_score - (opponent_score * 12 / 10) + capture_bonus - defense_penalty + attack_bonus
}

/// Evaluate all positions for a player
fn evaluate_player(board: &Board, player: Cell) -> i32 {
    let mut score = 0i32;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] == player {
                for &(dx, dy) in &DIRECTIONS {
                    score += evaluate_direction(board, x as i32, y as i32, dx, dy, player);
                }
            }
        }
    }

    score / 2 // Each line is counted from both directions
}

/// Evaluate a direction from position (x,y) using a sliding window of 5
fn evaluate_direction(board: &Board, x: i32, y: i32, dx: i32, dy: i32, player: Cell) -> i32 {
    let mut positions = Vec::with_capacity(9);

    // Window of 9 cells centered on (x,y)
    for i in -4..=4 {
        let nx = x + i * dx;
        let ny = y + i * dy;
        if Board::in_bounds(nx, ny) {
            positions.push(board.cells[ny as usize][nx as usize]);
        }
    }

    if positions.len() < 5 {
        return 0;
    }

    let mut score = 0;

    // Slide a window of 5 across the positions
    for start in 0..positions.len() - 4 {
        let window = &positions[start..start + 5];
        let player_count = window.iter().filter(|&&c| c == player).count();
        let empty_count = window.iter().filter(|&&c| c == Cell::Empty).count();

        // Only score if no opponent stones in window
        if player_count + empty_count == 5 {
            score += match player_count {
                5 => SCORE_FIVE,
                4 => SCORE_FOUR,
                3 => SCORE_THREE,
                2 => SCORE_TWO,
                _ => 0,
            };
        }
    }

    score
}

/// Detect critical threats (3+ aligned) for a player.
///
/// Counts each distinct line exactly once by only starting the count from
/// the first stone of the line (i.e. the cell before it in this direction
/// is not the same player).  Without this guard, a 3-in-a-row would be
/// counted three times — once per stone — inflating the threat score 3×.
fn detect_critical_threats(board: &Board, player: Cell) -> i32 {
    let mut threats = 0;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] != player {
                continue;
            }
            let xi = x as i32;
            let yi = y as i32;

            for &(dx, dy) in &DIRECTIONS {
                // Only count from the start of a line.
                let prev_x = xi - dx;
                let prev_y = yi - dy;
                let is_line_start = !Board::in_bounds(prev_x, prev_y)
                    || board.cells[prev_y as usize][prev_x as usize] != player;

                if is_line_start {
                    let consecutive = board.count_consecutive(xi, yi, dx, dy, player);
                    if consecutive >= 3 {
                        threats += consecutive - 2;
                    }
                }
            }
        }
    }

    threats
}

/// Calculate attack potential (open formations)
fn calculate_attack_potential(board: &Board, player: Cell) -> i32 {
    let mut attack_score = 0;

    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            if board.cells[y][x] == player {
                for &(dx, dy) in &DIRECTIONS {
                    let consecutive =
                        board.count_consecutive(x as i32, y as i32, dx, dy, player);
                    let end_x = x as i32 + consecutive * dx;
                    let end_y = y as i32 + consecutive * dy;

                    if Board::in_bounds(end_x, end_y)
                        && board.cells[end_y as usize][end_x as usize] == Cell::Empty
                    {
                        attack_score += consecutive * consecutive * 10;
                    }
                }
            }
        }
    }

    attack_score
}

/// Quick tactical score for a move (used for move ordering)
pub fn quick_move_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let mut score = 0;
    let xi = x as i32;
    let yi = y as i32;

    // Check each direction after placing stone
    for &(dx, dy) in &DIRECTIONS {
        // Count what we'd get by placing here
        // Count consecutive in positive direction
        let mut count_pos = 0;
        for i in 1..5 {
            let nx = xi + dx * i;
            let ny = yi + dy * i;
            if Board::in_bounds(nx, ny) && board.cells[ny as usize][nx as usize] == player {
                count_pos += 1;
            } else {
                break;
            }
        }
        // Count consecutive in negative direction
        let mut count_neg = 0;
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
        score += match total {
            n if n >= 5 => 1_000_000,
            4 => 50_000,
            3 => 2_000,
            2 => 100,
            _ => 0,
        };
    }

    // Centrality bonus
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    score += (20 - distance) * 10;

    score
}
