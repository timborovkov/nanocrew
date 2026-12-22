use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::container::singleton;

/// Tracks which nanos are working, so a nano only ever does one thing at a time.
#[derive(Clone, Default)]
pub struct Turns {
    busy: Arc<Mutex<HashSet<u64>>>,
}

/// Marks a nano as busy until dropped.
pub struct Turn {
    turns: Turns,
    nano_id: u64,
}

impl Turns {
    pub fn begin(&self, nano_id: u64) -> laravel::Result<Turn> {
        let started = self.with_busy(|busy| busy.insert(nano_id));

        if !started {
            return Err(laravel::abort_with(409, "This nano is already working on something."));
        }

        Ok(Turn {
            turns: self.clone(),
            nano_id,
        })
    }

    pub fn is_busy(&self, nano_id: u64) -> bool {
        self.with_busy(|busy| busy.contains(&nano_id))
    }

    fn with_busy<T>(&self, action: impl FnOnce(&mut HashSet<u64>) -> T) -> T {
        action(&mut self.busy.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turns.with_busy(|busy| busy.remove(&self.nano_id));
    }
}

#[singleton]
async fn turns() -> laravel::Result<Turns> {
    Ok(Turns::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nano_is_busy_until_its_turn_ends() {
        let turns = Turns::default();
        let turn = turns.begin(1).expect("first turn");

        assert!(turns.begin(1).is_err());
        assert!(turns.begin(2).is_ok());

        drop(turn);

        assert!(!turns.is_busy(1));
    }
}
