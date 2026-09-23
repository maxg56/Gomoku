//! Background AI search, so the egui UI thread never blocks on `get_best_move`.
//!
//! A search takes ownership of a `MinimaxAI` (moved into a worker thread) and
//! hands it back together with the result through an `mpsc` channel.
//!
//! Stale results (game reset / mode change / board changed while searching)
//! are detected with a generation counter: every search is tagged with the
//! generation current at spawn time, and `invalidate()` bumps the counter.
//! The AI instance is always handed back, even for stale results, so no
//! (large) transposition table is ever re-allocated in normal operation.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use crate::ai::MinimaxAI;
use crate::board::Board;

/// Which AI instance of the app a search is using.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AiSlot {
    /// Human vs AI opponent
    Main,
    /// AI vs AI, black side
    Black,
    /// AI vs AI, white side
    White,
    /// Hotseat move suggestion
    Suggestion,
}

/// Result of a finished search.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SearchResult {
    pub mv: (usize, usize),
    pub elapsed_ms: u64,
    pub depth: i32,
    pub nodes: u64,
    /// Score of the last completed iteration, from the mover's point of view.
    pub score: i32,
}

/// Event produced by `AiWorker::poll`.
pub enum AiEvent {
    /// The search completed: the AI is handed back. `result` is `None` if the
    /// search was stale (invalidated after it was started).
    Finished {
        slot: AiSlot,
        ai: Box<MinimaxAI>,
        generation: u64,
        result: Option<SearchResult>,
    },
    /// The worker thread died (panic or spawn failure): the AI instance is
    /// lost and must be recreated by the caller.
    Lost { slot: AiSlot },
}

type Payload = (Box<MinimaxAI>, SearchResult);

struct PendingSearch {
    slot: AiSlot,
    generation: u64,
    start: Instant,
    rx: Receiver<Payload>,
}

#[derive(Default)]
pub struct AiWorker {
    generation: u64,
    pending: Vec<PendingSearch>,
}

