use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;

#[test]
fn test_board_creation() {
    let board = Board::new();
    assert_eq!(board.turn, Cell::Black);
    assert_eq!(board.black_captures, 0);
    assert_eq!(board.white_captures, 0);
    for y in 0..BOARD_SIZE {
        for x in 0..BOARD_SIZE {
            assert_eq!(board.cells[y][x], Cell::Empty);
        }
    }
}

#[test]
fn test_make_and_undo_move() {
    let mut board = Board::new();
    let undo = board.make_move(9, 9, Cell::Black);
    assert_eq!(board.cells[9][9], Cell::Black);
    assert_eq!(board.turn, Cell::White);

    board.undo_move(&undo);
    assert_eq!(board.cells[9][9], Cell::Empty);
    assert_eq!(board.turn, Cell::Black);
}

#[test]
fn test_five_in_a_row_horizontal() {
    let mut board = Board::new();
    // Place 5 black stones horizontally
    for i in 0..5 {
        board.cells[9][5 + i] = Cell::Black;
    }
    board.turn = Cell::White; // After black's move, it's white's turn
    let v = check_victory(&board);
    assert_eq!(v, Victory::Win(Cell::Black));
}

#[test]
fn test_five_in_a_row_vertical() {
    let mut board = Board::new();
    for i in 0..5 {
        board.cells[5 + i][9] = Cell::White;
    }
    board.turn = Cell::Black; // After white's move
    let v = check_victory(&board);
    assert_eq!(v, Victory::Win(Cell::White));
}

#[test]
fn test_five_in_a_row_diagonal() {
    let mut board = Board::new();
    for i in 0..5 {
        board.cells[5 + i][5 + i] = Cell::Black;
    }
    board.turn = Cell::White;
    let v = check_victory(&board);
    assert_eq!(v, Victory::Win(Cell::Black));
}

#[test]
fn test_capture_detection() {
    let mut board = Board::new();
    // Setup: Black at (5,9), White at (6,9) and (7,9), Black at (8,9)
    // Black plays at (5,9) → captures white at (6,9) and (7,9)
    board.cells[9][6] = Cell::White;
    board.cells[9][7] = Cell::White;
    board.cells[9][8] = Cell::Black;

    let undo = board.make_move(5, 9, Cell::Black);
    assert_eq!(board.cells[9][6], Cell::Empty); // captured
    assert_eq!(board.cells[9][7], Cell::Empty); // captured
    assert_eq!(board.black_captures, 1); // 1 pair

    board.undo_move(&undo);
    assert_eq!(board.cells[9][6], Cell::White); // restored
    assert_eq!(board.cells[9][7], Cell::White); // restored
    assert_eq!(board.black_captures, 0);
}

#[test]
fn test_capture_all_directions() {
    // Test capture in vertical direction
    let mut board = Board::new();
    board.cells[6][5] = Cell::White;
    board.cells[7][5] = Cell::White;
    board.cells[8][5] = Cell::Black;

    let undo = board.make_move(5, 5, Cell::Black);
    assert_eq!(board.cells[6][5], Cell::Empty);
    assert_eq!(board.cells[7][5], Cell::Empty);
    assert_eq!(board.black_captures, 1);
    board.undo_move(&undo);
}

#[test]
fn test_win_by_captures() {
    let mut board = Board::new();
    board.black_captures = 5;
    let v = check_victory(&board);
    assert_eq!(v, Victory::Win(Cell::Black));
}

#[test]
fn test_no_victory() {
    let mut board = Board::new();
    // Place 4 stones, not 5
    for i in 0..4 {
        board.cells[9][5 + i] = Cell::Black;
    }
    let v = check_victory(&board);
    assert_eq!(v, Victory::None);
}

#[test]
fn test_double_three_detection() {
    let mut board = Board::new();
    // Create a situation where placing a stone creates two free-threes
    // Horizontal free-three: _BBB_ at row 9
    board.cells[9][8] = Cell::Black;
    board.cells[9][10] = Cell::Black;
    // Vertical free-three: _BBB_ at col 9
    board.cells[8][9] = Cell::Black;
    board.cells[10][9] = Cell::Black;

    // Place stone at (9,9) to create intersection - this should be double-three
    board.cells[9][9] = Cell::Black;
    let is_dt = is_double_three_move(&board, 9, 9, Cell::Black);
    assert!(is_dt, "Should detect double-three at intersection");
}

