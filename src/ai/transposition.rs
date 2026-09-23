//! Fixed-size transposition table indexed directly by Zobrist hash.
//!
//! Each slot is a 24-byte entry; the table holds TT_SIZE = 1 M slots (≈ 24 MB).
//! The table is allocated lazily on the first search (`new_search`), so an
//! AI instance that never searches costs nothing (issue #15).
//!
//! Collision detection uses a secondary Zobrist hash (`verify`).
//! Entries are NOT cleared between moves: reuse across moves and across
//! iterative-deepening depths is a net win. A generation counter, bumped at
//! every search, lets new entries replace stale ones first.
//!
//! Win / loss scores (`WIN_SCORE - ply from the root`) are stored as a
//! distance from the node and converted back to the probing node's ply
//! (issue #53): the same entry is read at other plies, in other iterations
//! and in later searches, whose roots differ.

use super::minimax::WIN_THRESHOLD;

const TT_SIZE: usize = 1 << 20; // 1 M slots ≈ 24 MB
const TT_MASK: usize = TT_SIZE - 1;

/// Generation is stored on 6 bits (the low 2 bits of `flags` hold the node type).
const GEN_MASK: u8 = 0x3F;

/// Bound type stored in a TTEntry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeType {
    Exact,
    LowerBound,
    UpperBound,
}

impl NodeType {
    fn to_bits(self) -> u8 {
        match self {
            NodeType::Exact => 0,
            NodeType::LowerBound => 1,
            NodeType::UpperBound => 2,
        }
    }
}

/// 24-byte transposition table entry (no padding on 64-bit targets).
#[derive(Clone, Copy)]
struct TTEntry {
    hash: u64,   // primary Zobrist key (used to detect index collisions)
    verify: u64, // secondary Zobrist key (double-checks correctness)
    value: i32,
    depth: i8,  // -1 = empty slot
    flags: u8,  // bits 0-1: node type (0=Exact 1=Lower 2=Upper), bits 2-7: generation
    best_x: u8, // 255 = no best move stored
    best_y: u8,
}

const EMPTY_ENTRY: TTEntry = TTEntry {
    hash: 0,
    verify: 0,
    value: 0,
    depth: -1,
    flags: 0,
    best_x: 255,
    best_y: 255,
};

/// Root-relative score → node-relative score for storage. A win `ply_win`
/// plies below the root, seen from a node at `ply`, is stored as a win
/// `ply_win - ply` plies below that node. Shifting a bound by the same amount
/// keeps it a valid bound, so every node type is converted alike.
#[inline]
fn value_to_tt(value: i32, ply: i32) -> i32 {
    if value >= WIN_THRESHOLD {
        value.saturating_add(ply)
    } else if value <= -WIN_THRESHOLD {
        value.saturating_sub(ply)
    } else {
        value
    }
}

/// Inverse of `value_to_tt` for a node at `ply`.
#[inline]
fn value_from_tt(value: i32, ply: i32) -> i32 {
    if value >= WIN_THRESHOLD {
        value.saturating_sub(ply)
    } else if value <= -WIN_THRESHOLD {
        value.saturating_add(ply)
    } else {
        value
    }
}

impl TTEntry {
    #[inline]
    fn matches(&self, hash: u64, hash2: u64) -> bool {
        self.depth >= 0 && self.hash == hash && self.verify == hash2
    }

    #[inline]
    fn node_type(&self) -> u8 {
        self.flags & 0b11
    }

    #[inline]
    fn generation(&self) -> u8 {
        self.flags >> 2
    }
}

pub struct TranspositionTable {
    /// Empty until the first `new_search` (lazy allocation, issue #15).
    table: Vec<TTEntry>,
    generation: u8,
    pub hits: u64,
}

impl TranspositionTable {
    /// Creates an empty table. No memory is allocated until `new_search`.
    pub fn new() -> Self {
        TranspositionTable {
            table: Vec::new(),
            generation: 0,
            hits: 0,
        }
    }

