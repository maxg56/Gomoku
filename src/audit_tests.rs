//! Reproduction tests from the code audit (see GitHub issues #6–#20).
//! Failing tests are `#[ignore]`d with the issue they track; run them with
//! `cargo test --release audit_ -- --ignored --nocapture`.

use crate::ai::heuristic;
use crate::ai::move_gen::find_winning_moves;
use crate::ai::MinimaxAI;
use crate::board::*;
use crate::rules::*;

// 1. Directional bug: closed four whose winning cell is at the "far" end
#[test]
fn audit_far_end_win_detected() {
    let mut b = Board::new();
    b.cells[9][4] = Cell::White; // blocker
    for i in 5..9 {
        b.cells[9][i] = Cell::Black;
    }
    b.turn = Cell::Black;
    let wins = find_winning_moves(&mut b, Cell::Black);
    eprintln!("far-end wins found: {:?}", wins);
    assert!(
        wins.contains(&(9, 9)),
        "winning move at far end (9,9) not found"
    );
}

#[test]
fn audit_broken_four_threat_detected() {
    use crate::ai::move_gen::find_threat_moves;
    let mut b = Board::new();
    // row 9: cols 5,6,8 black → (7,9) fills the hole, (4,9)/(9,9) make broken fours
    b.cells[9][5] = Cell::Black;
    b.cells[9][6] = Cell::Black;
    b.cells[9][8] = Cell::Black;
    b.turn = Cell::Black;
    let threats = find_threat_moves(&mut b, Cell::Black, 4);
    eprintln!("4-threats: {:?}", threats);
    assert!(
        threats.contains(&(7, 9)),
        "filling the hole X X _ X must be a 4-threat"
    );
    assert!(
        threats.contains(&(4, 9)),
        "X X _ X + far-left stone is a broken four"
    );
    assert!(
        threats.contains(&(9, 9)),
        "X X _ X + far-right stone is a broken four"
    );
}

#[test]
fn audit_ai_blocks_far_end_closed_four() {
    let mut b = Board::new();
    b.cells[9][4] = Cell::Black; // blocker (black)
    for i in 5..9 {
        b.cells[9][i] = Cell::White;
    }
    b.cells[3][3] = Cell::Black;
    b.cells[15][15] = Cell::Black; // filler so move_count parity irrelevant
    b.turn = Cell::Black;
    let mut ai = MinimaxAI::new(6, 400);
    let mv = ai.get_best_move(&b);
    eprintln!("AI move vs far-end closed four: {:?}", mv);
    assert_eq!(mv, (9, 9), "AI must block at (9,9)");
}

// 2. Double-three off-by-one: four + three in different directions must be legal
#[test]
fn audit_four_three_is_legal() {
    let mut b = Board::new();
    // horizontal: _ X X X . X  → placing at (9,9) makes XXX_X? no; make a plain four: X X X at 6,7,8 + placed at 9 = four
    for i in 6..9 {
        b.cells[9][i] = Cell::Black;
    }
    // vertical open three via placed stone: (9,7),(9,8) + placed (9,9)
    b.cells[7][9] = Cell::Black;
    b.cells[8][9] = Cell::Black;
    b.turn = Cell::Black;
    let ok = is_valid_move(&b, 9, 9, Cell::Black);
    eprintln!("four+three legal? {}", ok);
    assert!(ok, "4-3 must be legal");
}

#[test]
fn audit_preexisting_three_counted() {
    // Off-by-one: window at xi-6 does not contain xi. Pre-existing free three
    // on the same row, plus one real free three created vertically → should be legal.
    let mut b = Board::new();
    // row 9: cols 3,4,5 black, cols 2,6,7 empty ; placed stone at col 9 (gap at 8 empty too)
    for i in 3..6 {
        b.cells[9][i] = Cell::Black;
    }
    // vertical three via placed stone at (9,9): (9,7),(9,8)
    b.cells[7][9] = Cell::Black;
    b.cells[8][9] = Cell::Black;
    b.turn = Cell::Black;
    let ok = is_valid_move(&b, 9, 9, Cell::Black);
    eprintln!("pre-existing three + new three legal? {}", ok);
    assert!(ok, "move creates only ONE new free-three; must be legal");
}

// 3. Double-four forbidden by is_valid_move
#[test]
#[ignore = "issue #8: double-four wrongly forbidden"]
fn audit_double_four_forbidden() {
    let mut b = Board::new();
    for i in 6..9 {
        b.cells[9][i] = Cell::Black;
    } // horizontal 3 → 4 with (9,9)
    for i in 6..9 {
        b.cells[i][9] = Cell::Black;
    } // vertical 3 → 4 with (9,9)
    b.turn = Cell::Black;
    let ok = is_valid_move(&b, 9, 9, Cell::Black);
    eprintln!("double-four legal? {}", ok);
    assert!(
        ok,
        "double-four must be legal (only double-three is forbidden)"
    );
}

