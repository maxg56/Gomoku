//! Move generation for the search.
//!
//! Every function here returns exactly what the original generator returned
//! (same moves, same order — see `move_gen_reference` and its equivalence
//! tests), but a node now scans its neighbourhood **once** (issue #10):
//! line bitmasks (`lines::LineMasks`) are built from the board, then for each
//! nearby cell a `Probe` computes, for both colours and without touching the
//! board, what `make_move` + line/window reads used to compute. The winning /
//! blocking / threat / candidate lists are derived from the probes, and the
//! legality test (double-three, from the same masks) only runs on the cells
//! that can actually be returned.

use super::heuristic;
use super::lines::{self, Around, LineMasks};
use crate::board::*;
use crate::rules::{check_victory_fast, has_five_around, last_move_in_five, Victory};

/// Quiet candidates kept at a node near the root.
pub const MAX_CANDIDATES: usize = 10;
/// Quiet candidates kept deeper in the tree (see `MinimaxAI`): tapering the
/// width with depth is what makes depth >= 10 affordable in quiet openings
/// (issue #10). Forcing moves (wins, blocks, 4- and 3-threats) are unaffected.
pub const DEEP_CANDIDATES: usize = 8;
/// Number of own 3-threats kept at a node (ranked by tactical score, not scan order).
const MAX_THREE_THREATS: usize = 5;
const NEARBY_RADIUS: usize = 2;
const MAX_CELLS: usize = BOARD_SIZE * BOARD_SIZE;

/// What playing a colour at an empty cell would produce, as if `make_move`
/// had been applied (captures included).
#[derive(Clone, Copy, Default)]
struct Probe {
    /// Longest consecutive run through the cell (`max_line_through`), ≥ 5 = five.
    /// Unless the probe is exact, a run shorter than 5 may read as 1.
    line: u8,
    /// Best unblocked 5-window through the cell, per direction (`best_window_count`).
    /// Unless the probe is exact, a count below 3 may read as 0.
    windows: [u8; 4],
    /// Pairs captured by the move.
    pairs: u8,
}

impl Probe {
    #[inline]
    fn max_window(&self) -> i32 {
        self.windows.iter().copied().max().unwrap_or(0) as i32
    }

    /// `max_line_through >= 5 || captures(player) >= 5` after the move.
    #[inline]
    fn is_win(&self, board: &Board, player: Cell) -> bool {
        self.line as usize >= WIN_LINE || board.captures(player) as u32 + self.pairs as u32 >= 5
    }
}

/// Compute the `Probe` of `player` at the empty cell (x, y).
///
/// Captured stones lie on the line of the capture direction at distance 1 and
/// 2, so they only change the line of that direction, where they are read as
/// empty. The player's own runs never include opponent cells, so captures do
/// not change `line`.
#[inline]
fn probe(around: &[Around; 4], exact: bool) -> Probe {
    let mut p = Probe::default();
    for (d, a) in around.iter().enumerate() {
        let cap = lines::captures(a);
        p.pairs += cap.0 as u8 + cap.1 as u8;
        let (line, window) = lines::line_after_move(a, cap, exact);
        p.line = p.line.max(line as u8);
        p.windows[d] = window as u8;
    }
    p
}

/// `rules::is_valid_move` for an empty cell, from the masks: a capturing move
/// or a move that makes a five is always legal, otherwise it must not create
/// two free-threes. `p.line` is exact from 5 up, even for a non-exact probe.
#[inline]
fn is_valid(lm: &LineMasks, x: usize, y: usize, player: Cell, p: &Probe) -> bool {
    if p.pairs > 0 {
        return true;
    }
    let mut threes = 0;
    for d in 0..DIRECTIONS.len() {
        if lines::free_three_through(&lm.around(x, y, d, player)) {
            threes += 1;
            if threes > 1 {
                return p.line as usize >= WIN_LINE;
            }
        }
    }
    true
}

#[inline]
fn around_all(lm: &LineMasks, x: usize, y: usize, player: Cell) -> [Around; 4] {
    [0, 1, 2, 3].map(|d| lm.around(x, y, d, player))
}

