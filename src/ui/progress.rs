use owo_colors::OwoColorize;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub fn spin_chars() -> &'static [char] {
    &['◜', '◝', '◞', '◟']
}

pub fn print_track_header(
    track_num: u32,
    total_tracks: u32,
    title: &str,
    output_path: &std::path::Path,
) {
    println!(
        "  {} {} -> {}",
        format!("[{}/{}]", track_num, total_tracks).bold().cyan(),
        title.bold(),
        output_path.display()
    );
}

const BAR_WIDTH: usize = 33;
const TICK_INTERVAL: Duration = Duration::from_millis(80);
const GLYPH_HOLD_MS: u64 = 750;
const SECTORS_PER_SECOND_1X: f64 = 75.0;
const PARTIAL_BLOCKS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];

/// Renders a `BAR_WIDTH`-column progress bar using eighth-block sub-character
/// resolution (`▏▎▍▌▋▊▉█`) for smooth horizontal movement.
pub(crate) fn render_bar(done: u64, total: u64) -> String {
    let max_eighths = (BAR_WIDTH as u64) * 8;
    let total_eighths = done
        .saturating_mul(max_eighths)
        .checked_div(total)
        .map_or(0, |v| v.min(max_eighths) as usize);
    let full = total_eighths / 8;
    let rem = total_eighths % 8;
    let empty = BAR_WIDTH - full - usize::from(rem > 0);

    let mut bar = String::new();
    if full > 0 {
        bar.push_str(&"█".repeat(full).green().to_string());
    }
    if rem > 0 {
        bar.push_str(&PARTIAL_BLOCKS[rem].to_string().green().to_string());
    }
    if empty > 0 {
        bar.push_str(&"░".repeat(empty).dimmed().to_string());
    }
    bar
}

/// Formats rip speed (`Nx` relative to 1× CDDA = 75 sectors/sec) and ETA (`M:SS`).
pub(crate) fn format_speed_and_eta(done: u64, total: u64, elapsed: Duration) -> String {
    let secs = elapsed.as_secs_f64();
    if done == 0 || secs < 0.05 {
        return String::new();
    }
    let sectors_per_sec = done as f64 / secs;
    if sectors_per_sec <= 0.0 {
        return String::new();
    }
    let speed_x = sectors_per_sec / SECTORS_PER_SECOND_1X;
    let remaining = total.saturating_sub(done);
    let eta_secs = (remaining as f64 / sectors_per_sec).ceil() as u64;
    format!(
        "  {}  {}",
        format!("{:>5.1}x", speed_x).dimmed(),
        format!("ETA {:02}:{:02}", eta_secs / 60, eta_secs % 60).dimmed()
    )
}

pub(crate) fn format_progress(
    current_sector: i32,
    start_sector: i32,
    total_sectors: u32,
    status: &str,
    tick: usize,
    elapsed: Duration,
) -> Option<String> {
    if total_sectors == 0 {
        return None;
    }
    let done = (i64::from(current_sector) - i64::from(start_sector) + 1)
        .clamp(0, i64::from(total_sectors)) as u64;
    let total = u64::from(total_sectors);
    let pct = done * 100 / total;
    let bar = render_bar(done, total);
    let spin = spin_chars();
    let spinner = spin[tick % spin.len()];
    let speed_eta = format_speed_and_eta(done, total, elapsed);

    Some(format!(
        "\r  {} {} {} [{}]{}\x1b[K",
        spinner,
        status,
        bar,
        format!("{:>3}%", pct).cyan(),
        speed_eta
    ))
}

/// Lock-free progress state shared between the ripping thread, `read_cb`, and the UI thread.
pub struct ProgressShared {
    start_sector: i32,
    total_sectors: u32,
    started_at: Instant,
    current_sector: AtomicI32,
    glyph_code: AtomicU8,
    glyph_set_ms: AtomicU64,
    paused: AtomicBool,
    finished: AtomicBool,
    render_lock: Mutex<()>,
}

