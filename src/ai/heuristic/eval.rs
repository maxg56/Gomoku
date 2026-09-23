//! Static evaluation.
//!
//! The position is scored from the point of view of the **side to move**
//! (`board.turn`), then negated if the caller asked for the other player:
//! the same shape is worth a win when its owner is to move and "only" a
//! threat to parry otherwise.
//!
//! Score scale (side-to-move view), from strongest to weakest:
//!
//! | value              | meaning                                               |
//! |--------------------|-------------------------------------------------------|
//! | `±SCORE_FIVE`      | unbreakable five on the board / 5 pairs captured       |
//! | `+WIN_NEXT_MOVE`   | mover has a four, or can take its 5th pair now         |
//! | `-UNSTOPPABLE`     | opponent has an open four, two fours or a breakable   |
//! |                    | five (which the mover must break before anything)     |
//! | `±TEMPO_THREAT`    | mover's open three vs no forcing reply / opponent's    |
//! |                    | four-three or double open three                        |
//! | static terms       | threats that must be parried, captures, positional sum |
//!
//! Every static term is bounded well below `TEMPO_THREAT`, and every decisive
//! value below `SCORE_FIVE`, so a real five always outranks any threat bonus.
//! Minimax terminal values (≈ `i32::MAX / 2`) are separate and above all of these.

use super::cache::*;
use super::patterns::*;
use crate::board::*;

/// Mover has a four (plays the five next) or can capture its 5th pair.
pub const WIN_NEXT_MOVE: i32 = 500_000;
/// Opponent has an open four / two fours: one move cannot parry both cells.
pub const UNSTOPPABLE: i32 = 400_000;
/// Threat combination that wins by tempo unless the defender finds a capture
/// or a counter-four the static evaluation cannot see.
pub const TEMPO_THREAT: i32 = 60_000;

/// Static value of a four the side to move must parry.
const FOUR_WAITING: i32 = 8_000;
/// Static value of an open three (either side, when not decisive).
const THREE_OPEN_VALUE: i32 = 4_000;
/// Value of the captured pairs (index = pairs captured, 0..=4). 4 pairs is a
/// standing threat: the next capture wins (see the tempo rules below).
const PAIR_VALUE: [i32; 5] = [0, 1_000, 2_500, 6_000, 15_000];
/// Per capturable pair of the opponent, for the side to move (can take now).
const CAPTURE_CHANCE: i32 = 900;
/// Per capturable pair of the side to move (the opponent needs a tempo first).
const CAPTURE_RISK: i32 = 300;

// Move-ordering scores (`quick_move_score`), independent of the evaluation scale.
pub const SCORE_FOUR_OPEN: i32 = 50_000;
pub const SCORE_FOUR_CLOSED: i32 = 8_000;
pub const SCORE_THREE_OPEN: i32 = 5_000;
pub const SCORE_THREE_CLOSED: i32 = 200;
pub const SCORE_TWO_OPEN: i32 = 100;
pub const SCORE_TWO_CLOSED: i32 = 10;

pub fn evaluate_position(board: &Board, player: Cell) -> i32 {
    let mover = if board.turn == Cell::Empty {
        player
    } else {
        board.turn
    };
    let (score, threats) = if board.score_cache_valid && board.threat_cache_valid {
        (board.score_cache, board.threat_cache)
    } else {
        full_line_eval(board)
    };
    let capturable = if board.capturable_cache_valid {
        board.capturable_cache
    } else {
        [
            count_capturable_stones(board, Cell::Black),
            count_capturable_stones(board, Cell::White),
        ]
    };
    let v = evaluate_for_mover(board, mover, &score, &threats, &capturable);
    if player == mover {
        v
    } else {
        -v
    }
}