    /// Prepare for a new root search: allocate on first use, bump the
    /// generation (so this search's entries win replacement over older
    /// ones) and reset statistics. Entries themselves survive.
    pub fn new_search(&mut self) {
        if self.table.is_empty() {
            self.table = vec![EMPTY_ENTRY; TT_SIZE];
        }
        self.generation = (self.generation + 1) & GEN_MASK;
        self.hits = 0;
    }

    #[inline]
    fn slot(&self, hash: u64) -> Option<&TTEntry> {
        self.table.get(hash as usize & TT_MASK)
    }

    /// Value usable at a node at `ply` from the root, searched to `depth`
    /// with the window `(alpha, beta)`.
    pub fn lookup(
        &mut self,
        hash: u64,
        hash2: u64,
        depth: i32,
        alpha: i32,
        beta: i32,
        ply: i32,
    ) -> Option<i32> {
        let e = self.slot(hash)?;
        if !e.matches(hash, hash2) || (e.depth as i32) < depth {
            return None;
        }
        let value = value_from_tt(e.value, ply);
        let usable = match e.node_type() {
            0 => true,
            1 => value >= beta,
            2 => value <= alpha,
            _ => false,
        };
        if usable {
            self.hits += 1;
            Some(value)
        } else {
            None
        }
    }

    /// Store the result of a node at `ply` from the root (`value` is
    /// root-relative, as the search returns it).
    #[allow(clippy::too_many_arguments)]
    pub fn store(
        &mut self,
        hash: u64,
        hash2: u64,
        depth: i32,
        value: i32,
        node_type: NodeType,
        best_move: Option<(usize, usize)>,
        ply: i32,
    ) {
        if self.table.is_empty() {
            return;
        }
        let generation = self.generation;
        let idx = hash as usize & TT_MASK;
        let e = &self.table[idx];
        // Replacement policy:
        // - same position: keep a deeper entry, replace otherwise;
        // - other position: replace empty / stale-generation / shallower-or-equal
        //   entries; a deeper entry from the current search is kept.
        let keep = if e.matches(hash, hash2) {
            (e.depth as i32) > depth
        } else {
            e.depth >= 0 && e.generation() == generation && (e.depth as i32) > depth
        };
        if keep {
            return;
        }
        let (bx, by) = best_move.map_or((255u8, 255u8), |(x, y)| (x as u8, y as u8));
        self.table[idx] = TTEntry {
            hash,
            verify: hash2,
            value: value_to_tt(value, ply),
            depth: depth.clamp(0, i8::MAX as i32) as i8,
            flags: node_type.to_bits() | (generation << 2),
            best_x: bx,
            best_y: by,
        };
    }

    pub fn get_best_move(&self, hash: u64, hash2: u64) -> Option<(usize, usize)> {
        let e = self.slot(hash)?;
        if e.matches(hash, hash2) && e.best_x != 255 {
            Some((e.best_x as usize, e.best_y as usize))
        } else {
            None
        }
    }

    /// Whether the backing storage has been allocated.
    #[cfg(test)]
    pub fn is_allocated(&self) -> bool {
        !self.table.is_empty()
    }