impl ProgressShared {
    /// Monotonically advances the displayed sector (clamped to the track range),
    /// so `read_cb` overlap/retry re-reads never make the bar move backwards.
    pub fn advance_sector(&self, sector: i32) {
        if self.total_sectors == 0 {
            return;
        }
        let end_sector = self
            .start_sector
            .saturating_add(i32::try_from(self.total_sectors - 1).unwrap_or(i32::MAX));
        let clamped = sector.clamp(self.start_sector, end_sector);
        self.current_sector.fetch_max(clamped, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn current_sector(&self) -> i32 {
        self.current_sector.load(Ordering::Relaxed)
    }

    /// Records a noteworthy paranoia status code (1-based) so the UI thread
    /// displays its glyph immediately even while `cdio_paranoia_read` is blocked.
    pub fn set_glyph_code(&self, code: u8) {
        let now_ms = self.started_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
        self.glyph_set_ms.store(now_ms, Ordering::Relaxed);
        self.glyph_code.store(code, Ordering::Release);
    }

    fn active_glyph(&self, lookup: fn(u8) -> &'static str) -> &'static str {
        let code = self.glyph_code.load(Ordering::Acquire);
        if code != 0 {
            let now_ms = self.started_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
            let set_ms = self.glyph_set_ms.load(Ordering::Relaxed);
            if now_ms.saturating_sub(set_ms) < GLYPH_HOLD_MS {
                return lookup(code);
            }
        }
        lookup(0)
    }
}

/// Background progress bar renderer that ticks on a steady timer (~12.5 FPS),
/// keeping the spinner and live paranoia glyphs smooth even while `cdio_paranoia_read`
/// blocks on drive I/O or scratch retries.
pub struct ProgressBar {
    shared: Arc<ProgressShared>,
    handle: Option<JoinHandle<()>>,
}

impl ProgressBar {
    pub fn start(
        start_sector: i32,
        total_sectors: u32,
        glyph_lookup: fn(u8) -> &'static str,
    ) -> Self {
        Self::start_with_tty(
            start_sector,
            total_sectors,
            glyph_lookup,
            std::io::stdout().is_terminal(),
        )
    }

    fn start_with_tty(
        start_sector: i32,
        total_sectors: u32,
        glyph_lookup: fn(u8) -> &'static str,
        is_tty: bool,
    ) -> Self {
        let shared = Arc::new(ProgressShared {
            start_sector,
            total_sectors,
            started_at: Instant::now(),
            current_sector: AtomicI32::new(start_sector.saturating_sub(1)),
            glyph_code: AtomicU8::new(0),
            glyph_set_ms: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            render_lock: Mutex::new(()),
        });

        let handle = if is_tty {
            let thread_shared = Arc::clone(&shared);
            Some(thread::spawn(move || {
                let mut tick: usize = 0;
                while !thread_shared.finished.load(Ordering::Acquire) {
                    {
                        let _guard = thread_shared.render_lock.lock();
                        if !thread_shared.paused.load(Ordering::Acquire)
                            && !thread_shared.finished.load(Ordering::Acquire)
                        {
                            let sector = thread_shared.current_sector.load(Ordering::Relaxed);
                            let glyph = thread_shared.active_glyph(glyph_lookup);
                            let elapsed = thread_shared.started_at.elapsed();
                            if let Some(line) = format_progress(
                                sector,
                                thread_shared.start_sector,
                                thread_shared.total_sectors,
                                glyph,
                                tick,
                                elapsed,
                            ) {
                                print!("{}", line);
                                let _ = std::io::stdout().flush();
                            }
                            tick = tick.wrapping_add(1);
                        }
                    }
                    thread::sleep(TICK_INTERVAL);
                }
            }))
        } else {
            None
        };

        Self { shared, handle }
    }

    pub fn shared(&self) -> Arc<ProgressShared> {
        Arc::clone(&self.shared)
    }

    pub fn set_sector(&self, sector: i32) {
        self.shared.advance_sector(sector);
    }

    /// Pauses or resumes background rendering. When pausing, acquires the render
    /// lock and clears the current line so interactive prompts (e.g. Ctrl+C) never
    /// race with the progress bar.
    pub fn set_paused(&self, paused: bool) {
        let _guard = self.shared.render_lock.lock();
        self.shared.paused.store(paused, Ordering::Release);
        if paused && self.handle.is_some() {
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        }
    }

    pub fn finish(mut self) {
        self.stop_thread();
    }

    fn stop_thread(&mut self) {
        self.shared.finished.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        }
    }
}

impl Drop for ProgressBar {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

pub fn print_warning(message: &str) {
    println!("\r\x1b[2K  Issues with track: {}", message.yellow());
}

pub fn print_success() {
    print!("\r\x1b[2K");
    crate::status_dot!("Done!");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_ansi(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for nc in chars.by_ref() {
                    if nc.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn progress_bar_returns_none_for_zero_total_sectors() {
        assert!(format_progress(0, 0, 0, " ", 0, Duration::from_secs(1)).is_none());
    }

    #[test]
    fn render_bar_always_has_exact_visual_width() {
        for done in 0..=100 {
            let bar = strip_ansi(&render_bar(done, 100));
            assert_eq!(
                bar.chars().count(),
                BAR_WIDTH,
                "bar width mismatch at done={done}: {bar:?}"
            );
        }
    }

    #[test]
    fn render_bar_uses_subcharacter_blocks_for_smooth_steps() {
        let bar = strip_ansi(&render_bar(1, 100));
        // 1% of 33*8 = 2.64 eighths -> 2 eighths -> '▎'
        assert!(
            bar.chars().any(|c| PARTIAL_BLOCKS[1..].contains(&c)),
            "expected partial eighth-block in {bar:?}"
        );
    }

    #[test]
    fn progress_bar_at_start_midpoint_and_end() {
        let start = format_progress(0, 0, 100, " ", 0, Duration::from_secs(1)).unwrap();
        assert!(start.contains("1%"));
        assert!(start.contains('◜'));

        let mid = format_progress(49, 0, 100, "🔧", 1, Duration::from_secs(2)).unwrap();
        assert!(mid.starts_with("\r  ") && mid.ends_with("\x1b[K"));
        assert!(mid.contains("50%"));
        assert!(mid.contains('◝'));
        assert!(mid.contains("🔧"));
        assert!(mid.contains("ETA 00:02"));

        let end = format_progress(4, 0, 5, " ", 2, Duration::from_secs(1)).unwrap();
        assert!(end.contains("100%"));
        assert!(end.contains('◞'));
        assert_eq!(end.matches('█').count(), BAR_WIDTH);
        assert_eq!(end.matches('░').count(), 0);
    }

    #[test]
    fn progress_bar_clamps_overshoot_negative_and_large_sectors() {
        let overshoot = format_progress(10, 0, 5, " ", 3, Duration::from_secs(1)).unwrap();
        assert!(overshoot.contains("100%"));
        assert_eq!(overshoot.matches('█').count(), BAR_WIDTH);
        assert_eq!(overshoot.matches('░').count(), 0);

        let negative = format_progress(-5, 0, 10, " ", 0, Duration::from_secs(1)).unwrap();
        assert!(negative.contains("0%"));
        assert_eq!(negative.matches('█').count(), 0);
        assert_eq!(negative.matches('░').count(), BAR_WIDTH);

        let large = format_progress(i32::MAX, 0, u32::MAX, " ", 0, Duration::from_secs(10)).unwrap();
        assert!(large.contains("50%"));
    }

    #[test]
    fn format_speed_and_eta_computes_cdda_multiplier_and_eta() {
        // 750 sectors in 1.0s = 10.0x CDDA; 750 remaining = 1s ETA
        let s = strip_ansi(&format_speed_and_eta(750, 1500, Duration::from_secs(1)));
        assert!(s.contains("10.0x"), "unexpected speed string: {s}");
        assert!(s.contains("ETA 00:01"), "unexpected ETA string: {s}");

        // Too early or zero done omits speed/ETA
        assert!(format_speed_and_eta(0, 1000, Duration::from_secs(1)).is_empty());
        assert!(format_speed_and_eta(10, 1000, Duration::from_millis(10)).is_empty());
    }

    #[test]
    fn advance_sector_is_monotonic_and_clamped() {
        fn lookup(_: u8) -> &'static str {
            "💿"
        }
        let bar = ProgressBar::start(100, 50, lookup); // valid range: 100..=149
        let shared = bar.shared();

        shared.advance_sector(50); // below start -> clamps to 100
        assert_eq!(shared.current_sector.load(Ordering::Relaxed), 100);

        shared.advance_sector(125);
        assert_eq!(shared.current_sector.load(Ordering::Relaxed), 125);

        shared.advance_sector(110); // overlap re-read behind -> must not move backwards
        assert_eq!(shared.current_sector.load(Ordering::Relaxed), 125);

        shared.advance_sector(999); // past end -> clamps to 149
        assert_eq!(shared.current_sector.load(Ordering::Relaxed), 149);

        bar.finish();
    }

    #[test]
    fn progress_bar_thread_starts_updates_pauses_and_finishes_cleanly() {
        fn lookup(code: u8) -> &'static str {
            if code == 1 { "🔧" } else { "💿" }
        }
        let bar = ProgressBar::start(0, 100, lookup);
        let shared = bar.shared();
        assert_eq!(shared.active_glyph(lookup), "💿");
        shared.set_glyph_code(1);
        assert_eq!(shared.active_glyph(lookup), "🔧");
        bar.set_sector(50);
        bar.set_paused(true);
        bar.set_paused(false);
        bar.finish();
    }

    #[test]
    fn progress_bar_skips_thread_when_not_tty_and_updates_shared_state() {
        fn lookup(code: u8) -> &'static str {
            if code == 1 { "🔧" } else { "💿" }
        }
        let bar = ProgressBar::start_with_tty(10, 50, lookup, false);
        assert!(bar.handle.is_none());
        let shared = bar.shared();
        bar.set_sector(25);
        assert_eq!(shared.current_sector(), 25);
        shared.set_glyph_code(1);
        assert_eq!(shared.active_glyph(lookup), "🔧");
        bar.set_paused(true);
        bar.set_paused(false);
        bar.finish();
    }

    #[test]
    fn progress_bar_spawns_and_stops_thread_when_tty() {
        fn lookup(_: u8) -> &'static str {
            "💿"
        }
        let mut bar = ProgressBar::start_with_tty(0, 100, lookup, true);
        assert!(bar.handle.is_some());
        bar.set_sector(42);
        bar.stop_thread();
        assert!(bar.handle.is_none());
        assert!(bar.shared.finished.load(Ordering::Acquire));
    }

    #[test]
    fn spin_chars_has_four_elements() {
        assert_eq!(spin_chars().len(), 4);
    }

    #[test]
    fn spin_chars_contains_expected_symbols() {
        let chars = spin_chars();
        assert_eq!(chars[0], '◜');
        assert_eq!(chars[1], '◝');
        assert_eq!(chars[2], '◞');
        assert_eq!(chars[3], '◟');
    }
}
