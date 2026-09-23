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

// 3. Double-four used to be forbidden by is_valid_move (issue #8, fixed)
#[test]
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

// 4. Incremental caches must stay exact after a capture (issue #11)
#[test]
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
    assert_eq!(b.cells[9][6], Cell::Empty, "setup must trigger a capture");
    assert_eq!(b.cells[9][7], Cell::Empty, "setup must trigger a capture");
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
    assert_eq!(inc_cap, b.capturable_cache);
}

/// Full recomputation of every incremental cache, for comparison.
fn full_caches(b: &Board) -> ([i32; 2], [i32; 2], [[i32; THREAT_KINDS]; 2]) {
    let mut fresh = b.clone();
    heuristic::init_score_cache(&mut fresh);
    heuristic::init_capturable_cache(&mut fresh);
    heuristic::init_threat_cache(&mut fresh);
    (
        fresh.score_cache,
        fresh.capturable_cache,
        fresh.threat_cache,
    )
}

fn assert_caches_exact(b: &Board, ctx: &str) {
    let (score, cap, threat) = full_caches(b);
    assert_eq!(b.score_cache, score, "score_cache drift {ctx}");
    assert_eq!(b.capturable_cache, cap, "capturable_cache drift {ctx}");
    assert_eq!(b.threat_cache, threat, "threat_cache drift {ctx}");
}

// Property test for issue #11: random legal games (biased towards captures)
// played with `make_move_with_caches`; after every move and every undo the
// incremental caches must equal a full recomputation.
#[test]
fn audit_cache_exact_random_games_with_captures() {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    let mut rng = StdRng::seed_from_u64(0x60_4D_0C_11);
    let mut total_captures = 0usize;
    let mut total_moves = 0usize;

    for game in 0..40 {
        let mut b = Board::new();
        heuristic::init_score_cache(&mut b);
        heuristic::init_capturable_cache(&mut b);
        heuristic::init_threat_cache(&mut b);
        let mut history = Vec::new();
        let mut snapshots = Vec::new();

        for ply in 0..120 {
            let player = b.turn;
            // Keep games compact so captures actually happen.
            let legal: Vec<(usize, usize)> = b
                .find_nearby_moves(1)
                .into_iter()
                .filter(|&(x, y)| is_valid_move(&b, x, y, player))
                .collect();
            if legal.is_empty() {
                break;
            }
            let capturing: Vec<(usize, usize)> = legal
                .iter()
                .copied()
                .filter(|&(x, y)| !b.find_captures(x, y, player).is_empty())
                .collect();
            let (x, y) = if !capturing.is_empty() && rng.gen_bool(0.8) {
                capturing[rng.gen_range(0..capturing.len())]
            } else {
                legal[rng.gen_range(0..legal.len())]
            };

            snapshots.push((b.cells, b.score_cache, b.capturable_cache, b.threat_cache));
            let undo = heuristic::make_move_with_caches(&mut b, x, y, player);
            total_moves += 1;
            total_captures += undo.captured.len() / 2;
            assert_caches_exact(&b, &format!("after game {game} ply {ply} move ({x},{y})"));
            history.push(undo);

            // Occasionally undo right away to exercise undo mid-game.
            if rng.gen_bool(0.1) {
                let undo = history.pop().unwrap();
                b.undo_move(&undo);
                let snap = snapshots.pop().unwrap();
                assert!(b.cells == snap.0, "board not restored by undo");
                assert_eq!(
                    (b.score_cache, b.capturable_cache, b.threat_cache),
                    (snap.1, snap.2, snap.3)
                );
                assert_caches_exact(&b, &format!("after undo game {game} ply {ply}"));
            }
        }

        // Unwind the whole game, checking each intermediate position.
        while let Some(undo) = history.pop() {
            b.undo_move(&undo);
            let snap = snapshots.pop().unwrap();
            assert!(b.cells == snap.0, "board not restored by undo");
            assert_caches_exact(&b, &format!("while unwinding game {game}"));
        }
    }

    assert!(
        total_captures >= 50,
        "test must exercise captures (got {total_captures} in {total_moves} moves)"
    );
}