#[inline]
fn swap_all(around: &[Around; 4]) -> [Around; 4] {
    around.map(Around::swap)
}

/// `heuristic::quick_move_score` of `player` (the owner of `around`), from the masks.
#[inline]
fn quick_move_score(board: &Board, around: &[Around; 4], x: usize, y: usize, player: Cell) -> i32 {
    let (mut attack, mut defense) = (0, 0);
    let (mut own_pairs, mut opp_pairs) = (0, 0);
    for a in around {
        let other = a.swap();
        attack += lines::directional_term(a);
        defense += lines::directional_term(&other);
        let (p, n) = lines::captures(a);
        own_pairs += p as i32 + n as i32;
        let (p, n) = lines::captures(&other);
        opp_pairs += p as i32 + n as i32;
    }
    let captures = heuristic::capture_move_value(own_pairs, board.captures(player));
    let capture_block = heuristic::capture_move_value(opp_pairs, board.captures(player.opponent()));
    let center = BOARD_SIZE as i32 / 2;
    let distance = (x as i32 - center).abs() + (y as i32 - center).abs();
    attack + defense * 9 / 10 + captures + capture_block * 9 / 10 + (20 - distance) * 10
}

/// `score_move_tactically` of the original generator, from a probe.
#[inline]
fn tactical_score(quick: i32, board: &Board, player: Cell, p: &Probe) -> i32 {
    let mut score = quick / 10;
    if p.is_win(board, player) {
        score += 1_000_000;
    }
    score += 2 * p.pairs as i32 * 5_000;
    for &w in &p.windows {
        match w {
            4 => score += 50_000,
            3 => score += 2_000,
            _ => {}
        }
    }
    score
}

/// Probes of every nearby cell, for the player to move and (optionally) the opponent.
struct NodeScan {
    lm: LineMasks,
    player: Cell,
    cells: MoveList,
    own: [Probe; MAX_CELLS],
    opp: [Probe; MAX_CELLS],
    /// `quick_move_score` of the player to move.
    quick: [i32; MAX_CELLS],
}

impl NodeScan {
    fn new(board: &Board, player: Cell, with_opponent: bool) -> Self {
        let lm = LineMasks::new(board);
        let cells = lm.nearby_moves(NEARBY_RADIUS);
        let mut own = [Probe::default(); MAX_CELLS];
        let mut opp = [Probe::default(); MAX_CELLS];
        let mut quick = [0; MAX_CELLS];
        for (i, (x, y)) in cells.iter().enumerate() {
            let around = around_all(&lm, x, y, player);
            own[i] = probe(&around, false);
            if with_opponent {
                opp[i] = probe(&swap_all(&around), false);
            }
            quick[i] = quick_move_score(board, &around, x, y, player);
        }
        NodeScan {
            lm,
            player,
            cells,
            own,
            opp,
            quick,
        }
    }

    #[inline]
    fn probe_of(&self, i: usize, player: Cell) -> &Probe {
        if player == self.player {
            &self.own[i]
        } else {
            &self.opp[i]
        }
    }

    #[inline]
    fn valid(&self, i: usize, player: Cell) -> bool {
        let (x, y) = self.cells.get(i);
        is_valid(&self.lm, x, y, player, self.probe_of(i, player))
    }

    /// Cells where the probe of `of` satisfies `pred` and `keep` holds, in scan order.
    fn collect(
        &self,
        of: Cell,
        pred: impl Fn(&Probe) -> bool,
        keep: impl Fn(usize) -> bool,
    ) -> Vec<(usize, usize)> {
        (0..self.cells.len())
            .filter(|&i| pred(self.probe_of(i, of)) && keep(i))
            .map(|i| self.cells.get(i))
            .collect()
    }

    /// Cells where `player` makes a legal move whose probe satisfies `pred`.
    fn collect_legal(&self, player: Cell, pred: impl Fn(&Probe) -> bool) -> Vec<(usize, usize)> {
        self.collect(player, pred, |i| self.valid(i, player))
    }

