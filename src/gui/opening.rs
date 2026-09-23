//! Opening rules (Standard, Pro, Swap, Swap2) and the swap state machine.
//!
//! Stones always alternate Black, White, Black, … on the board (Black moves
//! first). The swap rules only change *which player* ends up owning each
//! colour, so they are modelled with two players, `Side::First` (the player
//! who starts the opening) and `Side::Second`, and an `Opening` state that
//! says who must act and who owns Black once the opening is settled.
//!
//! - **Standard**: no restriction, First plays Black.
//! - **Pro**: Black's 1st stone on the centre, Black's 2nd stone (3rd stone of
//!   the game) at least 3 intersections away from the centre, i.e. outside
//!   the central 5×5 square. White is unrestricted.
//! - **Swap**: First places 3 stones (B, W, B), then Second chooses a colour.
//! - **Swap2**: First places 3 stones (B, W, B), then Second either chooses a
//!   colour, or places 2 more stones (W, B) and lets First choose a colour.
//!
//! After the colour choice, play resumes normally with White to move.

use serde::{Deserialize, Serialize};

use crate::board::{Board, Cell, BOARD_SIZE};

pub const CENTER: usize = BOARD_SIZE / 2;
/// Minimum Chebyshev distance from the centre for Black's 2nd stone (Pro).
pub const PRO_MIN_DISTANCE: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum OpeningRule {
    Standard,
    Pro,
    Swap,
    Swap2,
}

impl OpeningRule {
    pub const ALL: [OpeningRule; 4] = [
        OpeningRule::Standard,
        OpeningRule::Pro,
        OpeningRule::Swap,
        OpeningRule::Swap2,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OpeningRule::Standard => "Standard",
            OpeningRule::Pro => "Pro",
            OpeningRule::Swap => "Swap",
            OpeningRule::Swap2 => "Swap2",
        }
    }
}

/// One of the two players, independently of the colour they end up with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    First,
    Second,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::First => Side::Second,
            Side::Second => Side::First,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::First => "Player 1",
            Side::Second => "Player 2",
        }
    }
}

/// Colour decision taken during a swap opening.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SwapChoice {
    /// The chooser plays Black.
    TakeBlack,
    /// The chooser plays White.
    TakeWhite,
    /// Swap2 only: the chooser places 2 more stones and hands the choice over.
    PlaceTwo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// `by` places `remaining` more stones (of alternating colours).
    Placing { by: Side, remaining: u8 },
    /// `by` must pick a `SwapChoice`.
    Choosing { by: Side, allow_place_two: bool },
    /// Opening settled: normal play.
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opening {
    pub rule: OpeningRule,
    pub phase: Phase,
    /// Player owning the Black stones (meaningful once `phase == Done`).
    pub black_side: Side,
}

impl Opening {
    pub fn new(rule: OpeningRule) -> Self {
        let phase = match rule {
            OpeningRule::Standard | OpeningRule::Pro => Phase::Done,
            OpeningRule::Swap | OpeningRule::Swap2 => Phase::Placing {
                by: Side::First,
                remaining: 3,
            },
        };
        Opening {
            rule,
            phase,
            black_side: Side::First,
        }
    }

    /// Player who must act now, given the colour to move on the board.
    pub fn actor(&self, turn: Cell) -> Side {
        match self.phase {
            Phase::Placing { by, .. } | Phase::Choosing { by, .. } => by,
            Phase::Done if turn == Cell::Black => self.black_side,
            Phase::Done => self.black_side.other(),
        }
    }

    pub fn is_choosing(&self) -> bool {
        matches!(self.phase, Phase::Choosing { .. })
    }

    /// Colour owned by `side`, once known.
    pub fn color_of(&self, side: Side) -> Option<Cell> {
        if self.phase != Phase::Done {
            return None;
        }
        Some(if side == self.black_side {
            Cell::Black
        } else {
            Cell::White
        })
    }

