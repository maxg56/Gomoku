//! Game record: board + opening state + full action history with undo/redo.
//!
//! The history is the list of actions (stones and swap colour choices) played
//! from the empty board. Undo rebuilds the position by replaying the remaining
//! actions from scratch: at most a few hundred moves, and it only relies on
//! the public `Board::make_move` / `rules` API (no dependency on `MoveUndo`
//! internals).

use serde::{Deserialize, Serialize};

use crate::ai::heuristic;
use crate::board::{Board, Cell, BOARD_SIZE};
use crate::rules::{check_victory, is_valid_move, Victory};

use super::opening::{Opening, OpeningRule, Side, SwapChoice};

/// One step of the game history.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Action {
    /// Stone of the colour to move (`board.turn`) at (x, y).
    Move { x: usize, y: usize },
    /// Colour choice of a swap opening.
    Choose(SwapChoice),
}

/// Search statistics of an AI move (for the spectator / debug views).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SearchInfo {
    pub depth: i32,
    pub nodes: u64,
    /// Search score from the mover's point of view.
    pub score: i32,
}

/// Metadata attached to a history entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MoveInfo {
    /// AI computation time for this move (0 for human moves / choices).
    pub ai_ms: u64,
    pub search: Option<SearchInfo>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub action: Action,
    pub info: MoveInfo,
    /// Heuristic balance (Black − White) after the action.
    pub score: i32,
}

#[derive(Clone)]
pub struct Game {
    pub board: Board,
    pub opening: Opening,
    pub winner: Victory,
    /// No winner and the colour to move has no legal move (in practice:
    /// the board is full, see `has_legal_move`). Derived from the position
    /// after every action, so replay (undo/redo, load) restores it.
    pub draw: bool,
    entries: Vec<Entry>,
    redo: Vec<Entry>,
}

fn heuristic_balance(board: &Board) -> i32 {
    heuristic::evaluate_position(board, Cell::Black)
        .saturating_sub(heuristic::evaluate_position(board, Cell::White))
}

