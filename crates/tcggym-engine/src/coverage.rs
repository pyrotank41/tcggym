//! Opt-in coverage of card effects, for the private suite: which effect of which card ran. It is off by default (one
//! flag read at each site), never part of a state, a save, a hash or a replay, and only counts what already happened.
//! A triggered or activated effect counts when it starts resolving (its conditions held, a cost was agreed); a continuous
//! effect counts when its conditions held while the engine worked out the active effects.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static FIRED: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

/// Turn counting on or off for this thread.
pub fn set_enabled(on: bool) {
    ON.with(|o| o.set(on));
}

/// The counts so far, keyed `CARD-ID effect <n> <trigger>` or `CARD-ID continuous <n>`; the counts are cleared.
pub fn take() -> BTreeMap<String, u64> {
    FIRED.with(|f| std::mem::take(&mut *f.borrow_mut()))
}

pub(crate) fn record(card: &str, kind: &str, index: usize, what: &str) {
    if ON.with(|o| o.get()) {
        FIRED.with(|f| *f.borrow_mut().entry(format!("{card} {kind} {index} {what}")).or_insert(0) += 1);
    }
}