// 4. Incremental caches drift after capture
#[test]
#[ignore = "issue #11: incremental caches drift after capture"]
fn audit_cache_drift_after_capture() {
    let mut b = Board::new();
    // White pair at (6,9),(7,9), black at (8,9); black plays (5,9) → captures
    b.cells[9][6] = Cell::White;
    b.cells[9][7] = Cell::White;
    b.cells[9][8] = Cell::Black;
    // give white pair some vertical structure so their removal changes other lines
    b.cells[7][6] = Cell::White;
    b.cells[8][6] = Cell::White; // vertical white 3 with (6,9)
    b.cells[7][7] = Cell::White;
    b.cells[8][7] = Cell::White;
    b.turn = Cell::Black;
    heuristic::init_score_cache(&mut b);
    heuristic::init_capturable_cache(&mut b);
    heuristic::init_threat_cache(&mut b);
    let _undo = heuristic::make_move_with_caches(&mut b, 5, 9, Cell::Black);
    let inc_score = b.score_cache;
    let inc_threat = b.threat_cache;
    let inc_cap = b.capturable_cache;
    heuristic::init_score_cache(&mut b);
    heuristic::init_capturable_cache(&mut b);
    heuristic::init_threat_cache(&mut b);
    eprintln!("score  inc={:?} full={:?}", inc_score, b.score_cache);
    eprintln!("threat inc={:?} full={:?}", inc_threat, b.threat_cache);
    eprintln!("capt   inc={:?} full={:?}", inc_cap, b.capturable_cache);
    assert_eq!(inc_score, b.score_cache);
    assert_eq!(inc_threat, b.threat_cache);
}

// 5. Depth reached in self-play
#[test]
#[ignore = "issue #10: slow benchmark, run manually"]
fn audit_selfplay_depth() {
    let mut b = Board::new();
    let mut ai = MinimaxAI::new(15, 450);
    let mut depths = vec![];
    let mut times = vec![];
    let mut nodes = vec![];
    for _ in 0..30 {
        if check_victory(&b) != Victory::None {
            break;
        }
        let t = std::time::Instant::now();
        let (x, y) = ai.get_best_move(&b);
        times.push(t.elapsed().as_millis());
        depths.push(ai.reached_depth);
        nodes.push(ai.last_nodes);
        b.make_move(x, y, b.turn);
    }
    eprintln!("depths: {:?}", depths);
    eprintln!("times : {:?}", times);
    eprintln!(
        "avg time {} ms, min depth {}, avg depth {:.1}, {} nodes/s",
        times.iter().sum::<u128>() / times.len() as u128,
        depths.iter().min().unwrap(),
        depths.iter().sum::<i32>() as f64 / depths.len() as f64,
        nodes.iter().sum::<u64>() * 1000 / times.iter().sum::<u128>().max(1) as u64
    );
}

#[test]
fn audit_ai_takes_far_end_win() {
    let mut b = Board::new();
    b.cells[9][4] = Cell::White; // blocker
    for i in 5..9 {
        b.cells[9][i] = Cell::Black;
    } // black closed four, win at (9,9)
      // white open three elsewhere
    for i in 5..8 {
        b.cells[14][i] = Cell::White;
    }
    b.cells[2][2] = Cell::White;
    b.turn = Cell::Black;
    let mut ai = MinimaxAI::new(6, 400);
    let mv = ai.get_best_move(&b);
    eprintln!("AI move with far-end win available: {:?}", mv);
    assert_eq!(mv, (9, 9), "AI must take the immediate win at (9,9)");
}

#[test]
fn audit_priority_moves_far_end() {
    use crate::ai::move_gen::get_priority_moves;
    let mut b = Board::new();
    b.cells[9][4] = Cell::White;
    for i in 5..9 {
        b.cells[9][i] = Cell::Black;
    }
    for i in 5..8 {
        b.cells[14][i] = Cell::White;
    }
    b.cells[2][2] = Cell::White;
    b.turn = Cell::Black;
    let moves = get_priority_moves(&mut b, Cell::Black);
    eprintln!("priority moves: {:?}", moves);
    assert_eq!(
        moves,
        vec![(9, 9)],
        "immediate win must be the only priority move"
    );
}

// Issue #7: `scan_candidates` used to stop after the first 50 nearby cells (30 for
// tactical moves) in board scan order, so anything on the lower rows was invisible
// once ~10 stones were scattered on the board.

/// Scatter stones on rows 2 and 9 so that `find_nearby_moves(2)` returns far more
/// than 50 cells, all of them scanned before row 14.
fn issue7_board_with_many_candidates() -> Board {
    let mut b = Board::new();
    for x in (0..BOARD_SIZE).step_by(2) {
        b.cells[2][x] = Cell::Black;
        b.cells[9][x] = Cell::Black;
    }
    b
}

