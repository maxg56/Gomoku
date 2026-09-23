//! Save / load a game as JSON: game mode, opening rule and action list.
//!
//! Loading never panics: every error (I/O, oversized file, bad JSON, unknown
//! format, illegal move) is reported as an `Err(String)` for the UI.

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::board::Cell;

use super::game::{Action, Game};
use super::opening::OpeningRule;
use super::GameMode;

pub const FORMAT: &str = "gomoku-save";
pub const VERSION: u32 = 1;
pub const DEFAULT_PATH: &str = "gomoku_save.json";
/// A full game is a few kB: anything much larger is not a save file.
const MAX_FILE_SIZE: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SavedMode {
    /// Human vs AI, the AI being the second player (White by default).
    HumanVsAiWhite,
    /// Human vs AI, the AI being the first player (Black by default).
    HumanVsAiBlack,
    HumanVsHuman,
    AiVsAi,
}

impl From<GameMode> for SavedMode {
    fn from(mode: GameMode) -> Self {
        match mode {
            GameMode::HumanVsAI {
                ai_color: Cell::Black,
            } => SavedMode::HumanVsAiBlack,
            GameMode::HumanVsAI { .. } => SavedMode::HumanVsAiWhite,
            GameMode::HumanVsHuman => SavedMode::HumanVsHuman,
            GameMode::AIVsAI => SavedMode::AiVsAi,
        }
    }
}