impl Game {
    pub fn new(rule: OpeningRule) -> Self {
        Game {
            board: Board::new(),
            opening: Opening::new(rule),
            winner: Victory::None,
            draw: false,
            entries: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Rebuild a game from a list of actions. Fails on the first illegal one.
    pub fn replay(rule: OpeningRule, actions: &[Action]) -> Result<Self, String> {
        let mut game = Game::new(rule);
        for (i, &action) in actions.iter().enumerate() {
            game.apply(action, MoveInfo::default(), None)
                .map_err(|e| format!("action #{} ({:?}): {}", i + 1, action, e))?;
        }
        Ok(game)
    }

    pub fn rule(&self) -> OpeningRule {
        self.opening.rule
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn actions(&self) -> Vec<Action> {
        self.entries.iter().map(|e| e.action).collect()
    }

    pub fn is_over(&self) -> bool {
        self.winner != Victory::None || self.draw
    }

    /// Player who must act now.
    pub fn actor(&self) -> Side {
        self.opening.actor(self.board.turn)
    }

    pub fn can_undo(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether the colour to move may play at (x, y) now.
    pub fn check_move(&self, x: usize, y: usize) -> Result<(), String> {
        if self.is_over() {
            return Err(String::from("The game is over"));
        }
        self.check_stone(x, y)
    }

    /// Opening rule + `rules::is_valid_move` for the colour to move,
    /// regardless of whether the game is over.
    fn check_stone(&self, x: usize, y: usize) -> Result<(), String> {
        self.opening.check_move(&self.board, x, y)?;
        if !is_valid_move(&self.board, x, y, self.board.turn) {
            return Err(format!("Invalid move at ({}, {})", x, y));
        }
        Ok(())
    }

    /// Whether the colour to move can place a stone somewhere (during a
    /// swap colour choice: whether any cell is empty).
    ///
    /// The empty cells are probed from the last one in reading order. That
    /// cell is always legal for both colours: every free-three pattern has an
    /// empty cell on each side of the played stone, and the last empty cell
    /// has no empty cell after it on any of its four lines, so it can never
    /// be a double-three. The first probe therefore answers, unless an
    /// opening rule (Pro) refuses that cell; the scan then goes on. As a
    /// consequence, "no legal move" only happens on a full board.
    pub fn has_legal_move(&self) -> bool {
        if self.opening.is_choosing() {
            return self.has_empty_cell();
        }
        (0..BOARD_SIZE)
            .rev()
            .flat_map(|y| (0..BOARD_SIZE).rev().map(move |x| (x, y)))
            .any(|(x, y)| self.board.cells[y][x] == Cell::Empty && self.check_stone(x, y).is_ok())
    }

    /// No empty cell left.
    pub fn board_full(&self) -> bool {
        !self.has_empty_cell()
    }

    /// Play a stone for the colour to move. Clears the redo stack.
    pub fn play(&mut self, x: usize, y: usize, info: MoveInfo) -> Result<(), String> {
        self.apply(Action::Move { x, y }, info, None)?;
        self.redo.clear();
        Ok(())
    }

    /// Apply a swap colour choice. Clears the redo stack.
    pub fn choose(&mut self, choice: SwapChoice) -> Result<(), String> {
        self.apply(Action::Choose(choice), MoveInfo::default(), None)?;
        self.redo.clear();
        Ok(())
    }

    fn apply(&mut self, action: Action, info: MoveInfo, score: Option<i32>) -> Result<(), String> {
        match action {
            Action::Move { x, y } => {
                self.check_move(x, y)?;
                let player = self.board.turn;
                self.board.make_move(x, y, player);
                self.opening.after_move();
                self.winner = check_victory(&self.board);
            }
            Action::Choose(choice) => {
                if self.is_over() {
                    return Err(String::from("The game is over"));
                }
                self.opening.choose(choice)?;
            }
        }
        // Draw: the colour to move (possibly changed by a swap choice) has
        // no legal move. Covers human moves, AI moves and replays alike.
        self.draw = self.winner == Victory::None && !self.has_legal_move();
        let score = score.unwrap_or_else(|| match action {
            Action::Move { .. } => heuristic_balance(&self.board),
            Action::Choose(_) => self.entries.last().map_or(0, |e| e.score),
        });
        self.entries.push(Entry {
            action,
            info,
            score,
        });
        Ok(())
    }

    fn has_empty_cell(&self) -> bool {
        self.board
            .cells
            .iter()
            .any(|row| row.contains(&Cell::Empty))
    }

    /// Undo the last action. Returns false if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(last) = self.entries.pop() else {
            return false;
        };
        let mut redo = std::mem::take(&mut self.redo);
        redo.push(last);
        let entries = std::mem::take(&mut self.entries);
        *self = Game::new(self.rule());
        for e in entries {
            // Every entry was legal when first applied, and replaying the
            // same prefix is deterministic: this cannot fail. Stop at the
            // first error anyway rather than panicking.
            if self.apply(e.action, e.info, Some(e.score)).is_err() {
                redo.clear();
                break;
            }
        }
        self.redo = redo;
        true
    }

    /// Redo the last undone action. Returns false if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(e) = self.redo.pop() else {
            return false;
        };
        if self.apply(e.action, e.info, Some(e.score)).is_err() {
            self.redo.clear();
            return false;
        }
        true
    }

    /// Declare a draw. `apply` already detects positions where the colour to
    /// move has no legal move; this is a defensive fallback for the AI path.
    pub fn set_draw(&mut self) {
        if self.winner == Victory::None {
            self.draw = true;
        }
    }

