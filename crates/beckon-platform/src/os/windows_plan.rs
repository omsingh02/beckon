//! What typed text becomes on Windows, kept apart from `windows.rs` so every platform tests it.
//!
//! A line break or a tab sent with `KEYEVENTF_UNICODE` is only a character to Windows, and most
//! programs ignore it, so those are sent as the real keys.

/// Virtual-key codes of the keys that typed text needs.
pub(crate) mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
}

/// One key going down and up while typing a string.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TextStroke {
    /// A real key, by virtual-key code.
    Key(u16),
    /// A UTF-16 code unit sent as a Unicode keystroke.
    Unit(u16),
}

pub(crate) fn plan_text(text: &str) -> Vec<TextStroke> {
    let mut strokes = Vec::with_capacity(text.len());
    let mut previous_was_cr = false;
    for c in text.chars() {
        let was_cr = std::mem::replace(&mut previous_was_cr, c == '\r');
        match c {
            // Part of a "\r\n" pair that already produced one Return.
            '\n' if was_cr => {}
            '\r' | '\n' => strokes.push(TextStroke::Key(vk::RETURN)),
            '\t' => strokes.push(TextStroke::Key(vk::TAB)),
            '\u{8}' => strokes.push(TextStroke::Key(vk::BACK)),
            c if c.is_control() => {}
            c => strokes.extend(
                c.encode_utf16(&mut [0; 2])
                    .iter()
                    .map(|&u| TextStroke::Unit(u)),
            ),
        }
    }
    strokes
}

#[cfg(test)]
mod tests {
    use super::*;
    use TextStroke::{Key, Unit};

    #[test]
    fn line_breaks_tabs_and_backspace_are_real_keys() {
        assert_eq!(plan_text("a\nb"), [Unit(97), Key(vk::RETURN), Unit(98)]);
        assert_eq!(plan_text("\r"), [Key(vk::RETURN)]);
        assert_eq!(plan_text("\r\n"), [Key(vk::RETURN)]);
        assert_eq!(plan_text("\n\n"), [Key(vk::RETURN), Key(vk::RETURN)]);
        assert_eq!(plan_text("\t\u{8}"), [Key(vk::TAB), Key(vk::BACK)]);
    }

    #[test]
    fn other_text_is_typed_as_unicode_and_other_controls_are_dropped() {
        let expected: Vec<_> = "é🚀".encode_utf16().map(Unit).collect();
        assert_eq!(plan_text("é🚀"), expected);
        assert_eq!(plan_text("\u{1b}\u{7f}"), []);
    }
}