impl From<SavedMode> for GameMode {
    fn from(mode: SavedMode) -> Self {
        match mode {
            SavedMode::HumanVsAiWhite => GameMode::HumanVsAI {
                ai_color: Cell::White,
            },
            SavedMode::HumanVsAiBlack => GameMode::HumanVsAI {
                ai_color: Cell::Black,
            },
            SavedMode::HumanVsHuman => GameMode::HumanVsHuman,
            SavedMode::AiVsAi => GameMode::AIVsAI,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct SaveFile {
    pub format: String,
    pub version: u32,
    pub mode: SavedMode,
    pub opening: OpeningRule,
    pub actions: Vec<Action>,
}

pub fn to_json(mode: GameMode, game: &Game) -> Result<String, String> {
    let file = SaveFile {
        format: FORMAT.to_string(),
        version: VERSION,
        mode: mode.into(),
        opening: game.rule(),
        actions: game.actions(),
    };
    serde_json::to_string_pretty(&file).map_err(|e| format!("Cannot encode game: {}", e))
}

/// Parse and validate a save: the actions are replayed from the empty board.
pub fn from_json(json: &str) -> Result<(GameMode, Game), String> {
    let file: SaveFile =
        serde_json::from_str(json).map_err(|e| format!("Invalid save file: {}", e))?;
    if file.format != FORMAT {
        return Err(format!("Not a Gomoku save (format {:?})", file.format));
    }
    if file.version != VERSION {
        return Err(format!("Unsupported save version {}", file.version));
    }
    let game = Game::replay(file.opening, &file.actions)
        .map_err(|e| format!("Invalid save file: {}", e))?;
    Ok((file.mode.into(), game))
}

pub fn save_to_file(path: &Path, mode: GameMode, game: &Game) -> Result<(), String> {
    let json = to_json(mode, game)?;
    std::fs::write(path, json).map_err(|e| format!("Cannot write {}: {}", path.display(), e))
}

pub fn load_from_file(path: &Path) -> Result<(GameMode, Game), String> {
    let file =
        std::fs::File::open(path).map_err(|e| format!("Cannot open {}: {}", path.display(), e))?;
    let mut json = String::new();
    file.take(MAX_FILE_SIZE + 1)
        .read_to_string(&mut json)
        .map_err(|e| format!("Cannot read {}: {}", path.display(), e))?;
    if json.len() as u64 > MAX_FILE_SIZE {
        return Err(format!("{} is too large to be a save file", path.display()));
    }
    from_json(&json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::game::{full_board_draw_actions, MoveInfo};
    use crate::gui::opening::SwapChoice;

    fn sample_game() -> Game {
        let mut game = Game::new(OpeningRule::Swap2);
        for (x, y) in [(9, 9), (10, 10), (8, 10)] {
            game.play(x, y, MoveInfo::default()).unwrap();
        }
        game.choose(SwapChoice::TakeBlack).unwrap();
        game.play(11, 11, MoveInfo::default()).unwrap();
        game
    }

    #[test]
    fn json_round_trip() {
        let game = sample_game();
        let mode = GameMode::HumanVsAI {
            ai_color: Cell::Black,
        };
        let json = to_json(mode, &game).unwrap();
        let (mode2, game2) = from_json(&json).unwrap();
        assert!(mode2 == mode);
        assert_eq!(game2.actions(), game.actions());
        assert_eq!(game2.board.cells, game.board.cells);
        assert_eq!(game2.opening, game.opening);
        assert_eq!(game2.board.turn, game.board.turn);
    }

    #[test]
    fn all_modes_round_trip() {
        for mode in [
            GameMode::HumanVsAI {
                ai_color: Cell::White,
            },
            GameMode::HumanVsAI {
                ai_color: Cell::Black,
            },
            GameMode::HumanVsHuman,
            GameMode::AIVsAI,
        ] {
            let json = to_json(mode, &Game::new(OpeningRule::Pro)).unwrap();
            let (m, g) = from_json(&json).unwrap();
            assert!(m == mode);
            assert_eq!(g.rule(), OpeningRule::Pro);
        }
    }

    /// Issue #41: a drawn game stays drawn after a save / load round trip.
    #[test]
    fn drawn_game_round_trip() {
        let game = Game::replay(OpeningRule::Standard, &full_board_draw_actions()).unwrap();
        assert!(game.draw);
        let json = to_json(GameMode::HumanVsHuman, &game).unwrap();
        let (_, loaded) = from_json(&json).unwrap();
        assert!(loaded.draw && loaded.is_over());
        assert_eq!(loaded.winner, crate::rules::Victory::None);
        assert_eq!(loaded.board.cells, game.board.cells);
    }

    #[test]
    fn invalid_json_is_an_error() {
        for bad in [
            "",
            "not json",
            "{}",
            "[1,2,3]",
            r#"{"format":"gomoku-save","version":1,"mode":"Nope","opening":"Standard","actions":[]}"#,
            r#"{"format":"gomoku-save","version":1,"mode":"AiVsAi","opening":"Standard","actions":[{"Move":{"x":-1,"y":0}}]}"#,
            r#"{"format":"other","version":1,"mode":"AiVsAi","opening":"Standard","actions":[]}"#,
            r#"{"format":"gomoku-save","version":99,"mode":"AiVsAi","opening":"Standard","actions":[]}"#,
        ] {
            assert!(from_json(bad).is_err(), "accepted: {}", bad);
        }
    }

    #[test]
    fn illegal_moves_in_file_are_an_error() {
        let base = |actions: &str| {
            format!(
                r#"{{"format":"gomoku-save","version":1,"mode":"AiVsAi","opening":"Pro","actions":{}}}"#,
                actions
            )
        };
        // Occupied cell, out of bounds, Pro violation, unexpected choice.
        for actions in [
            r#"[{"Move":{"x":9,"y":9}},{"Move":{"x":9,"y":9}}]"#,
            r#"[{"Move":{"x":9,"y":9}},{"Move":{"x":400,"y":9}}]"#,
            r#"[{"Move":{"x":0,"y":0}}]"#,
            r#"[{"Choose":"TakeBlack"}]"#,
        ] {
            let Err(err) = from_json(&base(actions)) else {
                panic!("accepted: {}", actions);
            };
            assert!(err.contains("Invalid save file"), "{}", err);
        }
        assert!(from_json(&base(r#"[{"Move":{"x":9,"y":9}}]"#)).is_ok());
    }

    #[test]
    fn file_round_trip_and_missing_file() {
        let dir = std::env::temp_dir().join(format!("gomoku-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.json");
        let game = sample_game();
        save_to_file(&path, GameMode::HumanVsHuman, &game).unwrap();
        let (mode, loaded) = load_from_file(&path).unwrap();
        assert!(mode == GameMode::HumanVsHuman);
        assert_eq!(loaded.actions(), game.actions());

        std::fs::write(&path, "garbage").unwrap();
        assert!(load_from_file(&path).is_err());
        assert!(load_from_file(&dir.join("missing.json")).is_err());
        // A directory is not a save file either.
        assert!(load_from_file(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