    /// Number of occupied slots with exactly the given remaining depth.
    #[cfg(test)]
    pub fn count_depth(&self, depth: i32) -> usize {
        self.table
            .iter()
            .filter(|e| e.depth >= 0 && e.depth as i32 == depth)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_is_24_bytes() {
        assert_eq!(std::mem::size_of::<TTEntry>(), 24);
    }

    #[test]
    fn new_does_not_allocate() {
        let tt = TranspositionTable::new();
        assert!(!tt.is_allocated());
    }

    #[test]
    fn lookup_and_store_before_allocation_are_noops() {
        let mut tt = TranspositionTable::new();
        tt.store(1, 2, 3, 42, NodeType::Exact, Some((1, 1)), 0);
        assert_eq!(tt.lookup(1, 2, 3, i32::MIN, i32::MAX, 0), None);
        assert_eq!(tt.get_best_move(1, 2), None);
    }

    #[test]
    fn store_then_lookup_roundtrip() {
        let mut tt = TranspositionTable::new();
        tt.new_search();
        tt.store(12345, 678, 4, 99, NodeType::Exact, Some((3, 7)), 0);
        assert_eq!(tt.lookup(12345, 678, 4, i32::MIN, i32::MAX, 0), Some(99));
        assert_eq!(tt.lookup(12345, 678, 5, i32::MIN, i32::MAX, 0), None);
        assert_eq!(tt.lookup(12345, 679, 4, i32::MIN, i32::MAX, 0), None);
        assert_eq!(tt.get_best_move(12345, 678), Some((3, 7)));
    }

    #[test]
    fn stale_generation_is_replaced_by_shallower_entry() {
        let mut tt = TranspositionTable::new();
        tt.new_search();
        tt.store(5, 1, 8, 10, NodeType::Exact, None, 0);
        // Same search: a shallower entry for another position colliding on
        // the same slot does not evict the deeper one.
        let colliding = 5 + TT_SIZE as u64;
        tt.store(colliding, 2, 2, 20, NodeType::Exact, None, 0);
        assert_eq!(tt.lookup(5, 1, 8, i32::MIN, i32::MAX, 0), Some(10));
        // Next search: the old deep entry is stale and gets replaced.
        tt.new_search();
        tt.store(colliding, 2, 2, 20, NodeType::Exact, None, 0);
        assert_eq!(tt.lookup(colliding, 2, 2, i32::MIN, i32::MAX, 0), Some(20));
        assert_eq!(tt.lookup(5, 1, 8, i32::MIN, i32::MAX, 0), None);
    }

    /// Issue #53: a win stored at one ply is read back at another ply as the
    /// same distance from the node, not from the root.
    #[test]
    fn win_scores_are_node_relative() {
        use crate::ai::minimax::WIN_SCORE;
        let mut tt = TranspositionTable::new();
        tt.new_search();
        // Node at ply 3, win at ply 5 of that search (2 plies below the node).
        tt.store(7, 7, 4, WIN_SCORE - 5, NodeType::Exact, None, 3);
        // Same position reached at ply 1 or ply 6: still 2 plies below it.
        assert_eq!(
            tt.lookup(7, 7, 4, i32::MIN, i32::MAX, 1),
            Some(WIN_SCORE - 3)
        );
        assert_eq!(
            tt.lookup(7, 7, 2, i32::MIN, i32::MAX, 6),
            Some(WIN_SCORE - 8)
        );
        // Losses mirror wins.
        tt.store(9, 9, 4, -(WIN_SCORE - 4), NodeType::Exact, None, 1);
        assert_eq!(
            tt.lookup(9, 9, 4, i32::MIN, i32::MAX, 5),
            Some(-(WIN_SCORE - 8))
        );
        // Ordinary scores are unchanged.
        tt.store(11, 11, 4, 1_234_567, NodeType::Exact, None, 3);
        assert_eq!(tt.lookup(11, 11, 4, i32::MIN, i32::MAX, 8), Some(1_234_567));
    }

    /// Issue #53: bounds are converted before being compared with the window.
    #[test]
    fn win_bounds_are_converted_before_the_window_test() {
        use crate::ai::minimax::WIN_SCORE;
        let mut tt = TranspositionTable::new();
        tt.new_search();
        // Lower bound "win within 4 plies" stored at ply 2 (root value WIN - 6).
        tt.store(13, 13, 5, WIN_SCORE - 6, NodeType::LowerBound, None, 2);
        // Read at ply 4: at least WIN - 8, which does not reach beta = WIN - 7.
        assert_eq!(tt.lookup(13, 13, 5, 0, WIN_SCORE - 7, 4), None);
        assert_eq!(
            tt.lookup(13, 13, 5, 0, WIN_SCORE - 8, 4),
            Some(WIN_SCORE - 8)
        );
    }
}