    /// Extra placement constraint of the opening rule (on top of
    /// `rules::is_valid_move`), for a stone about to be played on `board`.
    pub fn check_move(&self, board: &Board, x: usize, y: usize) -> Result<(), String> {
        if self.is_choosing() {
            return Err(String::from("Choose a colour first"));
        }
        if self.rule == OpeningRule::Pro {
            let dist = x.abs_diff(CENTER).max(y.abs_diff(CENTER));
            match board.move_count {
                0 if (x, y) != (CENTER, CENTER) => {
                    return Err(String::from(
                        "Pro rule: the first stone must be on the center",
                    ));
                }
                2 if dist < PRO_MIN_DISTANCE => {
                    return Err(format!(
                        "Pro rule: Black's 2nd stone must be at least {} intersections from the center",
                        PRO_MIN_DISTANCE
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Advance the state machine after a stone was placed.
    pub fn after_move(&mut self) {
        if let Phase::Placing { by, remaining } = self.phase {
            self.phase = if remaining > 1 {
                Phase::Placing {
                    by,
                    remaining: remaining - 1,
                }
            } else {
                Phase::Choosing {
                    by: by.other(),
                    allow_place_two: self.rule == OpeningRule::Swap2 && by == Side::First,
                }
            };
        }
    }

    /// Apply a colour choice. Fails if no choice is expected or if
    /// `PlaceTwo` is not allowed.
    pub fn choose(&mut self, choice: SwapChoice) -> Result<(), String> {
        let Phase::Choosing {
            by,
            allow_place_two,
        } = self.phase
        else {
            return Err(String::from("No colour choice is expected now"));
        };
        match choice {
            SwapChoice::TakeBlack => {
                self.black_side = by;
                self.phase = Phase::Done;
            }
            SwapChoice::TakeWhite => {
                self.black_side = by.other();
                self.phase = Phase::Done;
            }
            SwapChoice::PlaceTwo if allow_place_two => {
                self.phase = Phase::Placing { by, remaining: 2 };
            }
            SwapChoice::PlaceTwo => {
                return Err(String::from("Placing two more stones is not allowed now"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_with(moves: &[(usize, usize)]) -> Board {
        let mut board = Board::new();
        for &(x, y) in moves {
            let turn = board.turn;
            board.make_move(x, y, turn);
        }
        board
    }

    #[test]
    fn standard_has_no_constraint() {
        let o = Opening::new(OpeningRule::Standard);
        assert_eq!(o.phase, Phase::Done);
        assert!(o.check_move(&Board::new(), 0, 0).is_ok());
        assert_eq!(o.actor(Cell::Black), Side::First);
        assert_eq!(o.actor(Cell::White), Side::Second);
    }

    #[test]
    fn pro_first_stone_on_center() {
        let o = Opening::new(OpeningRule::Pro);
        assert!(o.check_move(&Board::new(), 3, 3).is_err());
        assert!(o.check_move(&Board::new(), CENTER, CENTER).is_ok());
    }

    #[test]
    fn pro_second_black_stone_outside_central_square() {
        let o = Opening::new(OpeningRule::Pro);
        let board = board_with(&[(CENTER, CENTER), (CENTER + 1, CENTER)]);
        // Inside the central 5x5 square: refused.
        assert!(o.check_move(&board, CENTER + 2, CENTER + 2).is_err());
        assert!(o.check_move(&board, CENTER - 2, CENTER).is_err());
        // Distance 3 (Chebyshev): accepted.
        assert!(o.check_move(&board, CENTER + 3, CENTER).is_ok());
        assert!(o.check_move(&board, CENTER - 3, CENTER + 1).is_ok());
        // White's stone is unrestricted.
        let board = board_with(&[(CENTER, CENTER)]);
        assert!(o.check_move(&board, CENTER + 1, CENTER).is_ok());
        // Later moves are unrestricted.
        let board = board_with(&[(9, 9), (10, 9), (12, 9), (10, 10)]);
        assert!(o.check_move(&board, 9, 10).is_ok());
    }

    #[test]
    fn swap_flow() {
        let mut o = Opening::new(OpeningRule::Swap);
        for _ in 0..3 {
            assert_eq!(o.actor(Cell::Black), Side::First);
            o.after_move();
        }
        assert_eq!(
            o.phase,
            Phase::Choosing {
                by: Side::Second,
                allow_place_two: false
            }
        );
        assert!(o.check_move(&Board::new(), 9, 9).is_err());
        assert!(o.choose(SwapChoice::PlaceTwo).is_err());
        o.choose(SwapChoice::TakeBlack).unwrap();
        assert_eq!(o.phase, Phase::Done);
        assert_eq!(o.black_side, Side::Second);
        // White (Player 1) moves next.
        assert_eq!(o.actor(Cell::White), Side::First);
        assert_eq!(o.color_of(Side::First), Some(Cell::White));
        assert!(o.choose(SwapChoice::TakeWhite).is_err());
    }

    #[test]
    fn swap2_take_white_keeps_colours() {
        let mut o = Opening::new(OpeningRule::Swap2);
        (0..3).for_each(|_| o.after_move());
        o.choose(SwapChoice::TakeWhite).unwrap();
        assert_eq!(o.black_side, Side::First);
        assert_eq!(o.actor(Cell::White), Side::Second);
    }

    #[test]
    fn swap2_place_two_hands_choice_back() {
        let mut o = Opening::new(OpeningRule::Swap2);
        (0..3).for_each(|_| o.after_move());
        o.choose(SwapChoice::PlaceTwo).unwrap();
        assert_eq!(
            o.phase,
            Phase::Placing {
                by: Side::Second,
                remaining: 2
            }
        );
        assert_eq!(o.actor(Cell::White), Side::Second);
        o.after_move();
        o.after_move();
        assert_eq!(
            o.phase,
            Phase::Choosing {
                by: Side::First,
                allow_place_two: false
            }
        );
        assert!(o.choose(SwapChoice::PlaceTwo).is_err());
        o.choose(SwapChoice::TakeWhite).unwrap();
        assert_eq!(o.black_side, Side::Second);
        assert_eq!(o.actor(Cell::White), Side::First);
    }
}