fn evaluate_for_mover(
    board: &Board,
    mover: Cell,
    score: &[i32; 2],
    threats: &[Threats; 2],
    capturable: &[i32; 2],
) -> i32 {
    let s = cache_idx(mover);
    let o = 1 - s;
    let opponent = mover.opponent();
    let (ts, to) = (threats[s], threats[o]);
    let (ps, po) = (
        board.captures(mover) as usize,
        board.captures(opponent) as usize,
    );

    if po >= 5 {
        return -SCORE_FIVE;
    }
    if ps >= 5 {
        return SCORE_FIVE;
    }
    // Fives are rare (the search stops on them), so their capturability is
    // checked on the fly instead of being cached.
    // The mover's five has already survived the opponent's move: it is
    // checked first, an opponent five on the board is the more recent one.
    if ts[FIVE] > 0 {
        return if has_unbreakable_five(board, mover) {
            SCORE_FIVE
        } else {
            WIN_NEXT_MOVE
        };
    }
    // A 5th pair wins at once, even against an unbreakable five (#37).
    if ps == 4 && capturable[o] > 0 {
        return WIN_NEXT_MOVE;
    }
    if to[FIVE] > 0 {
        if has_unbreakable_five(board, opponent) {
            return -SCORE_FIVE;
        }
        // Breakable five: the mover must break it now, its own fours come
        // too late (a five of its own loses to the older one). Breaking it
        // leaves a four the opponent refills: an open four in effect.
        return -UNSTOPPABLE;
    }

    // Mover wins next move: completes a five.
    let s_fours = ts[FOUR_OPEN] + ts[FOUR];
    if s_fours > 0 {
        return WIN_NEXT_MOVE;
    }
    // Opponent threatens two winning cells: one move cannot parry both.
    let o_fours = to[FOUR_OPEN] + to[FOUR];
    if to[FOUR_OPEN] > 0 || o_fours >= 2 {
        return -UNSTOPPABLE;
    }
    // Opponent moves that the mover is forced to answer right now.
    let o_forcing = o_fours + i32::from(po == 4 && capturable[s] > 0);

    let mut v = score[s] - score[o];

    // Tempo-dependent threats.
    if ts[THREE_OPEN] > 0 && o_forcing == 0 {
        // Mover turns the three into an open four before the opponent can
        // make any forcing move.
        v += TEMPO_THREAT;
    } else if o_forcing > 0 && to[THREE_OPEN] > 0 {
        // Four-three: parrying the four leaves the open three alive.
        v -= TEMPO_THREAT;
    } else if to[THREE_OPEN] >= 2 && ts[THREE_OPEN] == 0 {
        // Double open three: the mover can block only one of them.
        v -= TEMPO_THREAT / 2;
    }
    v += (ts[THREE_OPEN] - to[THREE_OPEN]) * THREE_OPEN_VALUE;
    v -= o_forcing * FOUR_WAITING;

    // Captures: pairs already taken, then pairs that can be taken next move.
    // The mover can take a capturable pair right away; its own capturable
    // stones only fall if it does not react.
    v += PAIR_VALUE[ps] - PAIR_VALUE[po];
    v += (capturable[o] / 2) * CAPTURE_CHANCE * (1 + ps as i32);
    v -= (capturable[s] / 2) * CAPTURE_RISK * (1 + po as i32);
    v
}

/// Number of pairs `player` would capture by playing at `(x, y)`
/// (allocation-free version of `Board::find_captures`).
#[cfg(test)]
fn capture_pairs_at(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let opponent = player.opponent();
    let (xi, yi) = (x as i32, y as i32);
    let mut pairs = 0;
    for &(dx, dy) in &DIRECTIONS {
        for sign in [1, -1] {
            let (ddx, ddy) = (dx * sign, dy * sign);
            if !Board::in_bounds(xi + 3 * ddx, yi + 3 * ddy) {
                continue;
            }
            let at = |k: i32| board.cells[(yi + k * ddy) as usize][(xi + k * ddx) as usize];
            if at(1) == opponent && at(2) == opponent && at(3) == player {
                pairs += 1;
            }
        }
    }
    pairs
}

/// Value of the captures available at a cell for `player` who has already
/// taken `taken` pairs: a capture that reaches 5 pairs wins the game.
pub fn capture_move_value(pairs: i32, taken: u8) -> i32 {
    if pairs == 0 {
        0
    } else if taken as i32 + pairs >= 5 {
        1_000_000
    } else {
        pairs * (SCORE_FOUR_CLOSED / 2) * (1 + taken as i32)
    }
}

/// Cheap move-ordering score (no make/undo): alignment potential for both
/// players through `(x, y)` plus the captures the move makes (attack) or
/// prevents (the opponent's capture point is taken).
#[cfg(test)]
pub fn quick_move_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let opponent = player.opponent();
    let attack = directional_score(board, x, y, player);
    let defense = directional_score(board, x, y, opponent);

    let captures = capture_move_value(
        capture_pairs_at(board, x, y, player),
        board.captures(player),
    );
    let capture_block = capture_move_value(
        capture_pairs_at(board, x, y, opponent),
        board.captures(opponent),
    );

    let xi = x as i32;
    let yi = y as i32;
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    let centrality = (20 - distance) * 10;

    attack + defense * 9 / 10 + captures + capture_block * 9 / 10 + centrality
}

#[cfg(test)]
fn directional_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let mut score = 0;
    let xi = x as i32;
    let yi = y as i32;

    for &(dx, dy) in &DIRECTIONS {
        let mut count_pos = 0i32;
        for i in 1..5 {
            let nx = xi + dx * i;
            let ny = yi + dy * i;
            if Board::in_bounds(nx, ny) && board.cells[ny as usize][nx as usize] == player {
                count_pos += 1;
            } else {
                break;
            }
        }
        let mut count_neg = 0i32;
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

        let left_x = xi - (count_neg + 1) * dx;
        let left_y = yi - (count_neg + 1) * dy;
        let left_open = Board::in_bounds(left_x, left_y)
            && board.cells[left_y as usize][left_x as usize] == Cell::Empty;

        let right_x = xi + (count_pos + 1) * dx;
        let right_y = yi + (count_pos + 1) * dy;
        let right_open = Board::in_bounds(right_x, right_y)
            && board.cells[right_y as usize][right_x as usize] == Cell::Empty;

        let open_ends = left_open as i32 + right_open as i32;

        score += match (total, open_ends) {
            (n, _) if n >= 5 => 1_000_000,
            (4, 2) => SCORE_FOUR_OPEN,
            (4, 1) => SCORE_FOUR_CLOSED,
            (3, 2) => SCORE_THREE_OPEN,
            (3, 1) => SCORE_THREE_CLOSED,
            (2, 2) => SCORE_TWO_OPEN,
            (2, 1) => SCORE_TWO_CLOSED,
            _ => 0,
        };
    }
    score
}
