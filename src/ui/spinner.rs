use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use owo_colors::OwoColorize;

const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const TICK: Duration = Duration::from_millis(80);

/// Runs `f` while animating an inline spinner on TTY stdout, clearing the line when done.
pub fn with_spinner<T>(label: &str, f: impl FnOnce() -> T) -> T {
    if !io::stdout().is_terminal() {
        return f();
    }

    let running = Arc::new(AtomicBool::new(true));
    let flag = Arc::clone(&running);
    let text = label.to_string();

    let handle = thread::spawn(move || {
        let mut idx = 0usize;
        while flag.load(Ordering::Relaxed) {
            print!("\r\x1b[2K{} {}", FRAMES[idx % FRAMES.len()].cyan().bold(), text.dimmed());
            let _ = io::stdout().flush();
            idx = idx.wrapping_add(1);
            thread::sleep(TICK);
        }
    });

    let result = f();
    running.store(false, Ordering::Relaxed);
    let _ = handle.join();
    print!("\r\x1b[2K");
    let _ = io::stdout().flush();
    result
}
