//! AI coverage (issue #16): heuristic sanity, winning/threat move detection at
//! both ends of a line, AI vs random player, the 100-move benchmark and many
//! complete AI vs AI games (issue #42).
//!
//! The benchmark and the AI vs AI games are `#[ignore]`d; run them in release mode:
//! `cargo test --release bench_100_moves_average -- --ignored --nocapture`,
//! `cargo test --release ai_vs_ai_many_games -- --ignored --nocapture`.

use crate::ai::heuristic::evaluate_position;
use crate::ai::move_gen::{
    find_threat_moves, find_winning_moves, get_priority_moves, get_tactical_moves,
};
use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;

fn board_with(black: &[(usize, usize)], white: &[(usize, usize)]) -> Board {
    let mut b = Board::new();
    for &(x, y) in black {
        b.cells[y][x] = Cell::Black;
    }
    for &(x, y) in white {
        b.cells[y][x] = Cell::White;
    }
    b.recompute_hash();
    b
}

/// Black's score right after Black moved (White to move). The evaluation is
/// tempo-aware: with Black to move, any black four is "wins next move" and
/// all fours saturate to the same value, so shapes are compared with the
/// opponent to move (see `heuristic_tempo`).
fn eval_black(black: &[(usize, usize)], white: &[(usize, usize)]) -> i32 {
    let mut b = board_with(black, white);
    b.turn = Cell::White;
    evaluate_position(&b, Cell::Black)
}

// ---------------------------------------------------------------------------
// Heuristic sanity: ordering relations, not exact values
// ---------------------------------------------------------------------------

/// A lone white stone in the corner, so every position has the same material.
const FAR_WHITE: Stones = &[(0, 18)];

type Stones = &'static [(usize, usize)];

#[test]
fn heuristic_empty_board_is_balanced() {
    let b = Board::new();
    assert_eq!(
        evaluate_position(&b, Cell::Black),
        evaluate_position(&b, Cell::White)
    );
}

#[test]
fn heuristic_colour_symmetry() {
    // Swapping colours, side to move and perspective gives the same score.
    let black = [(8, 9), (9, 9), (10, 9), (9, 10)];
    let white = [(7, 9), (12, 12)];
    for turn in [Cell::Black, Cell::White] {
        let mut a = board_with(&black, &white);
        a.turn = turn;
        let mut b = board_with(&white, &black);
        b.turn = turn.opponent();
        assert_eq!(
            evaluate_position(&a, Cell::Black),
            evaluate_position(&b, Cell::White),
            "{turn:?} to move"
        );
        // Zero-sum: the two perspectives are opposite.
        assert_eq!(
            evaluate_position(&a, Cell::Black),
            -evaluate_position(&a, Cell::White)
        );
    }
}

#[test]
fn heuristic_tempo() {
    // The same shape is worth more to its owner when the owner is to move.
    let shapes: [&[(usize, usize)]; 3] = [
        &[(8, 9), (9, 9), (10, 9)],
        &[(7, 9), (8, 9), (9, 9), (10, 9)],
        &[(9, 9), (10, 9)],
    ];
    for black in shapes {
        let mut to_move = board_with(black, &[(6, 9)]);
        to_move.turn = Cell::Black;
        let mut waiting = to_move.clone();
        waiting.turn = Cell::White;
        let (m, w) = (
            evaluate_position(&to_move, Cell::Black),
            evaluate_position(&waiting, Cell::Black),
        );
        assert!(m >= w, "{black:?}: to move {m} >= waiting {w}");
    }

    // A (closed) four with its owner to move is a win next move and beats any
    // non-winning threat.
    let mut four = board_with(&[(7, 9), (8, 9), (9, 9), (10, 9)], &[(6, 9)]);
    four.turn = Cell::Black;
    let four_to_move = evaluate_position(&four, Cell::Black);
    let open_four_waiting = eval_black(&[(7, 9), (8, 9), (9, 9), (10, 9)], FAR_WHITE);
    assert!(four_to_move > open_four_waiting);
    assert!(four_to_move > eval_black(&[(8, 9), (9, 9), (10, 9), (9, 8), (9, 10)], FAR_WHITE));
}

