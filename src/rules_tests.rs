//! Rule coverage (issue #16): captures, capture victory, endgame capture rule,
//! double-three edge cases, and exact make/undo restoration.
//!
//! Coordinates are `(x, y)` as taken by `make_move`; `cells` is indexed `[y][x]`.

use crate::board::*;
use crate::rules::*;

/// All 8 unit directions.
const DIRS8: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
];

fn set(b: &mut Board, x: i32, y: i32, c: Cell) {
    assert!(
        Board::in_bounds(x, y),
        "test setup out of bounds: ({x},{y})"
    );
    b.cells[y as usize][x as usize] = c;
}

fn at(b: &Board, x: i32, y: i32) -> Cell {
    b.cells[y as usize][x as usize]
}

fn off(c: (i32, i32), d: (i32, i32), k: i32) -> (i32, i32) {
    (c.0 + d.0 * k, c.1 + d.1 * k)
}

// ---------------------------------------------------------------------------
// Captures
// ---------------------------------------------------------------------------

#[test]
fn capture_in_each_of_the_8_directions() {
    for &player in &[Cell::Black, Cell::White] {
        let opp = player.opponent();
        for &d in &DIRS8 {
            let c = (9, 9);
            let mut b = Board::new();
            let (p1, p2, anchor) = (off(c, d, 1), off(c, d, 2), off(c, d, 3));
            set(&mut b, p1.0, p1.1, opp);
            set(&mut b, p2.0, p2.1, opp);
            set(&mut b, anchor.0, anchor.1, player);
            b.recompute_hash();
            let before = b.clone();

            assert!(is_valid_move(&b, 9, 9, player));
            let undo = b.make_move(9, 9, player);
            assert_eq!(undo.captured.len(), 2, "{player:?} dir {d:?}");
            assert_eq!(at(&b, p1.0, p1.1), Cell::Empty, "{player:?} dir {d:?}");
            assert_eq!(at(&b, p2.0, p2.1), Cell::Empty, "{player:?} dir {d:?}");
            assert_eq!(at(&b, anchor.0, anchor.1), player);
            assert_eq!(b.captures(player), 1);
            assert_eq!(b.captures(opp), 0);

            b.undo_move(&undo);
            assert!(b.cells == before.cells, "undo restores {d:?}");
            assert_eq!(b.captures(player), 0);
            assert_eq!(b.zobrist_hash, before.zobrist_hash);
        }
    }
}

#[test]
fn capture_in_all_8_directions_at_once() {
    let mut b = Board::new();
    let c = (9, 9);
    for &d in &DIRS8 {
        let (p1, p2, anchor) = (off(c, d, 1), off(c, d, 2), off(c, d, 3));
        set(&mut b, p1.0, p1.1, Cell::White);
        set(&mut b, p2.0, p2.1, Cell::White);
        set(&mut b, anchor.0, anchor.1, Cell::Black);
    }
    b.recompute_hash();
    b.make_move(9, 9, Cell::Black);
    assert_eq!(b.black_captures, 8);
    let whites = b
        .cells
        .iter()
        .flatten()
        .filter(|&&c| c == Cell::White)
        .count();
    assert_eq!(whites, 0);
    assert_eq!(check_victory(&b), Victory::Win(Cell::Black));
}

#[test]
fn no_capture_of_a_single_flanked_stone() {
    for &d in &DIRS8 {
        let mut b = Board::new();
        let c = (9, 9);
        let (p1, anchor) = (off(c, d, 1), off(c, d, 2));
        set(&mut b, p1.0, p1.1, Cell::White);
        set(&mut b, anchor.0, anchor.1, Cell::Black);
        let undo = b.make_move(9, 9, Cell::Black);
        assert!(undo.captured.is_empty(), "dir {d:?}");
        assert_eq!(at(&b, p1.0, p1.1), Cell::White);
        assert_eq!(b.black_captures, 0);
    }
}