    /// Captures of the player to move that remove a stone the opponent needs
    /// for one of its fives: after the capture, at least one of the cells
    /// that completed a five for the opponent no longer does (issue #51).
    /// Appended to `moves` in scan order, skipping moves already there.
    /// Capturing moves are always legal.
    fn push_line_breaking_captures(&self, board: &Board, moves: &mut Vec<(usize, usize)>) {
        let opponent = self.player.opponent();
        let fives: Vec<(usize, usize)> = (0..self.cells.len())
            .filter(|&i| self.opp[i].line as usize >= WIN_LINE)
            .map(|i| self.cells.get(i))
            .collect();
        if fives.is_empty() {
            return;
        }
        for i in 0..self.cells.len() {
            if self.own[i].pairs == 0 {
                continue;
            }
            let (x, y) = self.cells.get(i);
            if moves.contains(&(x, y)) {
                continue;
            }
            let captured = captured_stones(board, x, y, self.player);
            if fives.iter().any(|&(fx, fy)| {
                (fx, fy) != (x, y) && !still_five(&self.lm, fx, fy, opponent, &captured)
            }) {
                moves.push((x, y));
            }
        }
    }

    /// The `n` legal moves of the player to move with the best tactical score
    /// among the cells selected by `select` (stable: ties keep scan order).
    fn top_by_tactical_score(
        &self,
        board: &Board,
        n: usize,
        select: impl Fn(usize) -> bool,
    ) -> Vec<(usize, usize)> {
        let mut scored: Vec<(i32, u16)> = Vec::with_capacity(self.cells.len());
        for i in 0..self.cells.len() {
            if select(i) {
                let score = tactical_score(self.quick[i], board, self.player, &self.own[i]);
                scored.push((score, i as u16));
            }
        }
        scored.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
        scored
            .into_iter()
            .map(|(_, i)| i as usize)
            .filter(|&i| self.valid(i, self.player))
            .take(n)
            .map(|i| self.cells.get(i))
            .collect()
    }
}

/// Generate candidate moves sorted by tactical score.
#[cfg(test)]
pub fn get_candidate_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let scan = NodeScan::new(board, player, false);
    scan.top_by_tactical_score(board, MAX_CANDIDATES, |_| true)
}

/// Get priority moves (winning, blocking, threatening). All moves are valid.
pub fn get_priority_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    get_priority_moves_with_width(board, player, MAX_CANDIDATES)
}

/// `get_priority_moves` keeping at most `width` quiet candidates when the
/// position has no forcing move.
pub fn get_priority_moves_with_width(
    board: &mut Board,
    player: Cell,
    width: usize,
) -> Vec<(usize, usize)> {
    let opponent = player.opponent();

    // The opponent just completed a (breakable) five: only a capture that
    // breaks it avoids losing, so search those first and only.
    let breaking = find_five_breaking_moves(board, player);
    if !breaking.is_empty() {
        return breaking;
    }

    let scan = NodeScan::new(board, player, true);

    // Fives and 5th pairs (always legal). Only those that win at once form
    // the exclusive set: a five the opponent can break by a capture, or
    // answer with a 5th pair, is only a forcing move (issue #50).
    let fives = scan.collect(player, |p| p.is_win(board, player), |_| true);
    let (winning, fives): (Vec<_>, Vec<_>) = fives
        .into_iter()
        .partition(|&(x, y)| wins_at_once(board, x, y, player));
    if !winning.is_empty() {
        return winning;
    }

    // Defend against the opponent's fives and 5th pairs: occupy the cell
    // (if legal for the side to move) or capture a stone of the line
    // (issue #51). The side to move's own (non-winning) fives stay candidates.
    let mut blocking = scan.collect(
        opponent,
        |p| p.is_win(board, opponent),
        |i| scan.valid(i, player),
    );
    scan.push_line_breaking_captures(board, &mut blocking);
    if !blocking.is_empty() {
        for m in fives {
            if !blocking.contains(&m) {
                blocking.push(m);
            }
        }
        return blocking;
    }

    // Own 4-threats (fives included), then the opponent's 4-threats that the
    // opponent may play (legal for them) and the side to move may occupy.
    let threats4 = scan.collect_legal(player, |p| p.max_window() >= 4);
    let defense4 = scan.collect(
        opponent,
        |p| p.max_window() >= 4,
        |i| scan.valid(i, opponent) && scan.valid(i, player),
    );
    if !threats4.is_empty() || !defense4.is_empty() {
        let mut combined = threats4;
        for m in defense4 {
            if !combined.contains(&m) {
                combined.push(m);
            }
        }
        return combined;
    }

    // Own 3-threats (legality is checked after ranking, which keeps the same
    // order as filtering first: the sort is stable).
    if (0..scan.cells.len()).any(|i| scan.own[i].max_window() >= 3) {
        let threats3 =
            scan.top_by_tactical_score(board, MAX_THREE_THREATS, |i| scan.own[i].max_window() >= 3);
        if !threats3.is_empty() {
            return threats3;
        }
    }

    scan.top_by_tactical_score(board, width, |_| true)
}