#[test]
fn test_valid_move_basic() {
    let board = Board::new();
    assert!(is_valid_move(&board, 9, 9, Cell::Black));
    assert!(is_valid_move(&board, 0, 0, Cell::Black));
}

#[test]
fn test_invalid_move_occupied() {
    let mut board = Board::new();
    board.cells[9][9] = Cell::Black;
    assert!(!is_valid_move(&board, 9, 9, Cell::White));
}

#[test]
fn test_ai_returns_move() {
    let board = Board::new();
    let mut ai = MinimaxAI::new(5, 500);
    let (x, y) = ai.get_best_move(&board);
    assert!(x < BOARD_SIZE);
    assert!(y < BOARD_SIZE);
}

#[test]
fn test_ai_finds_winning_move() {
    let mut board = Board::new();
    // Set up 4 in a row for black, AI should find the 5th
    board.cells[9][5] = Cell::Black;
    board.cells[9][6] = Cell::Black;
    board.cells[9][7] = Cell::Black;
    board.cells[9][8] = Cell::Black;
    board.turn = Cell::Black;

    let mut ai = MinimaxAI::new(5, 500);
    let (x, y) = ai.get_best_move(&board);
    // Should play at (4,9) or (9,9) to complete the line
    assert!(
        (x == 4 && y == 9) || (x == 9 && y == 9),
        "AI should find winning move, got ({}, {})",
        x,
        y
    );
}

#[test]
fn test_ai_blocks_opponent_win() {
    let mut board = Board::new();
    // White has 4 in a row, Black should block
    board.cells[9][5] = Cell::White;
    board.cells[9][6] = Cell::White;
    board.cells[9][7] = Cell::White;
    board.cells[9][8] = Cell::White;
    board.turn = Cell::Black;

    let mut ai = MinimaxAI::new(5, 500);
    let (x, y) = ai.get_best_move(&board);
    // Should block at (4,9) or (9,9)
    assert!(
        (x == 4 && y == 9) || (x == 9 && y == 9),
        "AI should block opponent's winning move, got ({}, {})",
        x,
        y
    );
}

#[test]
fn test_zobrist_hash_consistency() {
    let mut board = Board::new();
    let hash0 = board.zobrist_hash;

    let undo = board.make_move(9, 9, Cell::Black);
    let hash1 = board.zobrist_hash;
    assert_ne!(hash0, hash1);

    board.undo_move(&undo);
    assert_eq!(board.zobrist_hash, hash0);
}

#[test]
fn test_find_nearby_moves() {
    let mut board = Board::new();
    board.cells[9][9] = Cell::Black;

    let moves = board.find_nearby_moves(2);
    assert!(!moves.is_empty());
    // All moves should be within radius 2 of (9,9)
    for &(x, y) in &moves {
        let dx = (x as i32 - 9).abs();
        let dy = (y as i32 - 9).abs();
        assert!(dx <= 2 && dy <= 2);
        assert_eq!(board.cells[y][x], Cell::Empty);
    }
}

#[test]
fn test_count_consecutive() {
    let mut board = Board::new();
    board.cells[9][5] = Cell::Black;
    board.cells[9][6] = Cell::Black;
    board.cells[9][7] = Cell::Black;

    let count = board.count_consecutive(5, 9, 1, 0, Cell::Black);
    assert_eq!(count, 3);
}

#[test]
fn test_victory_fast() {
    let mut board = Board::new();
    for i in 0..5 {
        board.cells[9][5 + i] = Cell::Black;
    }
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
}

// ---------------------------------------------------------------------------
// Forbidden moves (issues #8 and #9)
// ---------------------------------------------------------------------------

#[test]
fn double_four_is_legal() {
    // Horizontal and vertical threes that both become fours with (9,9).
    let mut board = Board::new();
    for i in 6..9 {
        board.cells[9][i] = Cell::Black;
        board.cells[i][9] = Cell::Black;
    }
    assert!(is_valid_move(&board, 9, 9, Cell::Black));
}

