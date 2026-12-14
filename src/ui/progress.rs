use owo_colors::OwoColorize;
use std::io::Write;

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

pub fn print_progress(current_sector: i32, start_sector: i32, total_sectors: u32, status: &str) {
    if total_sectors == 0 {
        return;
    }
    let done = (i64::from(current_sector) - i64::from(start_sector) + 1)
        .clamp(0, i64::from(total_sectors)) as u64;
    let total = u64::from(total_sectors);
    let pct = done * 100 / total;
    let filled = ((done * BAR_WIDTH as u64 / total) as usize).min(BAR_WIDTH);
    let bar = format!(
        "{}{}",
        "█".green().to_string().repeat(filled),
        "░".dimmed().to_string().repeat(BAR_WIDTH - filled)
    );
    let spin = spin_chars();
    let spinner = spin[current_sector.rem_euclid(spin.len() as i32) as usize];

    print!(
        "\r  {}{} {} [{}]",
        spinner,
        status,
        bar,
        format!("{}%", pct).cyan()
    );
    let _ = std::io::stdout().flush();
}

pub fn print_warning(message: &str) {
    println!("\r  Issues with track: {}", message.yellow());
}

pub fn print_success() {
    print!("\r");
    crate::status_dot!("\r\x1b[Done!");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_bar_at_start() {
        print_progress(0, 0, 1, " ");
    }

    #[test]
    fn progress_bar_at_end() {
        // Previously panicked when done (6) > total_sectors (5) due to `33 - filled` underflow.
        print_progress(5, 0, 5, " ");
        print_progress(4, 0, 5, " ");
    }

    #[test]
    fn progress_bar_handles_zero_and_negative_and_large_sectors() {
        print_progress(0, 0, 0, " ");
        print_progress(-5, 0, 10, " ");
        print_progress(i32::MAX, 0, u32::MAX, " ");
    }
}