/// Whether `player` playing (x, y) wins at once, as the search sees it
/// (`check_victory_fast` after the move): a 5th pair, or a five the opponent
/// can neither break by a capture nor answer with a 5th pair. Only called on
/// the rare cells that make a five or a 5th pair.
fn wins_at_once(board: &mut Board, x: usize, y: usize, player: Cell) -> bool {
    let undo = board.make_move(x, y, player);
    let win = check_victory_fast(board) == Victory::Win(player);
    board.undo_move(&undo);
    win
}

/// Opponent stones `player` would capture by playing (x, y) (at most 8 pairs).
fn captured_stones(board: &Board, x: usize, y: usize, player: Cell) -> Captured {
    let mut out = Captured::EMPTY;
    let mask = board.capture_mask(x, y, player);
    for (bit, &(dx, dy)) in SIGNED_DIRECTIONS.iter().enumerate() {
        if mask & (1 << bit) != 0 {
            for k in 1..=2 {
                out.push((x as i32 + k * dx) as usize, (y as i32 + k * dy) as usize);
            }
        }
    }
    out
}

/// Whether `player` playing the empty cell (x, y) still makes a five once
/// the `removed` stones are gone.
fn still_five(lm: &LineMasks, x: usize, y: usize, player: Cell, removed: &Captured) -> bool {
    DIRECTIONS.iter().enumerate().any(|(d, &(dx, dy))| {
        let mut a = lm.around(x, y, d, player);
        for (sx, sy) in removed.iter() {
            let (ox, oy) = (sx as i32 - x as i32, sy as i32 - y as i32);
            let k = if dx != 0 { ox * dx } else { oy * dy };
            if (ox, oy) == (k * dx, k * dy) && k.abs() <= lines::C as i32 {
                a.own &= !(1 << (lines::C as i32 + k));
            }
        }
        lines::line_after_move(&a, (false, false), true).0 as usize >= WIN_LINE
    })
}

/// Captures that break the five the opponent just completed (endgame capture
/// rule), or win by reaching 5 pairs. Empty when the last move made no five,
/// so the common case costs only a few line reads.
fn find_five_breaking_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let opponent = player.opponent();
    let Some((lx, ly)) = board.last_move else {
        return Vec::new();
    };
    if board.cells[ly][lx] != opponent || !last_move_in_five(board) {
        return Vec::new();
    }
    let mut result = Vec::new();
    for (x, y) in board.nearby_moves(NEARBY_RADIUS as i32).iter() {
        if board.capture_mask(x, y, player) == 0 {
            continue;
        }
        let undo = board.make_move(x, y, player);
        let broken = board.captures(player) >= 5 || !has_five_around(board, lx, ly, opponent);
        board.undo_move(&undo);
        // Capturing moves are always legal (exempt from the double-three rule).
        if broken {
            result.push((x, y));
        }
    }
    result
}

#[cfg(test)]
pub fn find_winning_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let scan = NodeScan::new(board, player, false);
    scan.collect_legal(player, |p| p.is_win(board, player))
}

#[cfg(test)]
pub fn find_threat_moves(
    board: &mut Board,
    player: Cell,
    target_length: i32,
) -> Vec<(usize, usize)> {
    let scan = NodeScan::new(board, player, false);
    scan.collect_legal(player, |p| p.max_window() >= target_length)
}