#[test]
fn no_capture_of_three_or_more_flanked_stones() {
    for len in 3..=4 {
        for &d in &DIRS8 {
            let mut b = Board::new();
            let c = (9, 9);
            for k in 1..=len {
                let p = off(c, d, k);
                set(&mut b, p.0, p.1, Cell::White);
            }
            let anchor = off(c, d, len + 1);
            set(&mut b, anchor.0, anchor.1, Cell::Black);
            let undo = b.make_move(9, 9, Cell::Black);
            assert!(undo.captured.is_empty(), "len {len} dir {d:?}");
            assert_eq!(b.black_captures, 0);
        }
    }
}

#[test]
fn no_capture_without_flanking_stone_or_across_the_edge() {
    // Pair followed by an empty cell: no capture.
    let mut b = Board::new();
    set(&mut b, 10, 9, Cell::White);
    set(&mut b, 11, 9, Cell::White);
    assert!(b.make_move(9, 9, Cell::Black).captured.is_empty());

    // Pair against the board edge: nothing to flank with.
    let mut b = Board::new();
    set(&mut b, 1, 9, Cell::White);
    set(&mut b, 0, 9, Cell::White);
    assert!(b.make_move(2, 9, Cell::Black).captured.is_empty());

    // Own stones between: X X X X is not a capture.
    let mut b = Board::new();
    set(&mut b, 10, 9, Cell::Black);
    set(&mut b, 11, 9, Cell::Black);
    set(&mut b, 12, 9, Cell::Black);
    assert!(b.make_move(9, 9, Cell::Black).captured.is_empty());
}

#[test]
fn moving_into_a_flanked_position_is_legal_and_safe() {
    // B W _ B: White plays the gap, forming B W W B itself. That is not a
    // capture: only the mover captures.
    let mut b = Board::new();
    set(&mut b, 7, 9, Cell::Black);
    set(&mut b, 8, 9, Cell::White);
    set(&mut b, 10, 9, Cell::Black);
    assert!(is_valid_move(&b, 9, 9, Cell::White));
    let undo = b.make_move(9, 9, Cell::White);
    assert!(undo.captured.is_empty());
    assert_eq!(at(&b, 8, 9), Cell::White);
    assert_eq!(at(&b, 9, 9), Cell::White);
    assert_eq!((b.black_captures, b.white_captures), (0, 0));
}

/// Plays `moves` alternately starting with Black, asserting each is legal.
fn play(b: &mut Board, moves: &[(usize, usize)]) {
    for &(x, y) in moves {
        let p = b.turn;
        assert!(is_valid_move(b, x, y, p), "illegal {p:?} move ({x},{y})");
        b.make_move(x, y, p);
    }
}

#[test]
fn ten_captured_stones_win_through_real_moves() {
    let mut b = Board::new();
    for (k, r) in [1usize, 4, 7, 10, 13].into_iter().enumerate() {
        assert_eq!(check_victory(&b), Victory::None, "before pair {k}");
        assert_eq!(check_victory_fast(&b), Victory::None, "before pair {k}");
        // B (2,r), W (3,r), B filler, W (4,r), B (5,r) captures (3,r),(4,r).
        play(&mut b, &[(2, r), (3, r), (16, r), (4, r)]);
        assert_eq!(b.turn, Cell::Black);
        let undo = b.make_move(5, r, Cell::Black);
        assert_eq!(undo.captured.len(), 2, "pair {k} must be captured");
        assert_eq!(b.black_captures as usize, k + 1);
        if k < 4 {
            assert_eq!(check_victory(&b), Victory::None);
            assert_eq!(check_victory_fast(&b), Victory::None);
            // White answers somewhere harmless so Black moves next.
            play(&mut b, &[(18 - 2 * k, 18)]);
        }
    }
    assert_eq!(b.black_captures, 5);
    let whites = b
        .cells
        .iter()
        .flatten()
        .filter(|&&c| c == Cell::White)
        .count();
    assert_eq!(whites, 4, "10 white stones were removed, 4 fillers remain");
    assert_eq!(check_victory(&b), Victory::Win(Cell::Black));
    assert_eq!(check_victory_fast(&b), Victory::Win(Cell::Black));
}