#[test]
fn audit_issue7_threat_moves_see_bottom_of_board() {
    use crate::ai::move_gen::find_threat_moves;
    let mut b = issue7_board_with_many_candidates();
    // white open three on row 14: (4,14) and (8,14) both make a four
    for i in 5..8 {
        b.cells[14][i] = Cell::White;
    }
    b.turn = Cell::White;
    assert!(
        b.find_nearby_moves(2).len() > 50,
        "test needs > 50 candidates"
    );
    let threats = find_threat_moves(&mut b, Cell::White, 4);
    eprintln!("4-threats: {:?}", threats);
    assert!(threats.contains(&(4, 14)));
    assert!(threats.contains(&(8, 14)));
}

#[test]
fn audit_issue7_priority_moves_defend_bottom_open_three() {
    use crate::ai::move_gen::get_priority_moves;
    let mut b = issue7_board_with_many_candidates();
    // white open three on row 15: black must consider (4,15) / (8,15)
    for i in 5..8 {
        b.cells[15][i] = Cell::White;
    }
    b.turn = Cell::Black;
    let moves = get_priority_moves(&mut b, Cell::Black);
    eprintln!("priority moves: {:?}", moves);
    assert!(
        moves.contains(&(4, 15)),
        "defending the open three must be a priority move"
    );
    assert!(
        moves.contains(&(8, 15)),
        "defending the open three must be a priority move"
    );
}

#[test]
fn audit_issue7_tactical_moves_see_bottom_capture() {
    use crate::ai::move_gen::get_tactical_moves;
    let mut b = issue7_board_with_many_candidates();
    // row 16: B W W _  → black captures at (7,16)
    b.cells[16][4] = Cell::Black;
    b.cells[16][5] = Cell::White;
    b.cells[16][6] = Cell::White;
    b.turn = Cell::Black;
    assert!(
        b.find_nearby_moves(2).len() > 30,
        "test needs > 30 candidates"
    );
    let tactical = get_tactical_moves(&mut b, Cell::Black);
    eprintln!("tactical moves: {:?}", tactical);
    assert!(tactical.contains(&(7, 16)));
}

#[test]
fn audit_issue7_three_threats_are_ranked_not_scan_ordered() {
    use crate::ai::move_gen::get_priority_moves;
    let mut b = Board::new();
    // No 4-threat for either side, so get_priority_moves reaches the 3-threat
    // branch. Row 1 holds black pairs spaced far enough apart that no 5-window
    // sees two of them: > 5 cells scanned first each make a plain three.
    for x in [0, 1, 6, 7, 12, 13, 17, 18] {
        b.cells[1][x] = Cell::Black;
    }
    // Row 15: (8,15) makes a three AND captures the white pair above it.
    b.cells[15][9] = Cell::Black;
    b.cells[15][10] = Cell::Black;
    b.cells[12][8] = Cell::Black;
    b.cells[13][8] = Cell::White;
    b.cells[14][8] = Cell::White;
    b.turn = Cell::Black;
    let moves = get_priority_moves(&mut b, Cell::Black);
    eprintln!("priority moves: {:?}", moves);
    assert!(moves.len() <= 5);
    assert_eq!(
        moves[0],
        (8, 15),
        "three + capture on row 15 must outrank the plain threes of row 1"
    );
}

#[test]
fn audit_ai_misses_far_end_win_when_threat_elsewhere() {
    use crate::ai::move_gen::get_priority_moves;
    let mut b = Board::new();
    b.cells[9][4] = Cell::White;
    for i in 5..9 {
        b.cells[9][i] = Cell::Black;
    } // black closed four, win at (9,9)
    for i in 5..8 {
        b.cells[5][i] = Cell::White;
    } // white open three on row 5 (scanned early)
    b.turn = Cell::Black;
    eprintln!(
        "priority moves: {:?}",
        get_priority_moves(&mut b, Cell::Black)
    );
    let mut ai = MinimaxAI::new(6, 400);
    let mv = ai.get_best_move(&b);
    eprintln!("AI move: {:?}", mv);
    assert_eq!(mv, (9, 9));
}

#[test]
#[ignore = "issue #9: free-three window off-by-one"]
fn audit_double_three_off_by_one() {
    let mut b = Board::new();
    // row 9: col 3 empty, cols 4,5,6 black, cols 7,8 empty, placed stone at col 9
    // → window starting at xi-6=3 matches [0,1,1,1,0,0] but does NOT contain (9,9)
    for i in 4..7 {
        b.cells[9][i] = Cell::Black;
    }
    // vertical free three created by the placed stone
    b.cells[7][9] = Cell::Black;
    b.cells[8][9] = Cell::Black;
    b.turn = Cell::Black;
    let mut t = b.clone();
    t.cells[9][9] = Cell::Black;
    eprintln!(
        "double_three_move? {}",
        is_double_three_move(&t, 9, 9, Cell::Black)
    );
    assert!(
        is_valid_move(&b, 9, 9, Cell::Black),
        "only one NEW free-three → must be legal"
    );
}
