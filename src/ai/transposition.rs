//! Fixed-size transposition table indexed directly by Zobrist hash.
//!
//! Each slot is a 24-byte entry; the table holds TT_SIZE = 4 M slots (≈ 96 MB).
//! Collision detection uses a secondary Zobrist hash (`verify`).
//! Entries are NOT cleared between moves — old entries are silently rejected
//! by the hash check, and reuse across iterative-deepening depths is a net win.

const TT_SIZE: usize = 1 << 22; // 4 M slots
const TT_MASK: usize = TT_SIZE - 1;

/// Bound type stored in a TTEntry.
pub enum NodeType {
    Exact,
    LowerBound,
    UpperBound,
}

/// 24-byte transposition table entry (no padding on 64-bit targets).
#[derive(Clone, Copy)]
struct TTEntry {
    hash: u64,   // primary Zobrist key (used to detect index collisions)
    verify: u64, // secondary Zobrist key (double-checks correctness)
    value: i32,
    depth: i8,     // -1 = empty slot
    node_type: u8, // 0=Exact  1=LowerBound  2=UpperBound
    best_x: u8,    // 255 = no best move stored
    best_y: u8,
}

pub struct TranspositionTable {
    table: Vec<TTEntry>,
    pub hits: u64,
}

impl TranspositionTable {
    pub fn new() -> Self {
        TranspositionTable {
            table: vec![
                TTEntry {
                    hash: 0,
                    verify: 0,
                    value: 0,
                    depth: -1,
                    node_type: 0,
                    best_x: 255,
                    best_y: 255
                };
                TT_SIZE
            ],
            hits: 0,
        }
    }

    /// Reset statistics only — entries survive across moves for TT reuse.
    pub fn clear(&mut self) {
        self.hits = 0;
    }

    pub fn lookup(
        &mut self,
        hash: u64,
        hash2: u64,
        depth: i32,
        alpha: i32,
        beta: i32,
    ) -> Option<i32> {
        let e = &self.table[hash as usize & TT_MASK];
        if e.hash != hash || e.verify != hash2 || (e.depth as i32) < depth {
            return None;
        }
        match e.node_type {
            0 => {
                self.hits += 1;
                Some(e.value)
            }
            1 if e.value >= beta => {
                self.hits += 1;
                Some(e.value)
            }
            2 if e.value <= alpha => {
                self.hits += 1;
                Some(e.value)
            }
            _ => None,
        }
    }

    pub fn store(
        &mut self,
        hash: u64,
        hash2: u64,
        depth: i32,
        value: i32,
        node_type: NodeType,
        best_move: Option<(usize, usize)>,
    ) {
        let idx = hash as usize & TT_MASK;
        let e = &self.table[idx];
        // Keep a deeper entry for the exact same position; replace everything else.
        if e.hash == hash && e.verify == hash2 && (e.depth as i32) > depth {
            return;
        }
        let (bx, by) = best_move.map_or((255u8, 255u8), |(x, y)| (x as u8, y as u8));
        self.table[idx] = TTEntry {
            hash,
            verify: hash2,
            value,
            depth: depth as i8,
            node_type: match node_type {
                NodeType::Exact => 0,
                NodeType::LowerBound => 1,
                NodeType::UpperBound => 2,
            },
            best_x: bx,
            best_y: by,
        };
    }

    pub fn get_best_move(&self, hash: u64, hash2: u64) -> Option<(usize, usize)> {
        let e = &self.table[hash as usize & TT_MASK];
        if e.hash == hash && e.verify == hash2 && e.best_x != 255 {
            Some((e.best_x as usize, e.best_y as usize))
        } else {
            None
        }
    }
}
