//! Integration tests for `syncro-input` hotkey matching, key tracking, and event conversion.

use evdev::{EventType, KeyCode, RelativeAxisCode, SynchronizationCode};
use syncro_input::{
    Hotkey, HotkeyMatcher, InputError, PressedKeyTracker, VIRTUAL_INPUT_NAME, from_evdev_event,
    is_virtual_device_name, to_evdev_events,
};
use syncro_protocol::{InputEvent, KeyState};

#[test]
fn hotkey_parse_accepts_default_switch_and_panic_combos() {
    let switch_hk: Hotkey = "Ctrl+Alt+S".parse().expect("switch hotkey should parse");
    assert!(switch_hk.modifiers.ctrl);
    assert!(switch_hk.modifiers.alt);
    assert!(!switch_hk.modifiers.shift);
    assert_eq!(switch_hk.trigger_key, KeyCode::KEY_S.code());

    let panic_hk: Hotkey = "Ctrl+Alt+Shift+Escape"
        .parse()
        .expect("panic hotkey should parse");
    assert!(panic_hk.modifiers.ctrl);
    assert!(panic_hk.modifiers.alt);
    assert!(panic_hk.modifiers.shift);
    assert_eq!(panic_hk.trigger_key, KeyCode::KEY_ESC.code());
}

#[test]
fn hotkey_parse_should_reject_modifier_only_and_unknown_keys() {
    assert!(matches!(
        "Ctrl+Alt".parse::<Hotkey>(),
        Err(InputError::InvalidHotkey { .. })
    ));
    assert!(matches!(
        "Ctrl+NotAKey".parse::<Hotkey>(),
        Err(InputError::InvalidHotkey { .. })
    ));
    assert!(matches!(
        "   ".parse::<Hotkey>(),
        Err(InputError::InvalidHotkey { .. })
    ));
}

#[test]
fn hotkey_matcher_triggers_once_on_exact_combo() {
    let hotkey: Hotkey = "Ctrl+Alt+S".parse().expect("hotkey should parse");
    let mut matcher = HotkeyMatcher::new();

    assert!(!matcher.observe(KeyCode::KEY_RIGHTCTRL.code(), KeyState::Pressed, hotkey));
    assert!(!matcher.observe(KeyCode::KEY_LEFTALT.code(), KeyState::Pressed, hotkey));
    assert!(matcher.observe(KeyCode::KEY_S.code(), KeyState::Pressed, hotkey));
    // Auto-repeat must not re-fire.
    assert!(!matcher.observe(KeyCode::KEY_S.code(), KeyState::Repeat, hotkey));
    assert!(!matcher.observe(KeyCode::KEY_S.code(), KeyState::Released, hotkey));
    assert!(matcher.observe(KeyCode::KEY_S.code(), KeyState::Pressed, hotkey));
}

#[test]
fn hotkey_matcher_does_not_trigger_with_extra_modifier() {
    let hotkey: Hotkey = "Ctrl+Alt+S".parse().expect("hotkey should parse");
    let mut matcher = HotkeyMatcher::new();

    matcher.observe(KeyCode::KEY_LEFTCTRL.code(), KeyState::Pressed, hotkey);
    matcher.observe(KeyCode::KEY_LEFTALT.code(), KeyState::Pressed, hotkey);
    matcher.observe(KeyCode::KEY_LEFTSHIFT.code(), KeyState::Pressed, hotkey);
    assert!(!matcher.observe(KeyCode::KEY_S.code(), KeyState::Pressed, hotkey));
}

#[test]
fn pressed_key_tracker_drains_all_stuck_keys_and_buttons() {
    let mut tracker = PressedKeyTracker::new();
    tracker.observe(InputEvent::Key {
        code: KeyCode::KEY_LEFTCTRL.code(),
        state: KeyState::Pressed,
    });
    tracker.observe(InputEvent::Key {
        code: KeyCode::KEY_A.code(),
        state: KeyState::Pressed,
    });
    tracker.observe(InputEvent::Key {
        code: KeyCode::KEY_A.code(),
        state: KeyState::Released,
    });
    tracker.observe(InputEvent::MouseButton {
        code: KeyCode::BTN_LEFT.code(),
        state: KeyState::Pressed,
    });

    let releases = tracker.drain_release_events();
    assert_eq!(
        releases,
        vec![
            InputEvent::Key {
                code: KeyCode::KEY_LEFTCTRL.code(),
                state: KeyState::Released,
            },
            InputEvent::MouseButton {
                code: KeyCode::BTN_LEFT.code(),
                state: KeyState::Released,
            },
            InputEvent::Sync,
        ]
    );
    assert!(tracker.is_empty());
}

#[test]
fn evdev_conversion_handles_keys_buttons_motion_and_sync() {
    let key_ev = evdev::InputEvent::new(EventType::KEY.0, KeyCode::KEY_W.code(), 1);
    assert_eq!(
        from_evdev_event(key_ev),
        Some(InputEvent::Key {
            code: KeyCode::KEY_W.code(),
            state: KeyState::Pressed,
        })
    );

    let btn_ev = evdev::InputEvent::new(EventType::KEY.0, KeyCode::BTN_RIGHT.code(), 0);
    assert_eq!(
        from_evdev_event(btn_ev),
        Some(InputEvent::MouseButton {
            code: KeyCode::BTN_RIGHT.code(),
            state: KeyState::Released,
        })
    );

    let rel_ev = evdev::InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, -7);
    assert_eq!(
        from_evdev_event(rel_ev),
        Some(InputEvent::MouseMotion { dx: -7, dy: 0 })
    );

    let syn_ev = evdev::InputEvent::new(
        EventType::SYNCHRONIZATION.0,
        SynchronizationCode::SYN_REPORT.0,
        0,
    );
    assert_eq!(from_evdev_event(syn_ev), Some(InputEvent::Sync));

    let emitted = to_evdev_events(InputEvent::MouseMotion { dx: 3, dy: -4 });
    assert_eq!(emitted.len(), 2);
}

#[test]
fn virtual_device_name_filter_excludes_self() {
    assert!(is_virtual_device_name(VIRTUAL_INPUT_NAME));
    assert!(!is_virtual_device_name("Logitech USB Keyboard"));
}