/// Get only tactical moves (captures and 4-threats) for quiescence search,
/// best first. All nearby cells are scanned.
pub fn get_tactical_moves(board: &mut Board, player: Cell) -> Vec<(usize, usize)> {
    let lm = LineMasks::new(board);
    let mut tactical: Vec<((usize, usize), i32)> = Vec::new();

    for (x, y) in lm.nearby_moves(NEARBY_RADIUS).iter() {
        let around = around_all(&lm, x, y, player);
        let mut p = probe(&around, false);
        if p.pairs > 0 {
            // The score of a capture also depends on windows below 3.
            p = probe(&around, true);
        }
        let max_line = p.max_window();
        if (p.pairs > 0 || max_line >= 4) && is_valid(&lm, x, y, player, &p) {
            let score = if p.is_win(board, player) {
                1_000_000
            } else {
                2 * p.pairs as i32 * 10_000 + max_line * 1_000
            };
            tactical.push(((x, y), score));
        }
    }

    tactical.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    tactical.into_iter().map(|(pos, _)| pos).collect()
}

#[cfg(test)]
mod tests {
    use super::super::move_gen_reference as reference;
    use super::*;
    use crate::rules::{is_valid_move, is_valid_move_reference, Victory};
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    /// Random positions reached by legal play, biased towards captures and
    /// long lines so that every branch of `get_priority_moves` is hit.
    fn random_positions(seed: u64, games: usize, plies: usize) -> Vec<Board> {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut out = Vec::new();
        for _ in 0..games {
            let mut b = Board::new();
            for _ in 0..plies {
                if crate::rules::check_victory(&b) != Victory::None {
                    break;
                }
                let player = b.turn;
                let radius = if rng.gen_bool(0.7) { 1 } else { 2 };
                let legal: Vec<(usize, usize)> = b
                    .find_nearby_moves(radius)
                    .into_iter()
                    .filter(|&(x, y)| is_valid_move_reference(&b, x, y, player))
                    .collect();
                if legal.is_empty() {
                    break;
                }
                let (x, y) = legal[rng.gen_range(0..legal.len())];
                b.make_move(x, y, player);
                out.push(b.clone());
            }
        }
        out
    }

    /// A narrower width only truncates the quiet candidate list; forcing
    /// move lists are unchanged.
    #[test]
    fn width_only_truncates_quiet_candidates() {
        for mut b in random_positions(4, 10, 40) {
            let player = b.turn;
            let full = get_priority_moves(&mut b, player);
            let narrow = get_priority_moves_with_width(&mut b, player, DEEP_CANDIDATES);
            assert!(
                narrow == full || (narrow.len() == DEEP_CANDIDATES && full.starts_with(&narrow)),
                "{narrow:?} vs {full:?}"
            );
        }
    }

    #[test]
    fn nearby_moves_matches_old_order() {
        for b in random_positions(1, 5, 40) {
            let mut old = Vec::new();
            let mut seen = [[false; BOARD_SIZE]; BOARD_SIZE];
            for y in 0..BOARD_SIZE {
                for x in 0..BOARD_SIZE {
                    if b.cells[y][x] == Cell::Empty {
                        continue;
                    }
                    for dy in -2..=2i32 {
                        for dx in -2..=2i32 {
                            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                            if Board::in_bounds(nx, ny) {
                                let (ux, uy) = (nx as usize, ny as usize);
                                if b.cells[uy][ux] == Cell::Empty && !seen[uy][ux] {
                                    seen[uy][ux] = true;
                                    old.push((ux, uy));
                                }
                            }
                        }
                    }
                }
            }
            assert_eq!(b.find_nearby_moves(2), old);
        }
    }

    #[test]
    fn is_valid_move_matches_clone_based_reference() {
        let mut checked = 0;
        let mut forbidden = 0;
        for b in random_positions(2, 30, 80) {
            for y in 0..BOARD_SIZE {
                for x in 0..BOARD_SIZE {
                    for player in [Cell::Black, Cell::White] {
                        let new = is_valid_move(&b, x, y, player);
                        assert_eq!(new, is_valid_move_reference(&b, x, y, player));
                        checked += 1;
                        forbidden += usize::from(!new && b.cells[y][x] == Cell::Empty);
                    }
                }
            }
        }
        assert!(checked > 100_000);
        assert!(
            forbidden > 20,
            "too few double-threes exercised ({forbidden})"
        );
    }

