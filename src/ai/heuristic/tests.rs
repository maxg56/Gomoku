//! Evaluation properties (tempo, score scale, captures) and tactical
//! regression positions the AI must solve.

use super::eval::{UNSTOPPABLE, WIN_NEXT_MOVE};
use super::patterns::SCORE_FIVE;
use super::*;
use crate::ai::MinimaxAI;
use crate::board::*;

fn place(b: &mut Board, stones: &[(usize, usize)], color: Cell) {
    for &(x, y) in stones {
        b.cells[y][x] = color;
    }
}

fn eval_with_turn(b: &Board, turn: Cell, player: Cell) -> i32 {
    let mut t = b.clone();
    t.turn = turn;
    evaluate_position(&t, player)
}

fn ai_move(b: &Board, turn: Cell) -> (usize, usize) {
    let mut b = b.clone();
    b.turn = turn;
    MinimaxAI::new(10, 450).get_best_move(&b)
}

// ── Evaluation properties ─────────────────────────────────────────────────

#[test]
fn eval_is_antisymmetric_for_a_fixed_side_to_move() {
    let mut b = Board::new();
    place(&mut b, &[(9, 9), (10, 9), (9, 10)], Cell::Black);
    place(&mut b, &[(8, 8), (11, 11)], Cell::White);
    for turn in [Cell::Black, Cell::White] {
        assert_eq!(
            eval_with_turn(&b, turn, Cell::Black),
            -eval_with_turn(&b, turn, Cell::White)
        );
    }
}

#[test]
fn open_three_is_worth_more_to_the_side_to_move() {
    let mut b = Board::new();
    place(&mut b, &[(7, 9), (8, 9), (9, 9)], Cell::Black);
    place(&mut b, &[(7, 12), (9, 12)], Cell::White);
    let mover = eval_with_turn(&b, Cell::Black, Cell::Black);
    let waiting = eval_with_turn(&b, Cell::White, Cell::Black);
    assert!(
        mover > waiting,
        "open three: {mover} (to move) vs {waiting} (opponent to move)"
    );
}

#[test]
fn four_to_move_wins_four_waiting_is_only_a_threat() {
    let mut b = Board::new();
    place(&mut b, &[(4, 9)], Cell::White);
    place(&mut b, &[(5, 9), (6, 9), (7, 9), (8, 9)], Cell::Black); // closed four
    place(&mut b, &[(12, 12), (13, 12)], Cell::White);
    assert_eq!(eval_with_turn(&b, Cell::Black, Cell::Black), WIN_NEXT_MOVE);
    let waiting = eval_with_turn(&b, Cell::White, Cell::Black);
    assert!(waiting.abs() < UNSTOPPABLE / 4, "blockable four: {waiting}");
}

#[test]
fn open_four_is_decisive_even_for_the_waiting_side() {
    let mut b = Board::new();
    place(&mut b, &[(5, 9), (6, 9), (7, 9), (8, 9)], Cell::Black);
    place(&mut b, &[(12, 12), (13, 12)], Cell::White);
    assert_eq!(eval_with_turn(&b, Cell::White, Cell::Black), UNSTOPPABLE);
}

#[test]
fn real_five_outranks_every_threat_combination() {
    // White: open four + four-three + 4 pairs, with Black to move.
    let mut threats = Board::new();
    place(&mut threats, &[(3, 3), (4, 3), (5, 3), (6, 3)], Cell::White);
    place(&mut threats, &[(3, 6), (3, 7), (3, 8)], Cell::White);
    place(&mut threats, &[(12, 3), (12, 4), (12, 5)], Cell::White);
    threats.white_captures = 4;
    let worst_threat = eval_with_turn(&threats, Cell::White, Cell::White).max(eval_with_turn(
        &threats,
        Cell::Black,
        Cell::White,
    ));

    let mut five = Board::new();
    place(
        &mut five,
        &[(5, 9), (6, 9), (7, 9), (8, 9), (9, 9)],
        Cell::White,
    );
    let real_five = eval_with_turn(&five, Cell::Black, Cell::White);
    assert_eq!(real_five, SCORE_FIVE);
    assert!(real_five > worst_threat);
}

#[test]
fn breakable_five_is_not_a_win() {
    let mut b = Board::new();
    place(
        &mut b,
        &[(5, 9), (6, 9), (7, 9), (8, 9), (9, 9)],
        Cell::White,
    );
    // (7, 9)-(7, 10) is a white pair flanked by black at (7, 8): Black
    // captures it at (7, 11) and breaks the five.
    place(&mut b, &[(7, 10)], Cell::White);
    place(&mut b, &[(7, 8)], Cell::Black);
    let v = eval_with_turn(&b, Cell::Black, Cell::White);
    assert!(v < SCORE_FIVE, "a capturable five is not a win yet: {v}");
}

/// Issue #49: White just completed a breakable five on row 9 (the pair
/// (7, 9)-(7, 10) is flanked by Black at (7, 11)); Black has a closed four on
/// row 15, completed at (7, 15).
fn breakable_five_against_a_four() -> Board {
    let mut b = Board::new();
    place(
        &mut b,
        &[(5, 9), (6, 9), (7, 9), (8, 9), (7, 10)],
        Cell::White,
    );
    place(&mut b, &[(7, 11)], Cell::Black);
    place(&mut b, &[(2, 15)], Cell::White);
    place(&mut b, &[(3, 15), (4, 15), (5, 15), (6, 15)], Cell::Black);
    b.recompute_hash();
    b.make_move(0, 18, Cell::Black);
    b.make_move(9, 9, Cell::White);
    b
}