// ---------------------------------------------------------------------------
// Endgame capture rule, in every direction
// ---------------------------------------------------------------------------

struct EndgameFive {
    board: Board,
    /// Cell White plays to break the five by capture (breakable case).
    break_move: (usize, usize),
    /// Stone of the five that the break removes.
    broken_stone: (i32, i32),
}

/// Black completes five stones from `base` along `dir` by playing the last one.
/// When `breakable`, the middle stone forms a black pair with its neighbour
/// along a side direction, flanked on the far side by White.
fn endgame_five_dir(dir: (i32, i32), breakable: bool) -> EndgameFive {
    let base = if dir == (1, -1) { (5, 13) } else { (5, 5) };
    let side = if dir == (0, 1) { (1, 0) } else { (0, 1) };
    let mut b = Board::new();
    for k in 0..4 {
        let p = off(base, dir, k);
        set(&mut b, p.0, p.1, Cell::Black);
    }
    let mid = off(base, dir, 2);
    if breakable {
        let n = off(mid, side, 1);
        let w = off(mid, side, 2);
        set(&mut b, n.0, n.1, Cell::Black);
        set(&mut b, w.0, w.1, Cell::White);
    }
    b.recompute_hash();
    b.make_move(16, 1, Cell::White);
    let last = off(base, dir, 4);
    b.make_move(last.0 as usize, last.1 as usize, Cell::Black);
    let br = off(mid, side, -1);
    EndgameFive {
        board: b,
        break_move: (br.0 as usize, br.1 as usize),
        broken_stone: mid,
    }
}

const LINE_DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (1, -1)];

#[test]
fn endgame_unbreakable_five_wins_in_every_direction() {
    for &d in &LINE_DIRS {
        let e = endgame_five_dir(d, false);
        assert_eq!(check_victory(&e.board), Victory::Win(Cell::Black), "{d:?}");
        assert_eq!(
            check_victory_fast(&e.board),
            Victory::Win(Cell::Black),
            "{d:?}"
        );
    }
}

#[test]
fn endgame_breakable_five_in_every_direction() {
    for &d in &LINE_DIRS {
        // Not a win yet.
        let e = endgame_five_dir(d, true);
        assert_eq!(check_victory(&e.board), Victory::None, "{d:?}");
        assert_eq!(check_victory_fast(&e.board), Victory::None, "{d:?}");

        // White breaks it: game goes on.
        let mut broken = e.board.clone();
        let (bx, by) = e.break_move;
        assert!(is_valid_move(&broken, bx, by, Cell::White));
        broken.make_move(bx, by, Cell::White);
        assert_eq!(broken.white_captures, 1, "{d:?}");
        assert_eq!(at(&broken, e.broken_stone.0, e.broken_stone.1), Cell::Empty);
        assert_eq!(check_victory(&broken), Victory::None, "{d:?}");
        assert_eq!(check_victory_fast(&broken), Victory::None, "{d:?}");

        // White ignores it: Black wins.
        let mut ignored = e.board.clone();
        ignored.make_move(0, 18, Cell::White);
        assert_eq!(check_victory(&ignored), Victory::Win(Cell::Black), "{d:?}");
        assert_eq!(
            check_victory_fast(&ignored),
            Victory::Win(Cell::Black),
            "{d:?}"
        );
    }
}

