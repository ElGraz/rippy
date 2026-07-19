use crate::ui::progress;

#[test]
fn spin_chars_has_four_elements() {
    assert_eq!(progress::spin_chars().len(), 4);
}

#[test]
fn spin_chars_contains_expected_symbols() {
    let chars = progress::spin_chars();
    assert_eq!(chars[0], '◜');
    assert_eq!(chars[1], '◝');
    assert_eq!(chars[2], '◞');
    assert_eq!(chars[3], '◟');
}