#[test]
fn heuristic_shape_ordering() {
    let two_open = eval_black(&[(9, 9), (10, 9)], FAR_WHITE);
    let three_open = eval_black(&[(8, 9), (9, 9), (10, 9)], FAR_WHITE);
    let three_closed = eval_black(&[(8, 9), (9, 9), (10, 9)], &[(7, 9)]);
    let four_open = eval_black(&[(7, 9), (8, 9), (9, 9), (10, 9)], FAR_WHITE);
    let four_closed = eval_black(&[(7, 9), (8, 9), (9, 9), (10, 9)], &[(6, 9)]);

    assert!(three_open > two_open, "{three_open} > {two_open}");
    assert!(
        three_open > three_closed,
        "open three {three_open} > closed three {three_closed}"
    );
    assert!(
        four_open > four_closed,
        "open four {four_open} > closed four {four_closed}"
    );
    assert!(
        four_open > three_open,
        "open four {four_open} > open three {three_open}"
    );
    assert!(
        four_closed > three_closed,
        "closed four {four_closed} > closed three {three_closed}"
    );
}

#[test]
fn heuristic_double_threat_beats_single_threat() {
    // Open three + two scattered stones vs two crossing open threes (same material).
    let single = eval_black(&[(8, 9), (9, 9), (10, 9), (3, 3), (15, 15)], FAR_WHITE);
    let double = eval_black(&[(8, 9), (9, 9), (10, 9), (9, 8), (9, 10)], FAR_WHITE);
    assert!(double > single, "double {double} > single {single}");

    // Closed four + open three beats closed four alone.
    let four = eval_black(
        &[(7, 9), (8, 9), (9, 9), (10, 9), (3, 3), (15, 15)],
        &[(6, 9)],
    );
    let four_three = eval_black(
        &[(7, 9), (8, 9), (9, 9), (10, 9), (10, 8), (10, 10)],
        &[(6, 9)],
    );
    assert!(four_three > four, "four-three {four_three} > four {four}");
}

#[test]
fn heuristic_threats_are_bad_for_the_other_side() {
    let shapes: [(Stones, Stones); 3] = [
        (&[(7, 9), (8, 9), (9, 9), (10, 9)], FAR_WHITE), // open four
        (&[(7, 9), (8, 9), (9, 9), (10, 9)], &[(6, 9)]), // closed four
        (&[(8, 9), (9, 9), (10, 9)], FAR_WHITE),         // open three
    ];
    for (black, white) in shapes {
        for turn in [Cell::Black, Cell::White] {
            let mut b = board_with(black, white);
            b.turn = turn;
            let for_black = evaluate_position(&b, Cell::Black);
            let for_white = evaluate_position(&b, Cell::White);
            assert!(for_black > 0, "{black:?} {turn:?} to move: {for_black}");
            assert!(for_white < 0, "{black:?} {turn:?} to move: {for_white}");
        }
    }
}

#[test]
fn heuristic_captured_pairs_are_monotonic() {
    let with_captures = |black: u8, white: u8| {
        let mut b = board_with(&[(9, 9), (10, 10)], &[(9, 10), (12, 3)]);
        b.black_captures = black;
        b.white_captures = white;
        b.recompute_hash();
        evaluate_position(&b, Cell::Black)
    };
    for pairs in 1..=4u8 {
        let (more, less) = (with_captures(pairs, 0), with_captures(pairs - 1, 0));
        assert!(more > less, "own {pairs} pairs: {more} should beat {less}");
        // The opponent's captures count against us.
        let (worse, better) = (with_captures(0, pairs), with_captures(0, pairs - 1));
        assert!(worse < better, "opp {pairs} pairs: {worse} < {better}");
    }
}

// ---------------------------------------------------------------------------
// Winning / threat moves at both ends of a line, in every direction (#6)
// ---------------------------------------------------------------------------