#[test]
fn endgame_opponent_at_four_pairs_wins_by_breaking_capture() {
    for &d in &LINE_DIRS {
        let e = endgame_five_dir(d, true);
        let mut b = e.board.clone();
        b.white_captures = 4;
        b.recompute_hash();
        assert_eq!(check_victory(&b), Victory::None, "{d:?}");
        let (bx, by) = e.break_move;
        b.make_move(bx, by, Cell::White);
        assert_eq!(b.white_captures, 5);
        assert_eq!(check_victory(&b), Victory::Win(Cell::White), "{d:?}");
        assert_eq!(check_victory_fast(&b), Victory::Win(Cell::White), "{d:?}");
    }
}

// ---------------------------------------------------------------------------
// Double-three edge cases
// ---------------------------------------------------------------------------

/// Stone offsets (along the line) of the three free-three shapes.
const SHAPES: [(&str, [i32; 3]); 3] = [
    ("_XXX_", [0, 1, 2]),
    ("_X_XX_", [0, 2, 3]),
    ("_XX_X_", [0, 1, 3]),
];

/// Places the stones of `shape` along `dir` so that stone number `played`
/// lands on `center`, leaving `center` itself empty. Returns the first cell.
fn place_shape(
    b: &mut Board,
    center: (i32, i32),
    dir: (i32, i32),
    shape: [i32; 3],
    played: usize,
    player: Cell,
) -> (i32, i32) {
    let start = off(center, dir, -shape[played]);
    for (i, &o) in shape.iter().enumerate() {
        if i != played {
            let p = off(start, dir, o);
            set(b, p.0, p.1, player);
        }
    }
    start
}

/// `X_X` across `center` along `dir`: playing `center` makes an open `_XXX_`.
fn place_simple_three(b: &mut Board, center: (i32, i32), dir: (i32, i32), player: Cell) {
    let a = off(center, dir, 1);
    let z = off(center, dir, -1);
    set(b, a.0, a.1, player);
    set(b, z.0, z.1, player);
}

#[test]
fn every_free_three_shape_and_position_is_detected() {
    let center = (9, 9);
    for &player in &[Cell::Black, Cell::White] {
        for &da in &LINE_DIRS {
            let db = if da == (0, 1) { (1, 0) } else { (0, 1) };
            for (name, shape) in SHAPES {
                for played in 0..3 {
                    let ctx = format!("{player:?} {name} dir {da:?} stone #{played}");

                    // Single free-three: legal.
                    let mut b = Board::new();
                    place_shape(&mut b, center, da, shape, played, player);
                    assert!(is_valid_move(&b, 9, 9, player), "single {ctx}");

                    // Plus a second free-three through the same stone: forbidden.
                    place_simple_three(&mut b, center, db, player);
                    assert!(!is_valid_move(&b, 9, 9, player), "double {ctx}");
                    // The other colour may still play there.
                    assert!(is_valid_move(&b, 9, 9, player.opponent()), "opp {ctx}");
                }
            }
        }
    }
}

#[test]
fn blocked_three_shapes_are_not_free() {
    let center = (9, 9);
    for &da in &LINE_DIRS {
        let db = if da == (0, 1) { (1, 0) } else { (0, 1) };
        for (name, shape) in SHAPES {
            for played in 0..3 {
                for left in [true, false] {
                    let mut b = Board::new();
                    let start = place_shape(&mut b, center, da, shape, played, Cell::Black);
                    let block = if left {
                        off(start, da, -1)
                    } else {
                        off(start, da, shape[2] + 1)
                    };
                    set(&mut b, block.0, block.1, Cell::White);
                    place_simple_three(&mut b, center, db, Cell::Black);
                    assert!(
                        is_valid_move(&b, 9, 9, Cell::Black),
                        "{name} dir {da:?} stone #{played} blocked {}",
                        if left { "left" } else { "right" }
                    );
                }
            }
        }
    }
}