#[test]
fn double_three_preexisting_free_three_on_same_line_is_legal() {
    // Row 9: `_XXX__` at cols 3..8 already exists; (9,9) only creates the
    // vertical free-three.
    let mut board = Board::new();
    for i in 4..7 {
        board.cells[9][i] = Cell::Black;
    }
    board.cells[7][9] = Cell::Black;
    board.cells[8][9] = Cell::Black;
    assert!(is_valid_move(&board, 9, 9, Cell::Black));
}

#[test]
fn three_against_board_edge_is_not_free() {
    // Row 9: `|XXX_` (cols 0..3) is blocked by the edge.
    let mut board = Board::new();
    board.cells[9][0] = Cell::Black;
    board.cells[9][1] = Cell::Black;
    board.cells[7][2] = Cell::Black;
    board.cells[8][2] = Cell::Black;
    assert!(is_valid_move(&board, 2, 9, Cell::Black));
}

#[test]
fn free_three_next_to_board_edge_counts() {
    // Row 9: `|_XXX__` (cols 0..5) is a free-three; with the vertical one
    // through (3,9) the move is a double-three.
    let mut board = Board::new();
    board.cells[9][1] = Cell::Black;
    board.cells[9][2] = Cell::Black;
    board.cells[7][3] = Cell::Black;
    board.cells[8][3] = Cell::Black;
    assert!(!is_valid_move(&board, 3, 9, Cell::Black));
}

#[test]
fn split_free_three_counts() {
    // Row 9: `_X_XX_` (cols 5..10) with the played stone at col 9.
    let mut board = Board::new();
    board.cells[9][6] = Cell::Black;
    board.cells[9][8] = Cell::Black;
    assert!(
        is_valid_move(&board, 9, 9, Cell::Black),
        "single free-three"
    );

    board.cells[7][9] = Cell::Black;
    board.cells[8][9] = Cell::Black;
    assert!(
        !is_valid_move(&board, 9, 9, Cell::Black),
        "split + vertical"
    );
}

#[test]
fn blocked_three_is_not_free() {
    // Row 9: `O_XXX_O` (cols 5..11) cannot become an open four.
    let mut board = Board::new();
    board.cells[9][5] = Cell::White;
    board.cells[9][7] = Cell::Black;
    board.cells[9][8] = Cell::Black;
    board.cells[9][11] = Cell::White;
    board.cells[7][9] = Cell::Black;
    board.cells[8][9] = Cell::Black;
    assert!(is_valid_move(&board, 9, 9, Cell::Black));
}

#[test]
fn double_three_with_capture_is_legal() {
    let mut board = Board::new();
    board.cells[9][8] = Cell::Black;
    board.cells[9][10] = Cell::Black;
    board.cells[8][9] = Cell::Black;
    board.cells[10][9] = Cell::Black;
    assert!(!is_valid_move(&board, 9, 9, Cell::Black));

    // (9,9) now also captures the white pair (10,10),(11,11).
    board.cells[10][10] = Cell::White;
    board.cells[11][11] = Cell::White;
    board.cells[12][12] = Cell::Black;
    assert!(is_valid_move(&board, 9, 9, Cell::Black));
}

// ---------------------------------------------------------------------------
// Endgame capture rule (issue #13)
// ---------------------------------------------------------------------------

/// Black completes row 9, cols 5..9, by playing (9,9). With `breakable`,
/// (7,9) belongs to the black pair (7,9),(7,10) flanked by White at (7,11):
/// White breaks the five by playing (7,8).
fn endgame_five(breakable: bool) -> Board {
    let mut board = Board::new();
    for i in 5..9 {
        board.cells[9][i] = Cell::Black;
    }
    if breakable {
        board.cells[10][7] = Cell::Black;
        board.cells[11][7] = Cell::White;
    }
    board.make_move(15, 15, Cell::White);
    board.make_move(9, 9, Cell::Black);
    board
}

#[test]
fn endgame_breakable_five_is_not_a_win() {
    let board = endgame_five(true);
    assert_eq!(check_victory_fast(&board), Victory::None);
    assert_eq!(check_victory(&board), Victory::None);
}