    /// Legal cells for the colour to move, restricted to the neighbourhood
    /// (Chebyshev distance ≤ `radius`) of existing stones (the whole board
    /// when it is empty). Used as a fallback when the AI's move is refused by
    /// the opening rule.
    pub fn legal_moves_near(&self, radius: usize) -> Vec<(usize, usize)> {
        let stones: Vec<(usize, usize)> = (0..BOARD_SIZE)
            .flat_map(|y| (0..BOARD_SIZE).map(move |x| (x, y)))
            .filter(|&(x, y)| self.board.cells[y][x] != Cell::Empty)
            .collect();
        (0..BOARD_SIZE)
            .flat_map(|y| (0..BOARD_SIZE).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                stones.is_empty()
                    || stones
                        .iter()
                        .any(|&(sx, sy)| sx.abs_diff(x).max(sy.abs_diff(y)) <= radius)
            })
            .filter(|&(x, y)| self.check_move(x, y).is_ok())
            .collect()
    }

    /// Best legal move by one-ply static evaluation, for the colour to move.
    /// Searches near the stones first, then the whole board.
    pub fn fallback_move(&self) -> Option<(usize, usize)> {
        let player = self.board.turn;
        let mut moves = self.legal_moves_near(3);
        if moves.is_empty() {
            moves = self.legal_moves_near(BOARD_SIZE);
        }
        moves.into_iter().max_by_key(|&(x, y)| {
            let mut b = self.board.clone();
            b.make_move(x, y, player);
            let balance = heuristic::evaluate_position(&b, player)
                .saturating_sub(heuristic::evaluate_position(&b, player.opponent()));
            // Tie-break: closer to the centre.
            let dist = x.abs_diff(BOARD_SIZE / 2) + y.abs_diff(BOARD_SIZE / 2);
            (balance, std::cmp::Reverse(dist))
        })
    }

    /// Colour choice by static evaluation: take the colour that the
    /// heuristic favours in the current position.
    pub fn auto_choice(&self) -> SwapChoice {
        if heuristic_balance(&self.board) > 0 {
            SwapChoice::TakeBlack
        } else {
            SwapChoice::TakeWhite
        }
    }
}

