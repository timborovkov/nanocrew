//! Counts what reading something takes. Tests hold that to a limit, because how long it takes depends on
//! how busy a machine is.

/// Say that something took this many steps. Every place that may go on for long says so where it does the
/// work, whether or not it asked first.
#[cfg_attr(not(test), expect(clippy::missing_const_for_fn, reason = "it counts in tests"))]
pub fn took(_steps: usize) {
    #[cfg(test)]
    STEPS.set(STEPS.get() + _steps);
}

#[cfg(test)]
thread_local! {
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Do something, and count its steps.
#[cfg(test)]
pub fn steps_of<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let before = STEPS.get();
    let done = work();

    (done, STEPS.get() - before)
}
