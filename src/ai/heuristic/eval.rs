use super::cache::*;
use super::patterns::*;
use crate::board::*;

pub fn evaluate_position(board: &Board, player: Cell) -> i32 {
    let opponent = player.opponent();
    let pidx = cache_idx(player);
    let oidx = 1 - pidx;

    let (player_score, opponent_score) = if board.score_cache_valid {
        (board.score_cache[pidx], board.score_cache[oidx])
    } else {
        (
            evaluate_player(board, player),
            evaluate_player(board, opponent),
        )
    };

    let capture_score = capture_pair_score(board.captures(player));
    let opp_capture_score = capture_pair_score(board.captures(opponent));

    let (my_capturable, opp_capturable) = if board.capturable_cache_valid {
        (board.capturable_cache[pidx], board.capturable_cache[oidx])
    } else {
        (
            count_capturable_stones(board, player),
            count_capturable_stones(board, opponent),
        )
    };
    let capture_risk_penalty = (my_capturable / 2) * 400;
    let capture_opportunity = (opp_capturable / 2) * 400;

    let (player_threat_counts, opp_threat_counts) = if board.threat_cache_valid {
        (
            ThreatCount {
                fours_open: board.threat_cache[pidx][0],
                fours_closed: board.threat_cache[pidx][1],
                threes_open: board.threat_cache[pidx][2],
            },
            ThreatCount {
                fours_open: board.threat_cache[oidx][0],
                fours_closed: board.threat_cache[oidx][1],
                threes_open: board.threat_cache[oidx][2],
            },
        )
    } else {
        (count_threats(board, player), count_threats(board, opponent))
    };

    let double_bonus = double_threat_bonus(&player_threat_counts);
    let defense_penalty = opp_threat_counts.fours_open * 80_000
        + opp_threat_counts.fours_closed * 25_000
        + opp_threat_counts.threes_open * 6_000;
    let double_penalty = double_threat_bonus(&opp_threat_counts);

    player_score - (opponent_score * 12 / 10) + capture_score - opp_capture_score
        + capture_opportunity
        - capture_risk_penalty
        - defense_penalty
        + double_bonus
        - double_penalty
}

fn capture_pair_score(pairs: u8) -> i32 {
    match pairs {
        0 => 0,
        1 => 300,
        2 => 900,
        3 => 2_500,
        4 => 8_000,
        _ => SCORE_FIVE,
    }
}

fn double_threat_bonus(t: &ThreatCount) -> i32 {
    if t.fours_open >= 2 {
        return 120_000;
    }
    if t.fours_open >= 1 && (t.fours_closed >= 1 || t.threes_open >= 1) {
        return 90_000;
    }
    if t.threes_open >= 2 {
        return 55_000;
    }
    if t.threes_open >= 1 && t.fours_closed >= 1 {
        return 28_000;
    }
    0
}

pub fn quick_move_score(board: &Board, x: usize, y: usize, player: Cell) -> i32 {
    let attack = directional_score(board, x, y, player);
    let defense = directional_score(board, x, y, player.opponent());

    let xi = x as i32;
    let yi = y as i32;
    let center = BOARD_SIZE as i32 / 2;
    let distance = (xi - center).abs() + (yi - center).abs();
    let centrality = (20 - distance) * 10;

    attack + defense * 9 / 10 + centrality
}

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
