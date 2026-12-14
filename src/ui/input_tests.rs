use crate::ui::input;
use std::io::Cursor;

#[test]
fn choose_index_mapping_is_1_based() {
    let mut reader = Cursor::new(b"1\n");
    let mut writer = Vec::new();
    let options = vec![
        "first".to_string(),
        "second".to_string(),
        "third".to_string(),
    ];
    let selected = input::choose_from(&mut reader, &mut writer, "Pick", options).unwrap();
    assert_eq!(selected, "first");
}

#[test]
fn choose_zero_does_not_panic_and_reprompts() {
    let mut reader = Cursor::new(b"0\n99\nabc\n2\n");
    let mut writer = Vec::new();
    let options = vec!["a".to_string(), "b".to_string()];
    let selected = input::choose_from(&mut reader, &mut writer, "Pick", options).unwrap();
    assert_eq!(selected, "b");
}

#[test]
fn choose_eof_returns_error_instead_of_looping() {
    let mut reader = Cursor::new(b"0\n");
    let mut writer = Vec::new();
    let options = vec!["a".to_string(), "b".to_string()];
    assert!(input::choose_from(&mut reader, &mut writer, "Pick", options).is_err());
}

#[test]
fn choose_empty_options_returns_error() {
    let mut reader = Cursor::new(b"1\n");
    let mut writer = Vec::new();
    let options: Vec<String> = vec![];
    assert!(input::choose_from(&mut reader, &mut writer, "Pick", options).is_err());
}

#[test]
fn confirm_parses_yes_and_no_and_errors_on_eof() {
    let mut writer = Vec::new();
    assert!(input::confirm_from(&mut Cursor::new(b"y\n"), &mut writer, "Ok?").unwrap());
    assert!(input::confirm_from(&mut Cursor::new(b"YES\n"), &mut writer, "Ok?").unwrap());
    assert!(!input::confirm_from(&mut Cursor::new(b"n\n"), &mut writer, "Ok?").unwrap());
    assert!(!input::confirm_from(&mut Cursor::new(b"\n"), &mut writer, "Ok?").unwrap());
    assert!(input::confirm_from(&mut Cursor::new(b""), &mut writer, "Ok?").is_err());
}

#[test]
fn confirm_signature_accepts_str() {
    // Verify the function accepts &str and returns Result<bool>.
    let _ = |p: &str| -> anyhow::Result<bool> { input::confirm(p) };
}
