//! Demo positions for the defense: one click loads a position showing a rule.
//!
//! Each position is a regular save file (`save::from_json` format) stored in
//! `positions/` and embedded in the binary with `include_str!`, so it works
//! from any directory. Two extra JSON fields, ignored by the save loader, give
//! the name and the one-line description (which move to play) shown in the UI.
//!
//! A save is a list of moves replayed from the empty board: stones on the
//! board edges are neutral filler moves that give the right side to move.

use std::sync::OnceLock;

use serde::Deserialize;

use super::{save, GomokuApp};

/// Embedded position files, in menu order: (file stem, JSON).
const SOURCES: [(&str, &str); 12] = [
    (
        "01_captures",
        include_str!("../../positions/01_captures.json"),
    ),
    (
        "02_no_self_capture",
        include_str!("../../positions/02_no_self_capture.json"),
    ),
    (
        "03_win_by_captures",
        include_str!("../../positions/03_win_by_captures.json"),
    ),
    (
        "04_breakable_five",
        include_str!("../../positions/04_breakable_five.json"),
    ),
    (
        "05_five_vs_four_pairs",
        include_str!("../../positions/05_five_vs_four_pairs.json"),
    ),
    (
        "06_double_three",
        include_str!("../../positions/06_double_three.json"),
    ),
    (
        "07_double_three_blocked",
        include_str!("../../positions/07_double_three_blocked.json"),
    ),
    (
        "08_double_three_capture",
        include_str!("../../positions/08_double_three_capture.json"),
    ),
    (
        "09_three_blocked_edge",
        include_str!("../../positions/09_three_blocked_edge.json"),
    ),
    (
        "10_three_blocked_stone",
        include_str!("../../positions/10_three_blocked_stone.json"),
    ),
    (
        "11_ai_blocks_four",
        include_str!("../../positions/11_ai_blocks_four.json"),
    ),
    (
        "12_ai_blocks_three",
        include_str!("../../positions/12_ai_blocks_three.json"),
    ),
];

pub struct Demo {
    /// File stem in `positions/`.
    pub id: &'static str,
    pub name: String,
    /// What to demonstrate (which move to play).
    pub description: String,
    /// Full save file, loaded with `save::from_json`.
    pub json: &'static str,
}

#[derive(Deserialize)]
struct DemoHeader {
    name: String,
    description: String,
}

/// All demo positions (parsed once). Never panics: a broken header is shown
/// as such in the menu (and caught by the tests).
pub fn demos() -> &'static [Demo] {
    static DEMOS: OnceLock<Vec<Demo>> = OnceLock::new();
    DEMOS.get_or_init(|| {
        SOURCES
            .iter()
            .map(|&(id, json)| {
                let (name, description) = match serde_json::from_str::<DemoHeader>(json) {
                    Ok(h) => (h.name, h.description),
                    Err(e) => (id.to_string(), format!("Invalid demo file: {}", e)),
                };
                Demo {
                    id,
                    name,
                    description,
                    json,
                }
            })
            .collect()
    })
}

impl GomokuApp {
    /// Replace the current game by demo position `index` (with its mode).
    pub(super) fn load_demo(&mut self, index: usize) {
        let Some(demo) = demos().get(index) else {
            return;
        };
        let loaded = save::from_json(demo.json);
        let ok = loaded.is_ok();
        self.install_loaded(loaded, &demo.name);
        if ok {
            self.demo = Some(index);
            self.status_message = format!("Demo loaded: {}", demo.name);
        }
    }