#[test]
fn o_space_xxx_space_o_is_not_free_in_every_direction() {
    // O_XXX_O: both ends are open but the line cannot become an open four.
    for &da in &LINE_DIRS {
        let db = if da == (0, 1) { (1, 0) } else { (0, 1) };
        let center = (9, 9);
        let mut b = Board::new();
        for k in [-1, 1] {
            let p = off(center, da, k);
            set(&mut b, p.0, p.1, Cell::Black);
        }
        for k in [-3, 3] {
            let p = off(center, da, k);
            set(&mut b, p.0, p.1, Cell::White);
        }
        place_simple_three(&mut b, center, db, Cell::Black);
        assert!(is_valid_move(&b, 9, 9, Cell::Black), "dir {da:?}");
    }
}

#[test]
fn diagonal_three_against_board_corner() {
    // |XXX_ along the main diagonal from the corner: not free.
    let mut b = Board::new();
    set(&mut b, 0, 0, Cell::Black);
    set(&mut b, 1, 1, Cell::Black);
    place_simple_three(&mut b, (2, 2), (0, 1), Cell::Black);
    assert!(is_valid_move(&b, 2, 2, Cell::Black));

    // |_XXX__ one cell further: free, so the move is a double-three.
    let mut b = Board::new();
    set(&mut b, 1, 1, Cell::Black);
    set(&mut b, 2, 2, Cell::Black);
    place_simple_three(&mut b, (3, 3), (0, 1), Cell::Black);
    assert!(!is_valid_move(&b, 3, 3, Cell::Black));
}

#[test]
fn three_needing_space_beyond_the_far_edge_is_not_free() {
    // Row 9: _XXX| at cols 15..18: blocked by the right edge.
    let mut b = Board::new();
    set(&mut b, 16, 9, Cell::Black);
    set(&mut b, 17, 9, Cell::Black);
    place_simple_three(&mut b, (18, 9), (0, 1), Cell::Black);
    assert!(is_valid_move(&b, 18, 9, Cell::Black));

    // _XXX_| (cols 14..18): open four impossible on the right, but __XXX_|
    // is still free through the left side.
    let mut b = Board::new();
    set(&mut b, 15, 9, Cell::Black);
    set(&mut b, 16, 9, Cell::Black);
    place_simple_three(&mut b, (17, 9), (0, 1), Cell::Black);
    assert!(!is_valid_move(&b, 17, 9, Cell::Black));
}

#[test]
fn preexisting_free_three_elsewhere_does_not_count() {
    // A free-three already on the board that does not pass through the
    // played stone must not be counted.
    let mut b = Board::new();
    for x in 2..5 {
        set(&mut b, x, 15, Cell::Black);
    }
    place_simple_three(&mut b, (9, 9), (0, 1), Cell::Black);
    assert!(is_valid_move(&b, 9, 9, Cell::Black));
}

#[test]
fn double_three_made_by_capturing_is_legal_in_other_directions() {
    // Diagonal + anti-diagonal double three, with a capture along the row.
    let mut b = Board::new();
    place_simple_three(&mut b, (9, 9), (1, 1), Cell::Black);
    place_simple_three(&mut b, (9, 9), (1, -1), Cell::Black);
    assert!(!is_valid_move(&b, 9, 9, Cell::Black));
    set(&mut b, 10, 9, Cell::White);
    set(&mut b, 11, 9, Cell::White);
    set(&mut b, 12, 9, Cell::Black);
    assert!(is_valid_move(&b, 9, 9, Cell::Black));
}

/// Annex of the subject, double-three example a/b. The exact coordinates of
/// the figure are not reproduced: this is the canonical shape it shows, two
/// free-threes crossing at the played stone (one solid `_XXX_` on the row,
/// one split `_X_XX_` on the anti-diagonal).
/// (a) the move creates two free-threes: forbidden.
/// (b) the same shape with an opponent ("blue") stone closing one end of the
///     split three: only one free-three is left, so the move is legal.
fn annex_double_three(blue: bool) -> Board {
    let mut b = Board::new();
    // Row: X X [played] -> _XXX_ with (6,9) and (10,9) empty.
    set(&mut b, 7, 9, Cell::Black);
    set(&mut b, 8, 9, Cell::Black);
    // Anti-diagonal: [played] _ X X -> _X_XX_ with (8,10) and (13,5) empty.
    set(&mut b, 11, 7, Cell::Black);
    set(&mut b, 12, 6, Cell::Black);
    if blue {
        set(&mut b, 13, 5, Cell::White);
    }
    b.recompute_hash();
    b
}