    /// Issue #38: a five that is also a double-three is legal for both
    /// generators, as a winning move for Black and a blocking move for White.
    #[test]
    fn five_with_double_three_matches_reference() {
        let mut b = Board::new();
        for (x, y) in [(4, 9), (5, 9), (6, 9), (7, 9), (8, 9)] {
            b.cells[y][x] = if x == 4 { Cell::White } else { Cell::Black };
        }
        for (x, y) in [(9, 7), (9, 8), (7, 7), (8, 8)] {
            b.cells[y][x] = Cell::Black;
        }
        b.recompute_hash();
        for player in [Cell::Black, Cell::White] {
            let moves = get_priority_moves(&mut b, player);
            assert_eq!(moves, vec![(9, 9)], "{player:?}");
            assert_eq!(moves, reference::get_priority_moves(&mut b, player));
            assert_eq!(
                get_tactical_moves(&mut b, player),
                reference::get_tactical_moves(&mut b, player)
            );
        }
    }

    #[test]
    fn move_gen_matches_reference_on_random_positions() {
        let positions = random_positions(3, 40, 70);
        let mut branch_hits = [0usize; 3];
        for mut b in positions {
            let before = b.cells;
            for player in [Cell::Black, Cell::White] {
                let new = get_priority_moves(&mut b, player);
                let old = reference::get_priority_moves(&mut b, player);
                assert_eq!(new, old, "get_priority_moves differs for {player:?}");
                assert_eq!(
                    get_tactical_moves(&mut b, player),
                    reference::get_tactical_moves(&mut b, player)
                );
                assert_eq!(
                    get_candidate_moves(&mut b, player),
                    reference::get_candidate_moves(&mut b, player)
                );
                assert_eq!(
                    find_winning_moves(&mut b, player),
                    reference::find_winning_moves(&mut b, player)
                );
                for t in 3..=4 {
                    let threats = find_threat_moves(&mut b, player, t);
                    assert_eq!(threats, reference::find_threat_moves(&mut b, player, t));
                    branch_hits[t as usize - 3] += usize::from(!threats.is_empty());
                }
                branch_hits[2] += usize::from(!find_winning_moves(&mut b, player).is_empty());
            }
            assert!(
                b.cells == before,
                "move generation must not modify the board"
            );
        }
        assert!(
            branch_hits.iter().all(|&h| h > 10),
            "random positions too tame: {branch_hits:?}"
        );
    }

    /// Issues #50 / #51 on random positions: fives that do not win at once
    /// and captures that break an opponent's five, same moves as the oracle.
    #[test]
    fn non_winning_fives_and_capture_blocks_match_reference() {
        let (mut non_winning_fives, mut capture_blocks) = (0, 0);
        for mut b in random_positions(5, 150, 90) {
            for player in [Cell::Black, Cell::White] {
                let new = get_priority_moves(&mut b, player);
                assert_eq!(new, reference::get_priority_moves(&mut b, player));
                if find_five_breaking_moves(&mut b, player).is_empty() {
                    let fives = find_winning_moves(&mut b, player);
                    non_winning_fives += usize::from(!fives.is_empty() && new != fives);
                    let threats = find_winning_moves(&mut b, player.opponent());
                    capture_blocks += usize::from(new.iter().any(|&(x, y)| {
                        b.capture_mask(x, y, player) != 0
                            && !threats.contains(&(x, y))
                            && !fives.contains(&(x, y))
                            && !threats.is_empty()
                    }));
                }
            }
        }
        eprintln!("{non_winning_fives} non-winning fives, {capture_blocks} capture blocks");
        assert!(
            non_winning_fives > 10 && capture_blocks > 10,
            "too few cases: {non_winning_fives} non-winning fives, {capture_blocks} capture blocks"
        );
    }
}
