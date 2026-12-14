/// Sanitize a string for use in file/directory names.
/// Replaces characters that are invalid or problematic in filesystem paths with underscores,
/// strips control characters, and trims trailing whitespace/periods.
pub fn sanitize(s: &str) -> String {
    let result: String = s
        .chars()
        .filter_map(|c| {
            // Strip control characters entirely
            if (c as u32) < 0x20 {
                return None;
            }
            // Avoid invalid chars and simplify the filename
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                Some('_')
            } else {
                Some(c)
            }
        })
        .collect();
    // Trim trailing whitespace and periods (problematic on some filesystems)
    let result = result.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    if result.is_empty() {
        return "_".into();
    }
    result.to_string()
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn no_special_chars() {
        assert_eq!(sanitize("normal string"), "normal string");
    }

    #[test]
    fn slashes() {
        assert_eq!(sanitize("path/to/file"), "path_to_file");
        assert_eq!(sanitize("path\\to\\file"), "path_to_file");
    }

    #[test]
    fn colon() {
        assert_eq!(sanitize("title: subtitle"), "title_ subtitle");
    }

    #[test]
    fn all_special_chars() {
        let input = "/:*?\"<>|";
        let expected = "________";
        assert_eq!(sanitize(input), expected);
    }

    #[test]
    fn mixed_content() {
        assert_eq!(sanitize("Artist / Band: Vol. 1"), "Artist _ Band_ Vol. 1");
    }

    #[test]
    fn empty_string() {
        // Empty string becomes "_"
        assert_eq!(sanitize(""), "_");
    }

    #[test]
    fn control_chars_stripped() {
        assert_eq!(sanitize("foo\x00bar"), "foobar");
        assert_eq!(sanitize("hello\x1bworld"), "helloworld");
    }

    #[test]
    fn trailing_whitespace_and_periods_trimmed() {
        assert_eq!(sanitize("title   "), "title");
        assert_eq!(sanitize("album..."), "album");
        assert_eq!(sanitize("artist.  "), "artist");
    }

    #[test]
    fn all_special_becomes_underscore() {
        // All invalid chars replaced with _, not empty
        let result = sanitize("///");
        assert!(!result.is_empty());
    }

    #[test]
    fn unicode() {
        assert_eq!(sanitize("Artisté – Album™"), "Artisté – Album™");
    }

    #[test]
    fn leading_trailing_special_chars() {
        let result = sanitize("/path/");
        assert!(result.starts_with('_'));
        assert!(result.ends_with('_'));
    }

    #[test]
    fn consecutive_special_chars() {
        assert_eq!(sanitize("a//b"), "a__b");
    }

    #[test]
    fn only_special_chars() {
        assert_eq!(sanitize("///"), "___");
    }

    #[test]
    fn dot_and_whitespace_only_names_become_underscore() {
        assert_eq!(sanitize("."), "_");
        assert_eq!(sanitize(".."), "_");
        assert_eq!(sanitize("..."), "_");
        assert_eq!(sanitize("   "), "_");
    }
}