    /// Demo position currently loaded, if any.
    pub(super) fn active_demo(&self) -> Option<&'static Demo> {
        self.demo.and_then(|i| demos().get(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::MinimaxAI;
    use crate::board::{Board, Cell};
    use crate::gui::game::{Game, MoveInfo};
    use crate::gui::GameMode;
    use crate::rules::{has_five_through, is_double_three_move, is_valid_move, Victory};

    fn load(id: &str) -> (GameMode, Game) {
        let demo = demos()
            .iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("no demo {}", id));
        save::from_json(demo.json).unwrap_or_else(|e| panic!("{}: {}", id, e))
    }

    fn play(game: &mut Game, x: usize, y: usize) {
        game.play(x, y, MoveInfo::default())
            .unwrap_or_else(|e| panic!("({}, {}): {}", x, y, e));
    }

    fn cell(game: &Game, x: usize, y: usize) -> Cell {
        game.board.cells[y][x]
    }

    /// Board with the given black / white stones and Black to move.
    fn board_with(black: &[(usize, usize)], white: &[(usize, usize)]) -> Board {
        let mut b = Board::new();
        for &(x, y) in black {
            b.cells[y][x] = Cell::Black;
        }
        for &(x, y) in white {
            b.cells[y][x] = Cell::White;
        }
        b
    }

    #[test]
    fn every_demo_loads() {
        assert_eq!(demos().len(), SOURCES.len());
        for (i, demo) in demos().iter().enumerate() {
            assert!(!demo.name.is_empty() && !demo.description.is_empty());
            assert!(
                !demo.description.starts_with("Invalid"),
                "{}: {}",
                demo.id,
                demo.description
            );
            assert!(
                demos()[..i].iter().all(|d| d.name != demo.name),
                "duplicate name {}",
                demo.name
            );
            let (_, game) = load(demo.id);
            assert!(!game.is_over(), "{}: game already over", demo.id);
            assert!(game.board.move_count > 0);
        }
    }

    #[test]
    fn app_loads_demo_with_its_mode() {
        let mut app = GomokuApp::with_ais([None, None, None, None]);
        for i in 0..demos().len() {
            app.load_demo(i);
            assert_eq!(app.demo, Some(i));
            assert!(app.status_message.starts_with("Demo loaded"));
            let (mode, game) = load(demos()[i].id);
            assert_eq!(app.mode, mode);
            assert_eq!(app.game.board.cells, game.board.cells);
        }
        app.load_demo(usize::MAX);
        assert_eq!(app.demo, Some(demos().len() - 1));
        app.reset();
        assert!(app.active_demo().is_none());
    }

    #[test]
    fn captures_single_and_multiple() {
        let (mode, mut g) = load("01_captures");
        assert_eq!(mode, GameMode::HumanVsHuman);
        play(&mut g, 6, 3);
        assert_eq!(g.board.black_captures, 1);
        assert_eq!(cell(&g, 4, 3), Cell::Empty);
        assert_eq!(cell(&g, 5, 3), Cell::Empty);
        play(&mut g, 16, 1); // any White move
        play(&mut g, 12, 12);
        assert_eq!(g.board.black_captures, 4);
        for (x, y) in [(10, 12), (11, 12), (12, 10), (12, 11), (13, 13), (14, 14)] {
            assert_eq!(cell(&g, x, y), Cell::Empty, "({}, {})", x, y);
        }
        assert_eq!(g.winner, Victory::None);
    }

    #[test]
    fn moving_into_capture_position_does_not_capture() {
        let (_, mut g) = load("02_no_self_capture");
        assert_eq!(g.board.turn, Cell::White);
        play(&mut g, 9, 9);
        assert_eq!(cell(&g, 8, 9), Cell::White);
        assert_eq!(cell(&g, 9, 9), Cell::White);
        assert_eq!(g.board.black_captures, 0);
        assert!(!g.board.is_capturable(8, 9));
    }

    #[test]
    fn fifth_pair_wins() {
        let (_, mut g) = load("03_win_by_captures");
        assert_eq!(g.board.black_captures, 4);
        play(&mut g, 12, 9);
        assert_eq!(g.board.black_captures, 5);
        assert_eq!(g.winner, Victory::Win(Cell::Black));
    }

    #[test]
    fn breakable_five_is_not_a_win() {
        let (_, mut g) = load("04_breakable_five");
        play(&mut g, 9, 9);
        assert!(has_five_through(&g.board, 9, 9, Cell::Black));
        assert_eq!(g.winner, Victory::None);

        let mut broken = g.clone();
        play(&mut broken, 7, 8);
        assert_eq!(broken.board.white_captures, 1);
        assert_eq!(cell(&broken, 7, 9), Cell::Empty);
        assert_eq!(broken.winner, Victory::None);

        // Not broken: the five wins.
        play(&mut g, 16, 16);
        assert_eq!(g.winner, Victory::Win(Cell::Black));
    }

    #[test]
    fn five_against_four_pairs_loses_by_capture() {
        let (_, mut g) = load("05_five_vs_four_pairs");
        assert_eq!(g.board.white_captures, 4);
        play(&mut g, 9, 9);
        assert_eq!(g.winner, Victory::None);
        play(&mut g, 7, 8);
        assert_eq!(g.board.white_captures, 5);
        assert_eq!(g.winner, Victory::Win(Cell::White));
    }

    #[test]
    fn double_three_with_and_without_blocking_stone() {
        let (_, g) = load("06_double_three");
        assert!(g.check_move(11, 9).is_err());
        let (_, mut g) = load("07_double_three_blocked");
        assert_eq!(cell(&g, 14, 6), Cell::White);
        play(&mut g, 11, 9);
    }

    #[test]
    fn double_three_by_capture_is_legal() {
        let (_, mut g) = load("08_double_three_capture");
        let mut placed = g.board.clone();
        placed.cells[9][9] = Cell::Black;
        assert!(is_double_three_move(&placed, 9, 9, Cell::Black));
        assert_ne!(g.board.capture_mask(9, 9, Cell::Black), 0);
        play(&mut g, 9, 9);
        assert_eq!(g.board.black_captures, 1);
        assert_eq!(cell(&g, 10, 9), Cell::Empty);
        assert_eq!(cell(&g, 11, 9), Cell::Empty);
    }

    #[test]
    fn three_against_edge_is_not_free() {
        let (_, mut g) = load("09_three_blocked_edge");
        play(&mut g, 5, 2);
        // The same shape away from the edge is a double-three.
        let b = board_with(&[(5, 3), (5, 4), (6, 5), (7, 5)], &[]);
        assert!(!is_valid_move(&b, 5, 5, Cell::Black));
    }

    #[test]
    fn three_blocked_by_stone_is_not_free() {
        let (_, mut g) = load("10_three_blocked_stone");
        assert_eq!(cell(&g, 8, 8), Cell::White);
        let mut unblocked = g.board.clone();
        unblocked.cells[8][8] = Cell::Empty;
        assert!(!is_valid_move(&unblocked, 9, 9, Cell::Black));
        play(&mut g, 9, 9);
    }

    /// Play the demonstrated human move, then let the AI answer.
    fn ai_answer(id: &str, human: (usize, usize)) -> (usize, usize) {
        let (mode, mut g) = load(id);
        assert_eq!(
            mode,
            GameMode::HumanVsAI {
                ai_color: Cell::White
            }
        );
        play(&mut g, human.0, human.1);
        assert!(!g.is_over());
        MinimaxAI::new(10, 300).get_best_move(&g.board)
    }

    #[test]
    fn ai_blocks_four() {
        assert_eq!(ai_answer("11_ai_blocks_four", (10, 9)), (11, 9));
    }

    #[test]
    fn ai_blocks_open_three() {
        let mv = ai_answer("12_ai_blocks_three", (10, 9));
        assert!(mv == (7, 9) || mv == (11, 9), "AI played {:?}", mv);
    }
}