#[test]
fn endgame_unbreakable_five_wins() {
    let board = endgame_five(false);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_long_line_with_capturable_end_wins() {
    // Six in a row where only the end stone (4,9) is capturable: removing it
    // still leaves a five.
    let mut board = Board::new();
    for i in 4..9 {
        board.cells[9][i] = Cell::Black;
    }
    board.cells[10][4] = Cell::Black;
    board.cells[11][4] = Cell::White;
    board.make_move(15, 15, Cell::White);
    board.make_move(9, 9, Cell::Black);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_five_not_broken_wins_next_turn() {
    let mut board = endgame_five(true);
    board.make_move(0, 0, Cell::White);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_five_broken_by_capture() {
    let mut board = endgame_five(true);
    board.make_move(7, 8, Cell::White);
    assert_eq!(board.white_captures, 1);
    assert_eq!(board.cells[9][7], Cell::Empty);
    assert_eq!(check_victory_fast(&board), Victory::None);
    assert_eq!(check_victory(&board), Victory::None);
}

#[test]
fn endgame_capture_that_does_not_break_the_five_loses() {
    // Six in a row (cols 4..9) with two capturable stones: (4,9) with the pair
    // (4,9),(4,10) and (6,9) with the pair (6,9),(6,10). Capturing the end
    // pair (including the last black stone) leaves a five: Black still wins.
    let mut board = Board::new();
    for i in 5..10 {
        board.cells[9][i] = Cell::Black;
    }
    board.cells[10][4] = Cell::Black;
    board.cells[11][4] = Cell::White;
    board.cells[10][6] = Cell::Black;
    board.cells[11][6] = Cell::White;
    board.make_move(15, 15, Cell::White);
    board.make_move(4, 9, Cell::Black);
    assert_eq!(check_victory_fast(&board), Victory::None);
    assert_eq!(check_victory(&board), Victory::None);

    board.make_move(4, 8, Cell::White);
    assert_eq!(board.cells[9][4], Cell::Empty);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_opponent_at_four_pairs_must_play_the_capture() {
    let mut board = endgame_five(true);
    board.white_captures = 4;
    // No immediate victory for White: the capture has not been played yet.
    assert_eq!(check_victory_fast(&board), Victory::None);
    assert_eq!(check_victory(&board), Victory::None);

    board.make_move(7, 8, Cell::White);
    assert_eq!(board.white_captures, 5);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::White));
    assert_eq!(check_victory(&board), Victory::Win(Cell::White));
}

/// Issue #37: Black completes an unbreakable five on row 2 (cols 2..6) by
/// playing (6,2), while the black pair (10,10),(11,10), flanked by White at
/// (9,10), can be captured elsewhere by White playing (12,10).
fn endgame_five_with_remote_pair(white_pairs: u8) -> Board {
    let mut board = Board::new();
    for i in 2..6 {
        board.cells[2][i] = Cell::Black;
    }
    board.cells[10][10] = Cell::Black;
    board.cells[10][11] = Cell::Black;
    board.cells[10][9] = Cell::White;
    board.white_captures = white_pairs;
    board.recompute_hash();
    board.make_move(15, 15, Cell::White);
    board.make_move(6, 2, Cell::Black);
    board
}

#[test]
fn endgame_opponent_at_four_pairs_can_capture_any_pair() {
    let mut board = endgame_five_with_remote_pair(4);
    // The five cannot be broken, but White may win by capturing a 5th pair.
    assert_eq!(check_victory_fast(&board), Victory::None);
    assert_eq!(check_victory(&board), Victory::None);

    board.make_move(12, 10, Cell::White);
    assert_eq!(board.white_captures, 5);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::White));
    assert_eq!(check_victory(&board), Victory::Win(Cell::White));
}

#[test]
fn endgame_opponent_at_four_pairs_not_capturing_loses() {
    let mut board = endgame_five_with_remote_pair(4);
    board.make_move(0, 0, Cell::White);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_remote_pair_ignored_below_four_pairs() {
    let board = endgame_five_with_remote_pair(3);
    assert_eq!(check_victory_fast(&board), Victory::Win(Cell::Black));
    assert_eq!(check_victory(&board), Victory::Win(Cell::Black));
}

#[test]
fn endgame_ai_at_four_pairs_captures_fifth_pair() {
    let board = endgame_five_with_remote_pair(4);
    let mut ai = MinimaxAI::new(6, 400);
    assert_eq!(ai.get_best_move(&board), (12, 10));
}

#[test]
fn endgame_ai_breaks_breakable_five() {
    let board = endgame_five(true);
    let mut ai = MinimaxAI::new(6, 400);
    assert_eq!(ai.get_best_move(&board), (7, 8));
}