impl AiWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Mark every running search as stale. Their AIs will still be returned
    /// by `poll`, but without a result.
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Start a search on a background thread for the given board.
    pub fn spawn(&mut self, slot: AiSlot, mut ai: Box<MinimaxAI>, board: Board) {
        let (tx, rx) = mpsc::channel::<Payload>();
        let spawned = thread::Builder::new()
            .name(format!("gomoku-ai-{:?}", slot))
            .spawn(move || {
                let start = Instant::now();
                let mv = ai.get_best_move(&board);
                let result = SearchResult {
                    mv,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                    depth: ai.reached_depth,
                    nodes: ai.last_nodes,
                    score: ai.last_score,
                };
                // The receiver may be gone (app closed): ignore the error.
                let _ = tx.send((ai, result));
            });
        // On spawn failure the closure (and thus `tx`) is dropped, so the
        // pending entry reports `Lost` on the next poll: no special case.
        drop(spawned);
        self.pending.push(PendingSearch {
            slot,
            generation: self.generation,
            start: Instant::now(),
            rx,
        });
    }

    /// Collect finished searches without blocking.
    pub fn poll(&mut self) -> Vec<AiEvent> {
        let mut events = Vec::new();
        let generation = self.generation;
        self.pending.retain(|p| match p.rx.try_recv() {
            Ok((ai, result)) => {
                events.push(AiEvent::Finished {
                    slot: p.slot,
                    ai,
                    generation: p.generation,
                    result: (p.generation == generation).then_some(result),
                });
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                events.push(AiEvent::Lost { slot: p.slot });
                false
            }
        });
        events
    }

    /// Any search still running (current or stale).
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// A non-stale search is running for this slot.
    pub fn is_searching(&self, slot: AiSlot) -> bool {
        self.pending
            .iter()
            .any(|p| p.slot == slot && p.generation == self.generation)
    }

    /// A non-stale search for an actual AI move (not a suggestion) is running.
    pub fn is_thinking(&self) -> bool {
        self.pending
            .iter()
            .any(|p| p.slot != AiSlot::Suggestion && p.generation == self.generation)
    }

    /// Slot and elapsed time of the current (non-stale) search, if any.
    /// AI moves take precedence over suggestions.
    pub fn current_search(&self) -> Option<(AiSlot, Duration)> {
        let mut current = self
            .pending
            .iter()
            .filter(|p| p.generation == self.generation);
        let first = current.clone().find(|p| p.slot != AiSlot::Suggestion);
        first
            .or_else(|| current.next())
            .map(|p| (p.slot, p.start.elapsed()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Cell;

    fn test_board() -> Board {
        let mut board = Board::new();
        board.make_move(9, 9, Cell::Black);
        board.make_move(10, 10, Cell::White);
        board
    }

    fn wait_events(worker: &mut AiWorker) -> Vec<AiEvent> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let events = worker.poll();
            if !events.is_empty() {
                return events;
            }
            assert!(Instant::now() < deadline, "search never finished");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn current_search_returns_result_and_ai() {
        let mut worker = AiWorker::new();
        worker.spawn(AiSlot::Main, Box::new(MinimaxAI::new(2, 50)), test_board());
        assert!(worker.has_pending());
        assert!(worker.is_thinking());
        assert!(worker.is_searching(AiSlot::Main));
        assert_eq!(worker.current_search().map(|c| c.0), Some(AiSlot::Main));

        let events = wait_events(&mut worker);
        assert_eq!(events.len(), 1);
        match &events[0] {
            AiEvent::Finished {
                slot,
                result,
                generation,
                ..
            } => {
                assert_eq!(*slot, AiSlot::Main);
                assert_eq!(*generation, worker.generation());
                let r = result.expect("current search must yield a result");
                assert!(r.mv.0 < 19 && r.mv.1 < 19);
            }
            AiEvent::Lost { .. } => panic!("search thread lost"),
        }
        assert!(!worker.has_pending());
        assert!(!worker.is_thinking());
        assert!(worker.current_search().is_none());
    }

    #[test]
    fn invalidated_search_is_stale_but_returns_ai() {
        let mut worker = AiWorker::new();
        worker.spawn(AiSlot::Black, Box::new(MinimaxAI::new(2, 50)), test_board());
        worker.invalidate();

        // Stale search is still pending (AI not back yet) but not "thinking".
        assert!(worker.has_pending());
        assert!(!worker.is_thinking());
        assert!(!worker.is_searching(AiSlot::Black));
        assert!(worker.current_search().is_none());

        let events = wait_events(&mut worker);
        match &events[0] {
            AiEvent::Finished { slot, result, .. } => {
                assert_eq!(*slot, AiSlot::Black);
                assert!(result.is_none(), "stale result must be discarded");
            }
            AiEvent::Lost { .. } => panic!("search thread lost"),
        }
        assert!(!worker.has_pending());
    }

    #[test]
    fn suggestion_is_not_thinking_and_ai_move_has_precedence() {
        let mut worker = AiWorker::new();
        worker.spawn(
            AiSlot::Suggestion,
            Box::new(MinimaxAI::new(2, 50)),
            test_board(),
        );
        assert!(!worker.is_thinking());
        assert!(worker.is_searching(AiSlot::Suggestion));
        assert_eq!(
            worker.current_search().map(|c| c.0),
            Some(AiSlot::Suggestion)
        );

        worker.spawn(AiSlot::White, Box::new(MinimaxAI::new(2, 50)), test_board());
        assert!(worker.is_thinking());
        assert_eq!(worker.current_search().map(|c| c.0), Some(AiSlot::White));

        let mut finished = 0;
        while worker.has_pending() {
            finished += wait_events(&mut worker).len();
        }
        assert_eq!(finished, 2);
    }
}
