use std::collections::HashMap;

/// Transposition table entry
#[derive(Clone)]
pub struct TTEntry {
    pub depth: i32,
    pub value: i32,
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

    pub fn lookup(&mut self, hash: u64, depth: i32) -> Option<i32> {
        if let Some(entry) = self.table.get(&hash) {
            if entry.depth >= depth {
                self.hits += 1;
                return Some(entry.value);
            }
        }
        None
    }

    pub fn store(&mut self, hash: u64, depth: i32, value: i32) {
        self.table.insert(hash, TTEntry { depth, value });
    }
}
