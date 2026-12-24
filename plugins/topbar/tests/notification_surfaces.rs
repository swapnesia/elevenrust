//! Regression for the broken bell shown in preview.1; never queries real notifications.
#[test]
fn both_taskbar_orientations_use_the_vector_bell() {
    let paint = include_str!("../src/paint.rs");
    assert!(!paint.contains(r#""\\u{EA8F}""#), "literal text in the symbol font draws squares");
    assert_eq!(paint.matches("notif::bell(").count(), 2);
}

#[test]
fn the_notification_center_offers_real_recovery_actions() {
    let panel = include_str!("../src/fly/notecenter.rs");
    let listener = include_str!("../src/notif.rs");
    assert!(panel.contains("NoteRequest") && panel.contains("NoteNative"));
    assert!(panel.contains("ms-settings:privacy-notifications"));
    assert!(listener.contains("RequestAccessAsync()"));
}
