//! Unit tests for `src/ui/style.rs`, loaded there as its `tests` module.

use super::*;

#[test]
fn test_format_sizes() {
    assert_eq!(format_size(500), "500 B");
    assert_eq!(format_size(2048), "2.00 KB");
    assert_eq!(format_size(5 * 1024 * 1024), "5.00 MB");
    assert_eq!(format_size(10 * 1024 * 1024 * 1024), "10.00 GB");
}

#[test]
fn test_format_age() {
    let days = |n: u64| Duration::from_secs(n * 86_400);
    assert_eq!(format_age(days(1)), "1 day");
    assert_eq!(format_age(days(59)), "59 days");
    assert_eq!(format_age(days(60)), "2 months");
    assert_eq!(format_age(days(200)), "6 months");
    assert_eq!(format_age(days(729)), "24 months");
    assert_eq!(format_age(days(730)), "2 years");
}

#[test]
fn test_text_a_terminal_would_obey_is_written_out() {
    assert_eq!(safe("a\u{1b}[2K\r\nb\tc"), "a\\u{1b}[2K\\r\\nb\\tc");
    // C1 codes: one character that some terminals read as "ESC ["
    assert_eq!(safe("a\u{9b}2K\u{7f}"), "a\\u{9b}2K\\u{7f}");
    assert_eq!(safe("photo\u{202e}gnp.exe"), "photo\\u{202e}gnp.exe");
    assert_eq!(safe("a\u{200b}b\u{2066}"), "a\\u{200b}b\\u{2066}");
}

/// Names people really use stay as they are, emoji joined by U+200D included.
#[test]
fn test_ordinary_names_are_shown_untouched() {
    for name in [
        "Año 2024 (copia).pdf",
        "日本語.txt",
        "👨\u{200d}👩\u{200d}👧.png",
        "a\\nb \"c\"",
        "مرحبا",
    ] {
        assert_eq!(safe(name), name);
    }
}
