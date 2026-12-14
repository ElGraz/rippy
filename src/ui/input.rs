use anyhow::{Result, anyhow};
use owo_colors::OwoColorize;
use std::io::{self, BufRead, Write};

/// Core prompt helper reading from an arbitrary `BufRead` and writing to `Write`.
/// Returns an error on EOF so callers do not spin in an infinite loop.
pub(crate) fn read_line_from<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    prompt: &str,
) -> Result<String> {
    write!(writer, "  {}", prompt.bold())?;
    writer.flush()?;

    let mut input = String::new();
    let bytes_read = reader.read_line(&mut input)?;
    if bytes_read == 0 {
        return Err(anyhow!("Unexpected end of input."));
    }
    Ok(input.trim().to_lowercase())
}

pub(crate) fn confirm_from<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    prompt: &str,
) -> Result<bool> {
    let input = read_line_from(reader, writer, &format!("{0} [y/N] ", prompt))?;
    Ok(matches!(input.as_str(), "y" | "yes"))
}

/// Prompt the user for a yes/no confirmation.
///
/// Accepts "y" or "yes" for true; everything else (including empty) is false.
#[must_use]
pub fn confirm(prompt: &str) -> Result<bool> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();
    confirm_from(&mut reader, &mut stdout, prompt)
}

pub(crate) fn choose_from<T, R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    prompt: &str,
    mut options: Vec<T>,
) -> Result<T> {
    if options.is_empty() {
        return Err(anyhow!("Cannot choose from an empty list of options."));
    }

    loop {
        let input = read_line_from(reader, writer, &format!("{0} [1-{1}] ", prompt, options.len()))?;

        if let Some(zero_based) = input.parse::<usize>().ok().and_then(|idx| idx.checked_sub(1))
            && zero_based < options.len()
        {
            return Ok(options.remove(zero_based));
        }
    }
}

/// Prompt the user to select from numbered options, then return the chosen option.
///
/// Keeps asking until the user enters a valid index in `[1..=options.len()]`.
#[must_use]
pub fn choose<T>(prompt: &str, options: Vec<T>) -> Result<T> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout();
    choose_from(&mut reader, &mut stdout, prompt, options)
}