#[test]
fn annex_example_a_double_three_is_forbidden() {
    let b = annex_double_three(false);
    assert!(!is_valid_move(&b, 9, 9, Cell::Black));
    assert!(!is_valid_move_reference(&b, 9, 9, Cell::Black));
    // Each three alone is a legal free-three.
    let mut row_only = b.clone();
    set(&mut row_only, 11, 7, Cell::Empty);
    assert!(is_valid_move(&row_only, 9, 9, Cell::Black));
    let mut diag_only = b.clone();
    set(&mut diag_only, 7, 9, Cell::Empty);
    assert!(is_valid_move(&diag_only, 9, 9, Cell::Black));
    // White may play the same cell.
    assert!(is_valid_move(&b, 9, 9, Cell::White));
}

#[test]
fn annex_example_b_blocked_three_makes_the_move_legal() {
    let b = annex_double_three(true);
    assert!(is_valid_move(&b, 9, 9, Cell::Black));
    assert!(is_valid_move_reference(&b, 9, 9, Cell::Black));
    let mut after = b.clone();
    after.make_move(9, 9, Cell::Black);
    assert!(!is_double_three_move(&after, 9, 9, Cell::Black));
    // No capture involved: the move is legal only because of the blue stone.
    assert_eq!(after.captures(Cell::Black), 0);
}

#[test]
fn double_four_is_legal_in_every_direction_pair() {
    for (i, &da) in LINE_DIRS.iter().enumerate() {
        for &db in &LINE_DIRS[i + 1..] {
            for &player in &[Cell::Black, Cell::White] {
                let mut b = Board::new();
                for k in 1..=3 {
                    let p = off((9, 9), da, -k);
                    set(&mut b, p.0, p.1, player);
                    let q = off((9, 9), db, -k);
                    set(&mut b, q.0, q.1, player);
                }
                assert!(is_valid_move(&b, 9, 9, player), "{player:?} {da:?}+{db:?}");
            }
        }
    }
}

#[test]
fn five_with_double_three_is_legal_issue_38() {
    // Verified repro: row y=9 x=5..8, (9,7), (9,8), (7,7), (8,8); Black plays
    // (9,9): five horizontally + vertical and diagonal free-threes.
    let mut b = Board::new();
    for (x, y) in [
        (5, 9),
        (6, 9),
        (7, 9),
        (8, 9),
        (9, 7),
        (9, 8),
        (7, 7),
        (8, 8),
    ] {
        set(&mut b, x, y, Cell::Black);
    }
    assert!(is_valid_move(&b, 9, 9, Cell::Black));
    assert!(is_valid_move_reference(&b, 9, 9, Cell::Black));
    // Without the five (a four instead), the same move is a forbidden double-three.
    set(&mut b, 5, 9, Cell::Empty);
    assert!(!is_valid_move(&b, 9, 9, Cell::Black));
    assert!(!is_valid_move_reference(&b, 9, 9, Cell::Black));
}