#[test]
fn own_four_does_not_win_against_a_five_to_break() {
    let b = breakable_five_against_a_four();
    assert_eq!(b.turn, Cell::Black);
    // Black must break the five: completing its own five loses to it.
    assert_eq!(evaluate_position(&b, Cell::Black), -UNSTOPPABLE);

    let mut own_five = b.clone();
    own_five.make_move(7, 15, Cell::Black);
    assert_eq!(
        crate::rules::check_victory_fast(&own_five),
        crate::rules::Victory::Win(Cell::White)
    );
    // Both fives on the board, White to move: White's five is the older one.
    assert_eq!(evaluate_position(&own_five, Cell::White), WIN_NEXT_MOVE);
}

#[test]
fn fifth_pair_beats_an_unbreakable_five() {
    // Issue #49 / #37: White has an unbreakable five, but Black has 4 pairs
    // and takes a 5th one at (16, 3).
    let mut b = Board::new();
    place(
        &mut b,
        &[(5, 9), (6, 9), (7, 9), (8, 9), (9, 9)],
        Cell::White,
    );
    place(&mut b, &[(14, 3), (15, 3)], Cell::White);
    place(&mut b, &[(13, 3)], Cell::Black);
    b.black_captures = 4;
    assert_eq!(eval_with_turn(&b, Cell::Black, Cell::Black), WIN_NEXT_MOVE);
    b.black_captures = 3;
    assert_eq!(eval_with_turn(&b, Cell::Black, Cell::Black), -SCORE_FIVE);
}

#[test]
fn fourth_pair_with_a_capture_available_depends_on_tempo() {
    let mut b = Board::new();
    b.black_captures = 4;
    place(&mut b, &[(5, 9)], Cell::Black);
    place(&mut b, &[(6, 9), (7, 9)], Cell::White); // capturable at (8, 9)
    place(&mut b, &[(12, 12)], Cell::Black);
    assert_eq!(eval_with_turn(&b, Cell::Black, Cell::Black), WIN_NEXT_MOVE);
    let waiting = eval_with_turn(&b, Cell::White, Cell::Black);
    assert!(
        waiting < WIN_NEXT_MOVE / 4,
        "White can still defend: {waiting}"
    );
}

#[test]
fn capture_moves_are_ordered_first() {
    let mut b = Board::new();
    place(&mut b, &[(5, 9)], Cell::Black);
    place(&mut b, &[(6, 9), (7, 9)], Cell::White);
    b.black_captures = 2;
    let capture = quick_move_score(&b, 8, 9, Cell::Black);
    let quiet = quick_move_score(&b, 5, 8, Cell::Black);
    assert!(capture > quiet, "capture {capture} vs quiet {quiet}");
}

// ── Tactical regressions (full search) ─────────────────────────────────────

#[test]
fn tactic_win_in_one_broken_four() {
    let mut b = Board::new();
    place(&mut b, &[(5, 9), (6, 9), (8, 9), (9, 9)], Cell::Black); // XX_XX
    place(&mut b, &[(6, 12), (7, 12), (8, 12)], Cell::White); // white open three
    place(&mut b, &[(12, 5)], Cell::White);
    assert_eq!(ai_move(&b, Cell::Black), (7, 9));
}

#[test]
fn tactic_block_four() {
    let mut b = Board::new();
    place(&mut b, &[(5, 9), (6, 9), (7, 9), (9, 9)], Cell::White); // XXX_X
    place(&mut b, &[(6, 12), (7, 12), (8, 12)], Cell::Black); // black open three
    place(&mut b, &[(12, 5)], Cell::Black);
    assert_eq!(ai_move(&b, Cell::Black), (8, 9));
}

#[test]
fn tactic_block_open_three() {
    let mut b = Board::new();
    place(&mut b, &[(7, 9), (8, 9), (9, 9)], Cell::White);
    place(&mut b, &[(8, 11), (12, 12)], Cell::Black);
    place(&mut b, &[(3, 14)], Cell::White);
    let mv = ai_move(&b, Cell::Black);
    assert!(
        [(6, 9), (10, 9), (5, 9), (11, 9)].contains(&mv),
        "open three must be blocked, got {mv:?}"
    );
}

#[test]
fn tactic_take_fifth_pair() {
    let mut b = Board::new();
    b.black_captures = 4;
    place(&mut b, &[(5, 5)], Cell::Black);
    // White pair capturable at (8, 8); White also has an open three elsewhere.
    place(&mut b, &[(6, 6), (7, 7)], Cell::White);
    place(&mut b, &[(10, 12), (11, 12), (12, 12)], Cell::White);
    place(&mut b, &[(3, 14), (14, 3)], Cell::Black);
    assert_eq!(ai_move(&b, Cell::Black), (8, 8));
}

#[test]
fn tactic_four_three_win_in_three() {
    let mut b = Board::new();
    // Horizontal closed three O X X X _ _ and vertical two below (8, 9):
    // (8, 9) makes a four and an open three at once.
    place(&mut b, &[(4, 9)], Cell::White);
    place(&mut b, &[(5, 9), (6, 9), (7, 9)], Cell::Black);
    place(&mut b, &[(8, 10), (8, 11)], Cell::Black);
    place(&mut b, &[(14, 3), (15, 15), (3, 15)], Cell::White);
    assert_eq!(ai_move(&b, Cell::Black), (8, 9));
}
