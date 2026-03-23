#[cfg(test)]
mod tests {
    use crate::board::*;
    use crate::rules::*;
    use crate::ai::MinimaxAI;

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
        board.turn = Cell::Black; // Black just moved, so turn should be opponent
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
}
