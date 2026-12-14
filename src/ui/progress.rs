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

pub(crate) fn format_progress(
    current_sector: i32,
    start_sector: i32,
    total_sectors: u32,
    status: &str,
) -> Option<String> {
    if total_sectors == 0 {
        return None;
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

    Some(format!(
        "\r  {}{} {} [{}]",
        spinner,
        status,
        bar,
        format!("{}%", pct).cyan()
    ))
}

pub fn print_progress(current_sector: i32, start_sector: i32, total_sectors: u32, status: &str) {
    if let Some(line) = format_progress(current_sector, start_sector, total_sectors, status) {
        print!("{}", line);
        let _ = std::io::stdout().flush();
    }
}

pub fn print_warning(message: &str) {
    println!("\r  Issues with track: {}", message.yellow());
}

pub fn print_success() {
    print!("\r\x1b[2K");
    crate::status_dot!("Done!");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_bar_returns_none_for_zero_total_sectors() {
        assert!(format_progress(0, 0, 0, " ").is_none());
    }

    #[test]
    fn progress_bar_at_start_midpoint_and_end() {
        let start = format_progress(0, 0, 100, " ").unwrap();
        assert!(start.contains("1%"));
        assert!(start.contains('░'));

        let mid = format_progress(49, 0, 100, "🔧").unwrap();
        assert!(mid.contains("50%"));
        assert!(mid.contains("🔧"));
        assert!(mid.contains('█'));
        assert!(mid.contains('░'));

        let end = format_progress(4, 0, 5, " ").unwrap();
        assert!(end.contains("100%"));
        assert_eq!(end.matches('█').count(), BAR_WIDTH);
        assert_eq!(end.matches('░').count(), 0);
    }

    #[test]
    fn progress_bar_clamps_overshoot_negative_and_large_sectors() {
        let overshoot = format_progress(10, 0, 5, " ").unwrap();
        assert!(overshoot.contains("100%"));
        assert_eq!(overshoot.matches('█').count(), BAR_WIDTH);
        assert_eq!(overshoot.matches('░').count(), 0);

        let negative = format_progress(-5, 0, 10, " ").unwrap();
        assert!(negative.contains("0%"));
        assert_eq!(negative.matches('█').count(), 0);
        assert_eq!(negative.matches('░').count(), BAR_WIDTH);

        let large = format_progress(i32::MAX, 0, u32::MAX, " ").unwrap();
        assert!(large.contains("50%"));
    }
}
