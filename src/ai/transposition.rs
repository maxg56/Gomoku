use std::collections::HashMap;

/// Bound type of a transposition table entry produced by alpha-beta pruning.
///
/// Alpha-beta does not always yield the exact minimax value:
/// - **Exact**      — the full window was searched; the stored value is the true minimax value.
/// - **LowerBound** — a beta cut-off occurred; the real value is ≥ stored value.
/// - **UpperBound** — no child improved alpha; the real value is ≤ stored value.
#[derive(Clone, PartialEq)]
pub enum NodeType {
    Exact,
    LowerBound,
    UpperBound,
}

#[derive(Clone)]
pub struct TTEntry {
    pub depth: i32,
    pub value: i32,
    pub node_type: NodeType,
    /// Best move found during the search that produced this entry.
    /// Used for move ordering at the next visit, independent of score validity.
    pub best_move: Option<(usize, usize)>,
    /// Second independent Zobrist hash stored at insertion time.
    /// Checked on lookup to detect hash collisions silently caused by two
    /// different positions sharing the same primary 64-bit key.
    pub verify: u64,
}

pub struct TranspositionTable {
    table: HashMap<u64, TTEntry>,
    pub hits: u64,
}

impl TranspositionTable {
    pub fn new() -> Self {
        TranspositionTable {
            table: HashMap::new(),
            hits: 0,
        }
    }

    pub fn clear(&mut self) {
        self.table.clear();
        self.hits = 0;
    }

    /// Look up a position. Returns a usable score only when the bound type
    /// is compatible with the current (alpha, beta) window.
    /// `hash2` is the secondary Zobrist hash used to detect collisions.
    pub fn lookup(&mut self, hash: u64, hash2: u64, depth: i32, alpha: i32, beta: i32) -> Option<i32> {
        if let Some(entry) = self.table.get(&hash) {
            // Collision guard: reject entries stored for a different position.
            if entry.verify != hash2 {
                return None;
            }
            if entry.depth >= depth {
                match entry.node_type {
                    NodeType::Exact => {
                        self.hits += 1;
                        return Some(entry.value);
                    }
                    NodeType::LowerBound => {
                        if entry.value >= beta {
                            self.hits += 1;
                            return Some(entry.value);
                        }
                    }
                    NodeType::UpperBound => {
                        if entry.value <= alpha {
                            self.hits += 1;
                            return Some(entry.value);
                        }
                    }
                }
            }
        }
        None
    }

    /// Store a result. Only replaces an existing entry when the new depth is
    /// at least as deep (deeper searches are more reliable).
    /// `hash2` is stored as a collision-detection tag.
    pub fn store(&mut self, hash: u64, hash2: u64, depth: i32, value: i32, node_type: NodeType, best_move: Option<(usize, usize)>) {
        if let Some(existing) = self.table.get(&hash) {
            // If the stored entry belongs to the same position and is deeper, keep it.
            if existing.verify == hash2 && existing.depth > depth {
                return;
            }
        }
        self.table.insert(hash, TTEntry { depth, value, node_type, best_move, verify: hash2 });
    }

    /// Return the best move stored for this position, if any.
    /// Usable for move ordering even when the score cannot be used for pruning.
    /// `hash2` guards against returning a move from a colliding position.
    pub fn get_best_move(&self, hash: u64, hash2: u64) -> Option<(usize, usize)> {
        self.table.get(&hash)
            .filter(|e| e.verify == hash2)
            .and_then(|e| e.best_move)
    }
}
