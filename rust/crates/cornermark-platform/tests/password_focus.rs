//! Windows has no secure-input flag, so the keyboard hook asks what has the focus (UI Automation's
//! IsPassword) and drops the characters of a key typed into a password field, as macOS does with
//! secure input. The probe is faked here; the real one only runs on Windows.

use cornermark_platform::input::{FocusProbe, RawKey, guard_key};

struct Focus(bool);

impl FocusProbe for Focus {
    fn password_field_focused(&self) -> bool {
        self.0
    }
}

fn typed(c: &str) -> RawKey {
    RawKey { code: 0x41, base: c.into(), typed: c.into(), ..RawKey::default() }
}

#[test]
fn a_key_typed_into_a_password_field_is_secure_and_carries_no_characters() {
    let key = guard_key(typed("a"), &Focus(true));
    assert!(key.secure);
    assert_eq!((key.base.as_str(), key.typed.as_str()), ("", ""));
}

#[test]
fn a_key_typed_anywhere_else_passes_unchanged() {
    assert_eq!(guard_key(typed("a"), &Focus(false)), typed("a"));
}
