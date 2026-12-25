//! What a terminal sends for each key.

use gpui_kit::*;

/// The bytes a terminal sends for a key that is not plain text, if it is one.
/// Text itself arrives through the input handler, so that dead keys, the
/// Option key and input methods all work.
pub(super) fn key_bytes(key: &Keystroke, application_cursor: bool) -> Option<Vec<u8>> {
    let m = key.modifiers;
    if m.platform {
        return None;
    }
    // xterm's modifier parameter: 1 + shift (1) + alt (2) + control (4).
    let param = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8;
    let csi = |letter: char| {
        if param > 1 {
            format!("\x1b[1;{param}{letter}")
        } else if application_cursor {
            format!("\x1bO{letter}")
        } else {
            format!("\x1b[{letter}")
        }
        .into_bytes()
    };
    let tilde = |number: u8| {
        if param > 1 {
            format!("\x1b[{number};{param}~")
        } else {
            format!("\x1b[{number}~")
        }
        .into_bytes()
    };
    let escaped = |bytes: &[u8]| {
        let mut out = if m.alt { vec![0x1b] } else { Vec::new() };
        out.extend_from_slice(bytes);
        out
    };
    let special = match key.key.as_str() {
        "enter" => Some(escaped(b"\r")),
        "tab" if m.shift => Some(b"\x1b[Z".to_vec()),
        "tab" => Some(b"\t".to_vec()),
        "backspace" if m.control => Some(escaped(&[0x08])),
        "backspace" => Some(escaped(&[0x7f])),
        "escape" => Some(vec![0x1b]),
        "up" => Some(csi('A')),
        "down" => Some(csi('B')),
        "right" => Some(csi('C')),
        "left" => Some(csi('D')),
        "home" => Some(csi('H')),
        "end" => Some(csi('F')),
        "insert" => Some(tilde(2)),
        "delete" => Some(tilde(3)),
        "pageup" => Some(tilde(5)),
        "pagedown" => Some(tilde(6)),
        "f1" => Some(b"\x1bOP".to_vec()),
        "f2" => Some(b"\x1bOQ".to_vec()),
        "f3" => Some(b"\x1bOR".to_vec()),
        "f4" => Some(b"\x1bOS".to_vec()),
        "f5" => Some(tilde(15)),
        "f6" => Some(tilde(17)),
        "f7" => Some(tilde(18)),
        "f8" => Some(tilde(19)),
        "f9" => Some(tilde(20)),
        "f10" => Some(tilde(21)),
        "f11" => Some(tilde(23)),
        "f12" => Some(tilde(24)),
        _ => None,
    };
    if special.is_some() {
        return special;
    }
    // Control with a key: the control characters. With Alt as well it is AltGr
    // on Windows, which types a character instead.
    if m.control && !m.alt {
        let byte = match key.key.as_str() {
            "space" | "@" | "2" => Some(0x00),
            "[" | "3" => Some(0x1b),
            "\\" | "4" => Some(0x1c),
            "]" | "5" => Some(0x1d),
            "^" | "6" => Some(0x1e),
            "_" | "-" | "7" => Some(0x1f),
            "?" | "8" => Some(0x7f),
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() => {
                Some(k.as_bytes()[0].to_ascii_lowercase() & 0x1f)
            }
            _ => None,
        };
        return byte.map(|b| vec![b]);
    }
    // Alt with a key that types nothing by itself is Meta: Escape, then the key.
    // On macOS, Option types characters (| { [ ~ on many layouts), so there
    // the input handler gets it instead.
    if m.alt && !cfg!(target_os = "macos") && key.key.chars().count() == 1 {
        let mut out = vec![0x1b];
        out.extend_from_slice(key.key.as_bytes());
        return Some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the UI kit has a `test` macro of its own.
    use super::key_bytes;
    use gpui_kit::Keystroke;

    fn press(text: &'static str) -> Keystroke {
        Keystroke::parse(text).expect("a keystroke")
    }

    #[test]
    fn keys_become_what_a_terminal_sends() {
        let bytes = |text: &'static str, app: bool| key_bytes(&press(text), app);
        assert_eq!(bytes("enter", false), Some(b"\r".to_vec()));
        assert_eq!(bytes("backspace", false), Some(vec![0x7f]));
        assert_eq!(bytes("ctrl-c", false), Some(vec![0x03]));
        assert_eq!(bytes("ctrl-r", false), Some(vec![0x12]));
        assert_eq!(bytes("ctrl-space", false), Some(vec![0x00]));
        assert_eq!(bytes("up", false), Some(b"\x1b[A".to_vec()));
        assert_eq!(bytes("up", true), Some(b"\x1bOA".to_vec()));
        assert_eq!(bytes("ctrl-right", true), Some(b"\x1b[1;5C".to_vec()));
        assert_eq!(bytes("shift-tab", false), Some(b"\x1b[Z".to_vec()));
        assert_eq!(bytes("pageup", false), Some(b"\x1b[5~".to_vec()));
        assert_eq!(bytes("delete", false), Some(b"\x1b[3~".to_vec()));
        assert_eq!(bytes("f5", false), Some(b"\x1b[15~".to_vec()));
        // Plain text is left to the input handler, and Cmd to the app.
        assert_eq!(bytes("a", false), None);
        assert_eq!(bytes("shift-a", false), None);
        assert_eq!(bytes("cmd-r", false), None);
    }
}