// 5. Depth reached in self-play (issue #10): the subject requires depth >= 10
// with an average below 500 ms per move. Timing-dependent, so it is run
// manually on an idle machine (release build):
// `cargo test --release audit_selfplay_depth -- --ignored --nocapture`
#[test]
#[ignore = "issue #10: timing benchmark, run manually in release on an idle machine"]
fn audit_selfplay_depth() {
    const TIME_LIMIT_MS: u64 = 450;
    let mut b = Board::new();
    let mut ai = MinimaxAI::new(15, TIME_LIMIT_MS);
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
    let avg_ms = times.iter().sum::<u128>() / times.len() as u128;
    let max_ms = *times.iter().max().unwrap();
    let min_depth = *depths.iter().min().unwrap();
    eprintln!("depths: {:?}", depths);
    eprintln!("times : {:?}", times);
    eprintln!(
        "avg time {} ms, max time {} ms, min depth {}, avg depth {:.1}, {} nodes/s",
        avg_ms,
        max_ms,
        min_depth,
        depths.iter().sum::<i32>() as f64 / depths.len() as f64,
        nodes.iter().sum::<u64>() * 1000 / times.iter().sum::<u128>().max(1) as u64
    );
    assert!(min_depth >= 10, "min depth {min_depth} < 10: {depths:?}");
    assert!(avg_ms < 500, "average {avg_ms} ms >= 500 ms");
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

// Issue #9 (fixed): free-three windows used to start 6 cells back and miss (x,y).
#[test]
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

/// CPU time (user + system) of the current thread, in ms (Linux only, else 0).
fn thread_cpu_ms() -> u64 {
    let Ok(stat) = std::fs::read_to_string("/proc/thread-self/stat") else {
        return 0;
    };
    // Fields after the parenthesised command name; utime/stime are fields 14/15.
    let rest = stat.rsplit(')').next().unwrap_or("");
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = f.get(11).and_then(|v| v.parse().ok()).unwrap_or(0)
        + f.get(12).and_then(|v| v.parse().ok()).unwrap_or(0);
    ticks * 10
}

/// Fixed-depth search speed on a few deterministic openings: independent of
/// the time limit and of machine load (CPU time is reported too).
#[test]
#[ignore = "issue #10: slow benchmark, run manually"]
fn bench_fixed_depth_nodes_per_second() {
    let openings: [&[(usize, usize)]; 4] = [
        &[(9, 9)],
        &[(9, 9), (10, 10), (8, 10)],
        &[(9, 9), (10, 10), (8, 10), (10, 8), (10, 9), (8, 8)],
        &[
            (9, 9),
            (10, 10),
            (8, 10),
            (10, 8),
            (10, 9),
            (8, 8),
            (7, 11),
            (11, 7),
            (6, 12),
            (9, 11),
        ],
    ];
    let depth: i32 = std::env::var("BENCH_DEPTH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7);
    let (mut nodes, mut wall, mut cpu) = (0u64, 0u128, 0u64);
    for moves in openings {
        let mut b = Board::new();
        for &(x, y) in moves {
            b.make_move(x, y, b.turn);
        }
        let mut ai = MinimaxAI::new(depth, 600_000);
        let (t, c) = (std::time::Instant::now(), thread_cpu_ms());
        let mv = ai.get_best_move(&b);
        let (dt, dc) = (t.elapsed().as_millis(), thread_cpu_ms() - c);
        eprintln!(
            "{} stones: move {:?} depth {} nodes {} wall {} ms cpu {} ms",
            moves.len(),
            mv,
            ai.reached_depth,
            ai.last_nodes,
            dt,
            dc
        );
        nodes += ai.last_nodes;
        wall += dt;
        cpu += dc;
    }
    eprintln!(
        "TOTAL depth {depth}: nodes {nodes} wall {wall} ms cpu {cpu} ms => {} nodes/s (cpu)",
        nodes * 1000 / cpu.max(1)
    );
}