const LINE_DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (1, -1)];

fn cell(c: (i32, i32)) -> (usize, usize) {
    (c.0 as usize, c.1 as usize)
}

#[test]
fn winning_moves_found_at_both_ends_in_every_direction() {
    for &(dx, dy) in &LINE_DIRS {
        let at = |k: i32| (9 + dx * k, 9 + dy * k);
        let four: Vec<_> = (-1..=2).map(|k| cell(at(k))).collect();
        let (low, high) = (cell(at(-2)), cell(at(3)));

        // Open four: both ends win.
        let mut b = board_with(&four, &[]);
        let wins = find_winning_moves(&mut b, Cell::Black);
        assert!(
            wins.contains(&low) && wins.contains(&high),
            "{dx},{dy}: {wins:?}"
        );

        // Closed at either end: only the other end wins.
        for (blocked, open) in [(low, high), (high, low)] {
            let mut b = board_with(&four, &[blocked]);
            let wins = find_winning_moves(&mut b, Cell::Black);
            assert!(
                wins.contains(&open),
                "{dx},{dy} blocked {blocked:?}: {wins:?}"
            );
            assert!(!wins.contains(&blocked));
        }
    }
}

/// Issue #38: a five that also makes a double free-three is legal, so the
/// generator and the search must play it. The other end of the four is blocked.
#[test]
fn ai_plays_five_that_is_also_a_double_three() {
    let black = [
        (5, 9),
        (6, 9),
        (7, 9),
        (8, 9),
        (9, 7),
        (9, 8),
        (7, 7),
        (8, 8),
    ];
    let mut b = board_with(&black, &[(4, 9)]);
    b.turn = Cell::Black;
    assert_eq!(find_winning_moves(&mut b, Cell::Black), vec![(9, 9)]);
    assert_eq!(get_priority_moves(&mut b, Cell::Black), vec![(9, 9)]);
    assert_eq!(get_tactical_moves(&mut b, Cell::Black)[0], (9, 9));
    // White must block it (a legal move for White too).
    b.turn = Cell::White;
    assert!(get_priority_moves(&mut b, Cell::White).contains(&(9, 9)));

    b.turn = Cell::Black;
    let mut ai = MinimaxAI::new(10, 500);
    assert_eq!(ai.get_best_move(&b), (9, 9));
    b.make_move(9, 9, Cell::Black);
    assert_eq!(check_victory(&b), Victory::Win(Cell::Black));
}