/// Test support: a legal Standard game that fills the whole board without a
/// winner (a draw by full board, i.e. no legal move left for White).
///
/// Target colours: `(x + shift(y)) % 2`, with a per-row shift chosen so that
/// no line holds five stones of one colour or a pair flanked by the other
/// colour (so no capture can ever happen), and so that Black has exactly one
/// stone more than White (181 / 180). Moves are ordered greedily: the first
/// remaining cell of the colour to move that is legal (not a double-three).
#[cfg(test)]
pub fn full_board_draw_actions() -> Vec<Action> {
    const ROW_SHIFT: u32 = 0b000_0100_0101_1110_1111;
    let colour = |x: usize, y: usize| {
        if (x as u32 + ((ROW_SHIFT >> y) & 1)) % 2 == 1 {
            Cell::Black
        } else {
            Cell::White
        }
    };
    let mut game = Game::new(OpeningRule::Standard);
    let mut remaining: Vec<(usize, usize)> = (0..BOARD_SIZE)
        .flat_map(|y| (0..BOARD_SIZE).map(move |x| (x, y)))
        .collect();
    let mut actions = Vec::with_capacity(remaining.len());
    while !remaining.is_empty() {
        let turn = game.board.turn;
        let i = remaining
            .iter()
            .position(|&(x, y)| colour(x, y) == turn && game.check_move(x, y).is_ok())
            .expect("no legal cell of the right colour left");
        let (x, y) = remaining.remove(i);
        game.play(x, y, MoveInfo::default()).unwrap();
        actions.push(Action::Move { x, y });
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::opening::Phase;

    fn mv(x: usize, y: usize) -> Action {
        Action::Move { x, y }
    }

    fn play_all(game: &mut Game, moves: &[(usize, usize)]) {
        for &(x, y) in moves {
            game.play(x, y, MoveInfo::default()).unwrap();
        }
    }

    #[test]
    fn undo_redo_restores_positions() {
        let mut game = Game::new(OpeningRule::Standard);
        play_all(&mut game, &[(9, 9), (10, 10), (9, 10)]);
        let after3 = game.board.cells;
        assert!(game.undo());
        assert_eq!(game.board.move_count, 2);
        assert_eq!(game.board.cells[10][9], Cell::Empty);
        assert_eq!(game.board.turn, Cell::Black);
        assert!(game.can_redo());
        assert!(game.redo());
        assert_eq!(game.board.cells, after3);
        assert!(!game.redo());
        // Undo everything, then redo everything.
        while game.undo() {}
        assert_eq!(game.board.move_count, 0);
        assert!(!game.undo());
        while game.redo() {}
        assert_eq!(game.board.cells, after3);
    }

    #[test]
    fn new_move_clears_redo() {
        let mut game = Game::new(OpeningRule::Standard);
        play_all(&mut game, &[(9, 9), (10, 10)]);
        game.undo();
        game.play(3, 3, MoveInfo::default()).unwrap();
        assert!(!game.can_redo());
        assert_eq!(game.board.cells[3][3], Cell::White);
    }

    #[test]
    fn undo_restores_captured_stones_and_counts() {
        let mut game = Game::new(OpeningRule::Standard);
        // Black captures the white pair (10,9),(11,9) by playing (12,9).
        play_all(&mut game, &[(9, 9), (10, 9), (0, 0), (11, 9), (12, 9)]);
        assert_eq!(game.board.black_captures, 1);
        assert_eq!(game.board.cells[9][10], Cell::Empty);
        game.undo();
        assert_eq!(game.board.black_captures, 0);
        assert_eq!(game.board.cells[9][10], Cell::White);
        assert_eq!(game.board.cells[9][11], Cell::White);
        game.redo();
        assert_eq!(game.board.black_captures, 1);
    }

    #[test]
    fn undo_after_win_resumes_game() {
        let mut game = Game::new(OpeningRule::Standard);
        for i in 0..4 {
            play_all(&mut game, &[(i, 0), (i, 5)]);
        }
        play_all(&mut game, &[(4, 0)]);
        assert_eq!(game.winner, Victory::Win(Cell::Black));
        assert!(game.play(4, 5, MoveInfo::default()).is_err());
        game.undo();
        assert!(!game.is_over());
        game.redo();
        assert_eq!(game.winner, Victory::Win(Cell::Black));
    }

    #[test]
    fn entries_keep_metadata_through_undo() {
        let mut game = Game::new(OpeningRule::Standard);
        let info = MoveInfo {
            ai_ms: 123,
            search: Some(SearchInfo {
                depth: 7,
                nodes: 42,
                score: 5,
            }),
        };
        game.play(9, 9, info).unwrap();
        game.play(10, 10, MoveInfo::default()).unwrap();
        game.undo();
        assert_eq!(game.entries().len(), 1);
        assert_eq!(game.entries()[0].info, info);
        game.redo();
        assert_eq!(game.entries().len(), 2);
    }

    #[test]
    fn replay_rejects_illegal_actions() {
        assert!(Game::replay(OpeningRule::Standard, &[mv(9, 9), mv(9, 9)]).is_err());
        assert!(Game::replay(OpeningRule::Standard, &[mv(19, 0)]).is_err());
        assert!(Game::replay(OpeningRule::Pro, &[mv(0, 0)]).is_err());
        assert!(Game::replay(
            OpeningRule::Standard,
            &[Action::Choose(SwapChoice::TakeBlack)]
        )
        .is_err());
        let ok = Game::replay(OpeningRule::Pro, &[mv(9, 9), mv(10, 9), mv(12, 9)]).unwrap();
        assert_eq!(ok.board.move_count, 3);
    }

    #[test]
    fn pro_rule_enforced_on_play() {
        let mut game = Game::new(OpeningRule::Pro);
        assert!(game.play(3, 3, MoveInfo::default()).is_err());
        play_all(&mut game, &[(9, 9), (10, 10)]);
        assert!(game.play(11, 11, MoveInfo::default()).is_err());
        assert!(game.play(12, 12, MoveInfo::default()).is_ok());
    }

    #[test]
    fn fallback_move_respects_pro_rule() {
        let mut game = Game::new(OpeningRule::Pro);
        assert_eq!(game.fallback_move(), Some((9, 9)));
        play_all(&mut game, &[(9, 9), (10, 10)]);
        let (x, y) = game.fallback_move().unwrap();
        assert!(x.abs_diff(9).max(y.abs_diff(9)) >= 3);
        assert!(game.check_move(x, y).is_ok());
    }

    #[test]
    fn swap_flow_with_undo() {
        let mut game = Game::new(OpeningRule::Swap2);
        play_all(&mut game, &[(9, 9), (10, 10), (8, 10)]);
        assert!(game.opening.is_choosing());
        assert_eq!(game.actor(), Side::Second);
        assert!(game.play(5, 5, MoveInfo::default()).is_err());
        game.choose(SwapChoice::PlaceTwo).unwrap();
        play_all(&mut game, &[(11, 11), (7, 11)]);
        assert_eq!(
            game.opening.phase,
            Phase::Choosing {
                by: Side::First,
                allow_place_two: false
            }
        );
        game.choose(SwapChoice::TakeWhite).unwrap();
        assert_eq!(game.opening.black_side, Side::Second);
        assert_eq!(game.board.turn, Cell::White);
        assert_eq!(game.actor(), Side::First);

        // Undo the choice: back to the choosing phase.
        game.undo();
        assert!(game.opening.is_choosing());
        assert_eq!(game.actor(), Side::First);
        game.redo();
        assert_eq!(game.opening.phase, Phase::Done);
        // Replay from the action list gives the same state.
        let replayed = Game::replay(OpeningRule::Swap2, &game.actions()).unwrap();
        assert_eq!(replayed.board.cells, game.board.cells);
        assert_eq!(replayed.opening, game.opening);
    }

    #[test]
    fn auto_choice_is_a_colour() {
        let mut game = Game::new(OpeningRule::Swap);
        play_all(&mut game, &[(9, 9), (10, 10), (8, 10)]);
        let c = game.auto_choice();
        assert!(c == SwapChoice::TakeBlack || c == SwapChoice::TakeWhite);
        game.choose(c).unwrap();
    }

    #[test]
    fn full_board_ends_in_a_draw() {
        let actions = full_board_draw_actions();
        assert_eq!(actions.len(), BOARD_SIZE * BOARD_SIZE);
        let (last, before) = actions.split_last().unwrap();
        let mut game = Game::replay(OpeningRule::Standard, before).unwrap();
        // One empty cell left: still playable, no capture happened.
        assert!(!game.is_over());
        assert!(game.has_legal_move());
        assert_eq!(game.board.black_captures + game.board.white_captures, 0);
        let Action::Move { x, y } = *last else {
            panic!("expected a stone");
        };
        game.play(x, y, MoveInfo::default()).unwrap();
        assert_eq!(game.winner, Victory::None);
        assert!(game.draw && game.is_over() && game.board_full());
        assert!(!game.has_legal_move());
        assert_eq!(game.fallback_move(), None);
        assert_eq!(game.check_move(0, 0), Err(String::from("The game is over")));

        // Undo resumes the game, redo restores the draw.
        assert!(game.undo());
        assert!(!game.is_over());
        assert!(game.redo());
        assert!(game.draw);
        // Replaying the whole record (what loading a save does) gives the draw.
        let replayed = Game::replay(OpeningRule::Standard, &game.actions()).unwrap();
        assert!(replayed.draw && replayed.winner == Victory::None);
    }

    /// Issue #41: a double-three needs an empty cell on both sides of the
    /// played stone along two lines, so the last empty cell in reading order
    /// is always legal and "no legal move" can only mean "board full". Checked
    /// on random, dense positions (not necessarily reachable) for both colours.
    #[test]
    fn last_empty_cell_is_always_legal() {
        use rand::{Rng, SeedableRng};
        let mut rng = rand::rngs::StdRng::seed_from_u64(41);
        for round in 0..2000 {
            let mut game = Game::new(OpeningRule::Standard);
            let fill = 0.5 + 0.5 * (round as f64 / 2000.0);
            for row in game.board.cells.iter_mut() {
                for cell in row.iter_mut() {
                    if rng.gen_bool(fill) {
                        *cell = if rng.gen_bool(0.5) {
                            Cell::Black
                        } else {
                            Cell::White
                        };
                    }
                }
            }
            let last_empty = (0..BOARD_SIZE)
                .rev()
                .flat_map(|y| (0..BOARD_SIZE).rev().map(move |x| (x, y)))
                .find(|&(x, y)| game.board.cells[y][x] == Cell::Empty);
            for player in [Cell::Black, Cell::White] {
                game.board.turn = player;
                if let Some((x, y)) = last_empty {
                    assert!(
                        is_valid_move(&game.board, x, y, player),
                        "round {round}: last empty cell ({x}, {y}) refused for {player:?}"
                    );
                }
                assert_eq!(game.has_legal_move(), last_empty.is_some());
            }
        }
    }

    #[test]
    fn has_legal_move_respects_pro_rule() {
        let mut game = Game::new(OpeningRule::Pro);
        // First stone: only the centre is allowed, and it is found.
        assert!(game.has_legal_move());
        play_all(&mut game, &[(9, 9), (10, 10)]);
        assert!(game.has_legal_move());
        assert!(!game.is_over());
    }
}
