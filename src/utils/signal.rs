use std::sync::atomic::{AtomicBool, Ordering};

/// Shared flag indicating whether Ctrl+C was pressed.
/// Use `is_interrupted()` to check during long-running operations.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Sets the interrupt flag when Ctrl+C is received.
fn handle_interrupt() {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

/// Registers a signal handler that sets the interrupt flag on Ctrl+C.
/// This should be called early in `main()` before starting any long-running operations.
pub fn init_handler() {
    ctrlc::set_handler(move || {
        handle_interrupt();
    })
    .expect("Error setting Ctrl+C handler");
}

/// Returns whether the user pressed Ctrl+C.
#[must_use]
pub fn is_interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

/// Clears the interrupt flag (e.g. when the user declines to abort).
pub fn reset() {
    INTERRUPTED.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_flag_can_be_set_and_reset() {
        reset();
        assert!(!is_interrupted());
        handle_interrupt();
        assert!(is_interrupted());
        reset();
        assert!(!is_interrupted());
    }
}