#[test]
fn four_threats_found_at_both_ends_in_every_direction() {
    for &(dx, dy) in &LINE_DIRS {
        let at = |k: i32| (9 + dx * k, 9 + dy * k);
        let three: Vec<_> = (-1..=1).map(|k| cell(at(k))).collect();
        let (low, high) = (cell(at(-2)), cell(at(2)));
        for blocker in [None, Some(cell(at(-2))), Some(cell(at(2)))] {
            let white: Vec<_> = blocker.into_iter().collect();
            let mut b = board_with(&three, &white);
            let threats = find_threat_moves(&mut b, Cell::Black, 4);
            for end in [low, high] {
                if Some(end) != blocker {
                    assert!(
                        threats.contains(&end),
                        "{dx},{dy} blocker {blocker:?}: {end:?} missing in {threats:?}"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// AI vs random player
// ---------------------------------------------------------------------------

fn random_legal_move(b: &Board, rng: &mut impl rand::Rng) -> Option<(usize, usize)> {
    let player = b.turn;
    let legal: Vec<_> = b
        .find_nearby_moves(2)
        .into_iter()
        .filter(|&(x, y)| is_valid_move(b, x, y, player))
        .collect();
    if legal.is_empty() {
        None
    } else {
        Some(legal[rng.gen_range(0..legal.len())])
    }
}

/// Plays one game; returns the winner (or `None` after `max_plies`).
fn play_vs_random(ai: &mut MinimaxAI, ai_colour: Cell, seed: u64, max_plies: usize) -> Victory {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut b = Board::new();
    for _ in 0..max_plies {
        let player = b.turn;
        let (x, y) = if player == ai_colour {
            ai.get_best_move(&b)
        } else {
            match random_legal_move(&b, &mut rng) {
                Some(m) => m,
                None => break,
            }
        };
        assert!(
            is_valid_move(&b, x, y, player),
            "{player:?} played illegal ({x},{y})"
        );
        b.make_move(x, y, player);
        let v = check_victory(&b);
        if v != Victory::None {
            eprintln!(
                "AI as {ai_colour:?}: {v:?} after {} plies, {} pairs captured by AI",
                b.move_count,
                b.captures(ai_colour)
            );
            return v;
        }
    }
    Victory::None
}

#[test]
fn ai_beats_random_player_every_game() {
    // Small N and a shallow search keep the debug build fast; the random
    // player is weak enough that even a shallow search must always win.
    // The budget must exceed the 50 ms safety margin of iterative deepening,
    // otherwise no search runs at all and the AI plays its first priority move.
    let mut ai = MinimaxAI::new(4, 150);
    for game in 0..8u64 {
        let colour = if game % 2 == 0 {
            Cell::Black
        } else {
            Cell::White
        };
        let result = play_vs_random(&mut ai, colour, 0xA1 + game, 120);
        assert_eq!(result, Victory::Win(colour), "game {game} as {colour:?}");
    }
}

// ---------------------------------------------------------------------------
// 100-move benchmark (release only)
// ---------------------------------------------------------------------------

/// Same settings as the GUI's main AI.
const BENCH_DEPTH: i32 = 15;
const BENCH_TIME_MS: u64 = 450;

struct BenchStats {
    avg_ms: f64,
    /// Smallest depth reached by a real search (depth-0 replies, e.g. the
    /// opening move answered without searching, are ignored).
    min_depth: i32,
}

#[test]
#[ignore = "benchmark: cargo test --release bench_100_moves_average -- --ignored --nocapture"]
fn bench_100_moves_average_under_500ms() {
    let stats = run_100_move_bench();
    assert!(
        stats.avg_ms < 500.0,
        "average {:.1} ms >= 500",
        stats.avg_ms
    );
}

#[test]
#[ignore = "timing-dependent benchmark: cargo test --release bench_100_moves_min_depth_10 -- --ignored --nocapture"]
fn bench_100_moves_min_depth_10() {
    let stats = run_100_move_bench();
    assert!(
        stats.avg_ms < 500.0,
        "average {:.1} ms >= 500",
        stats.avg_ms
    );
    assert!(stats.min_depth >= 10, "min depth {} < 10", stats.min_depth);
}

/// AI self-play for 100 moves (new game whenever one ends), logging times,
/// depths and nodes.
fn run_100_move_bench() -> BenchStats {
    let mut ai = MinimaxAI::new(BENCH_DEPTH, BENCH_TIME_MS);
    let mut times = Vec::new();
    let mut depths = Vec::new();
    let mut nodes = Vec::new();
    let mut games = 0;
    let mut b = Board::new();

    while times.len() < 100 {
        if check_victory(&b) != Victory::None || b.move_count >= 200 {
            b = Board::new();
            games += 1;
        }
        let t = std::time::Instant::now();
        let (x, y) = ai.get_best_move(&b);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        depths.push(ai.reached_depth);
        nodes.push(ai.last_nodes);
        assert!(is_valid_move(&b, x, y, b.turn), "illegal move ({x},{y})");
        b.make_move(x, y, b.turn);
    }

    let avg = times.iter().sum::<f64>() / times.len() as f64;
    let max = times.iter().cloned().fold(0.0, f64::max);
    let searched: Vec<i32> = depths.iter().copied().filter(|&d| d > 0).collect();
    let min_depth = searched.iter().copied().min().unwrap_or(0);
    let avg_depth = searched.iter().sum::<i32>() as f64 / searched.len().max(1) as f64;
    let total_nodes: u64 = nodes.iter().sum();
    eprintln!("depths: {depths:?}");
    eprintln!(
        "{} moves over {} game(s): avg {avg:.1} ms, max {max:.1} ms, \
         min depth {min_depth}, avg depth {avg_depth:.1}, {total_nodes} nodes \
         ({:.0} nodes/s)",
        times.len(),
        games + 1,
        total_nodes as f64 / (times.iter().sum::<f64>() / 1000.0)
    );
    BenchStats {
        avg_ms: avg,
        min_depth,
    }
}

// ---------------------------------------------------------------------------
// Many complete AI vs AI games (issue #42, release only)
// ---------------------------------------------------------------------------

const SELFPLAY_GAMES: u64 = 40;
/// Time budget per move. Iterative deepening starts no new depth with less
/// than 50 ms left, so 100 ms gives about 50 ms of real search per move.
const SELFPLAY_TIME_MS: u64 = 100;
const SELFPLAY_DEPTH: i32 = 10;
/// A game still going after this many plies is counted as a draw.
const SELFPLAY_MAX_PLIES: u32 = 300;

/// How one self-play game ended.
#[derive(Debug, PartialEq)]
enum GameEnd {
    Win(Cell),
    /// The side to move has no legal move (includes a full board).
    NoLegalMove,
    /// `SELFPLAY_MAX_PLIES` reached.
    MoveCap,
    /// The AI returned an illegal move (description and position).
    IllegalMove(String),
}

struct GameStats {
    end: GameEnd,
    plies: u32,
    ai_times_ms: Vec<f64>,
}

/// The board as text, row `y` per line (`X` Black, `O` White), for failure messages.
fn board_ascii(b: &Board) -> String {
    let mut s = String::from("   ");
    for x in 0..BOARD_SIZE {
        s += &format!("{x:>3}");
    }
    for (y, row) in b.cells.iter().enumerate() {
        s += &format!("\n{y:>3}");
        for cell in row {
            s += match cell {
                Cell::Black => "  X",
                Cell::White => "  O",
                Cell::Empty => "  .",
            };
        }
    }
    s
}

fn any_legal_move(b: &Board) -> bool {
    (0..BOARD_SIZE).any(|y| (0..BOARD_SIZE).any(|x| is_valid_move(b, x, y, b.turn)))
}

/// Plays one complete game between two independent AIs (as in the GUI's
/// AI vs AI mode). The opening is 1 to 4 random legal plies drawn from `seed`
/// (the first one near the centre), so that games differ.
fn play_ai_vs_ai(seed: u64) -> GameStats {
    use rand::{Rng, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut ais = [
        MinimaxAI::new(SELFPLAY_DEPTH, SELFPLAY_TIME_MS),
        MinimaxAI::new(SELFPLAY_DEPTH, SELFPLAY_TIME_MS),
    ];
    let mut b = Board::new();
    let mut ai_times_ms = Vec::new();

    let opening = rng.gen_range(1..=4);
    for i in 0..opening {
        let player = b.turn;
        let (x, y) = if i == 0 {
            (rng.gen_range(6..13), rng.gen_range(6..13))
        } else {
            random_legal_move(&b, &mut rng).expect("no legal opening move")
        };
        assert!(
            is_valid_move(&b, x, y, player),
            "seed {seed}: illegal opening ({x},{y})"
        );
        b.make_move(x, y, player);
    }

    let end = loop {
        match check_victory(&b) {
            Victory::Win(c) => break GameEnd::Win(c),
            Victory::None => {}
        }
        if b.move_count >= SELFPLAY_MAX_PLIES {
            break GameEnd::MoveCap;
        }
        if !any_legal_move(&b) {
            break GameEnd::NoLegalMove;
        }
        let player = b.turn;
        let t = std::time::Instant::now();
        let (x, y) = ais[usize::from(player == Cell::White)].get_best_move(&b);
        ai_times_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        if !is_valid_move(&b, x, y, player) {
            // Stop this game but keep going with the others, so that the
            // summary is printed; the test fails at the end.
            break GameEnd::IllegalMove(format!(
                "seed {seed:#x}, ply {}: {player:?} to move played illegal ({x},{y}) \
                 (cell {:?}, captures B{} W{})\n{}",
                b.move_count,
                b.cells[y][x],
                b.captures(Cell::Black),
                b.captures(Cell::White),
                board_ascii(&b)
            ));
        }
        b.make_move(x, y, player);
    };
    GameStats {
        end,
        plies: b.move_count,
        ai_times_ms,
    }
}

/// Position of game 13 (seed 0x42000d) of one run of the test below, Black to
/// move at ply 28 (the self-play itself is timing-dependent). Black's (10,5)
/// is a double-three (row 5 `_XXX_`, diagonal `_XX_X_` through (11,6) and
/// (13,8), no capture) but blocks White's column 10: `get_priority_moves`
/// checked the legality of its blocking / defensive moves for the opponent's
/// colour instead of the side to move, so it offered (10,5) and the AI played it.
#[test]
fn priority_moves_are_legal_for_the_side_to_move() {
    let black = [
        (8, 5),
        (9, 5),
        (11, 6),
        (6, 7),
        (11, 7),
        (8, 8),
        (13, 8),
        (10, 9),
        (7, 10),
        (9, 10),
        (13, 10),
        (10, 11),
        (11, 12),
        (12, 13),
    ];
    let white = [
        (9, 6),
        (10, 6),
        (7, 7),
        (8, 7),
        (9, 7),
        (10, 7),
        (9, 8),
        (10, 8),
        (11, 8),
        (8, 9),
        (12, 9),
        (10, 10),
        (6, 11),
        (13, 14),
    ];
    let mut b = board_with(&black, &white);
    b.turn = Cell::Black;
    assert!(!is_valid_move(&b, 10, 5, Cell::Black));
    let moves = crate::ai::move_gen::get_priority_moves(&mut b, Cell::Black);
    for &(x, y) in &moves {
        assert!(
            is_valid_move(&b, x, y, Cell::Black),
            "illegal priority move ({x},{y}) in {moves:?}"
        );
    }
}

/// Issue #50: Black's four at (9,9) makes a five that does not win at once:
/// White is at 4 pairs and can capture the black pair (10,3)-(11,3) at
/// (12,3) as a 5th pair. That five must not hide the defence (12,3).
fn five_answered_by_fifth_pair() -> Board {
    let mut b = board_with(
        &[(5, 9), (6, 9), (7, 9), (8, 9), (10, 3), (11, 3)],
        &[(4, 9), (9, 3)],
    );
    b.white_captures = 4;
    b.recompute_hash();
    b.turn = Cell::Black;
    b
}

#[test]
fn non_winning_five_does_not_hide_the_defence() {
    let mut b = five_answered_by_fifth_pair();
    let moves = get_priority_moves(&mut b, Cell::Black);
    assert!(moves.contains(&(12, 3)), "defence missing: {moves:?}");
    assert!(
        moves.contains(&(9, 9)),
        "the five stays a candidate: {moves:?}"
    );

    // Without the 5th-pair threat the five wins at once and stays exclusive.
    b.white_captures = 3;
    b.recompute_hash();
    assert_eq!(get_priority_moves(&mut b, Cell::Black), vec![(9, 9)]);
}

#[test]
fn ai_defends_instead_of_playing_a_five_that_loses() {
    let b = five_answered_by_fifth_pair();
    let mut ai = MinimaxAI::new(4, 60_000);
    assert_eq!(ai.get_best_move(&b), (12, 3));
}

/// Issue #51: White's closed four (7,7)-(7,10) can only be blocked at (7,11),
/// a double-three for Black (row `_XXX_` with (5,11)-(6,11), diagonal with
/// (8,12)-(9,13)). Capturing (7,10)-(8,10) at (6,10) breaks the four, and
/// only before the five: once White has played (7,11), the capture is
/// answered by replaying (7,10), an unbreakable five.
fn four_broken_only_by_capture(double_three: bool) -> Board {
    let mut black = vec![(7, 6), (9, 10), (5, 11), (6, 11)];
    if double_three {
        black.extend([(8, 12), (9, 13)]);
    }
    let mut b = board_with(&black, &[(7, 7), (7, 8), (7, 9), (7, 10), (8, 10)]);
    b.turn = Cell::Black;
    b
}

#[test]
fn capture_breaking_a_four_is_a_block() {
    let mut b = four_broken_only_by_capture(true);
    assert!(!is_valid_move(&b, 7, 11, Cell::Black));
    let moves = get_priority_moves(&mut b, Cell::Black);
    assert_eq!(moves, vec![(6, 10)]);

    // Also offered when the direct block is legal.
    let mut b = four_broken_only_by_capture(false);
    let moves = get_priority_moves(&mut b, Cell::Black);
    assert!(
        moves.contains(&(7, 11)) && moves.contains(&(6, 10)),
        "{moves:?}"
    );
}

#[test]
fn ai_breaks_a_four_by_capture_when_the_block_is_forbidden() {
    let b = four_broken_only_by_capture(true);
    let mut ai = MinimaxAI::new(6, 60_000);
    let mv = ai.get_best_move(&b);
    assert_eq!(mv, (6, 10));
    let mut after = b.clone();
    after.make_move(mv.0, mv.1, Cell::Black);
    assert!(find_winning_moves(&mut after, Cell::White).is_empty());
}

#[test]
#[ignore = "slow: cargo test --release ai_vs_ai_many_games -- --ignored --nocapture"]
fn ai_vs_ai_many_games_are_legal_and_finish() {
    let (mut black, mut white, mut draws) = (0, 0, 0);
    let mut plies = 0u32;
    let mut times: Vec<f64> = Vec::new();
    // Panics and illegal moves are collected (with the seed) so that every
    // game runs and the summary is printed; the test fails at the end.
    let mut failures: Vec<String> = Vec::new();
    for game in 0..SELFPLAY_GAMES {
        let seed = 0x42_0000 + game;
        let Ok(stats) = std::panic::catch_unwind(|| play_ai_vs_ai(seed)) else {
            eprintln!("game {game:2} (seed {seed:#x}): PANIC");
            failures.push(format!("game {game} (seed {seed:#x}) panicked"));
            continue;
        };
        match &stats.end {
            GameEnd::Win(c) => {
                eprintln!(
                    "game {game:2} (seed {seed:#x}): {c:?} wins after {} plies",
                    stats.plies
                );
                if *c == Cell::Black {
                    black += 1;
                } else {
                    white += 1;
                }
            }
            GameEnd::NoLegalMove | GameEnd::MoveCap => {
                eprintln!(
                    "game {game:2} (seed {seed:#x}): draw ({:?}) after {} plies",
                    stats.end, stats.plies
                );
                draws += 1;
            }
            GameEnd::IllegalMove(msg) => {
                eprintln!("game {game:2} (seed {seed:#x}): ILLEGAL MOVE\n{msg}");
                failures.push(format!("game {game}: {}", msg.lines().next().unwrap_or("")));
            }
        }
        plies += stats.plies;
        times.extend(stats.ai_times_ms);
    }
    let avg = times.iter().sum::<f64>() / times.len().max(1) as f64;
    let max = times.iter().cloned().fold(0.0, f64::max);
    eprintln!(
        "{SELFPLAY_GAMES} games ({SELFPLAY_TIME_MS} ms/move, max depth {SELFPLAY_DEPTH}): \
         Black {black} wins, White {white} wins, {draws} draws, {} failed; \
         avg {:.1} plies/game; {} AI moves, avg {avg:.1} ms, max {max:.1} ms",
        failures.len(),
        plies as f64 / SELFPLAY_GAMES as f64,
        times.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(black + white + draws, SELFPLAY_GAMES);
}