#[test]
fn five_with_double_three_is_legal_in_every_direction() {
    // Five along `da` (played stone at every position of the five) plus two
    // free-threes along the other directions `db`, `dc` through the played stone.
    let center = (9, 9);
    for (i, &da) in LINE_DIRS.iter().enumerate() {
        let others: Vec<_> = LINE_DIRS.iter().copied().filter(|&d| d != da).collect();
        for j in 0..others.len() {
            let (db, dc) = (others[j], others[(j + 1) % others.len()]);
            for &player in &[Cell::Black, Cell::White] {
                for played in 0..5 {
                    let ctx = format!("{player:?} five {i} {da:?} #{played}, {db:?}+{dc:?}");
                    let mut b = Board::new();
                    place_simple_three(&mut b, center, db, player);
                    place_simple_three(&mut b, center, dc, player);
                    let five: Vec<_> = (0..5)
                        .filter(|&k| k != played)
                        .map(|k| off(center, da, k - played))
                        .collect();
                    // Only a four along `da`: four-three-three, a forbidden double-three.
                    for &p in &five[..3] {
                        set(&mut b, p.0, p.1, player);
                    }
                    assert!(!is_valid_move(&b, 9, 9, player), "four {ctx}");
                    // Completing the five makes the move legal.
                    set(&mut b, five[3].0, five[3].1, player);
                    assert!(is_valid_move(&b, 9, 9, player), "five {ctx}");
                    assert!(is_valid_move_reference(&b, 9, 9, player), "ref {ctx}");
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// make_move / undo_move restore the exact state over random sequences
// ---------------------------------------------------------------------------

#[derive(PartialEq, Debug)]
struct Snapshot {
    cells: Vec<Cell>,
    captures: (u8, u8),
    hash: (u64, u64),
    turn: Cell,
    move_count: u32,
    last_move: Option<(usize, usize)>,
    prev_move: Option<(usize, usize)>,
    score_cache: ([i32; 2], bool),
    capturable_cache: ([i32; 2], bool),
    threat_cache: ([[i32; THREAT_KINDS]; 2], bool),
}

fn snapshot(b: &Board) -> Snapshot {
    Snapshot {
        cells: b.cells.iter().flatten().copied().collect(),
        captures: (b.black_captures, b.white_captures),
        hash: (b.zobrist_hash, b.zobrist_hash2),
        turn: b.turn,
        move_count: b.move_count,
        last_move: b.last_move,
        prev_move: b.prev_move,
        score_cache: (b.score_cache, b.score_cache_valid),
        capturable_cache: (b.capturable_cache, b.capturable_cache_valid),
        threat_cache: (b.threat_cache, b.threat_cache_valid),
    }
}

#[test]
fn make_undo_restores_exact_state_over_random_games() {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    let mut rng = StdRng::seed_from_u64(16);
    let mut total_captures = 0;
    for _game in 0..30 {
        let mut b = Board::new();
        let mut stack = Vec::new();
        for _ply in 0..100 {
            let player = b.turn;
            let legal: Vec<_> = b
                .find_nearby_moves(1)
                .into_iter()
                .filter(|&(x, y)| is_valid_move(&b, x, y, player))
                .collect();
            if legal.is_empty() {
                break;
            }
            let (x, y) = legal[rng.gen_range(0..legal.len())];
            let before = snapshot(&b);
            let undo = b.make_move(x, y, player);
            total_captures += undo.captured.len() / 2;

            // Incremental hash always equals a full recomputation.
            let mut fresh = b.clone();
            fresh.recompute_hash();
            assert_eq!(
                (b.zobrist_hash, b.zobrist_hash2),
                (fresh.zobrist_hash, fresh.zobrist_hash2)
            );
            assert_eq!(b.turn, player.opponent());
            assert_eq!(b.last_move, Some((x, y)));

            // Immediate undo/redo round trip.
            if rng.gen_bool(0.2) {
                b.undo_move(&undo);
                assert_eq!(snapshot(&b), before);
                let redo = b.make_move(x, y, player);
                stack.push((redo, before));
            } else {
                stack.push((undo, before));
            }
        }
        while let Some((undo, before)) = stack.pop() {
            b.undo_move(&undo);
            assert_eq!(snapshot(&b), before);
        }
        assert_eq!(snapshot(&b), snapshot(&Board::new()));
    }
    assert!(total_captures > 0, "random games should include captures");
}
