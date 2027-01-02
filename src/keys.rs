//! The keys that start and stop a dictation, as the user chose them.

use std::path::PathBuf;

pub const SHIFT: u16 = 1;
pub const CTRL: u16 = 4;
pub const ALT: u16 = 8;
pub const SUPER: u16 = 64;
/// In the order people say them, with the names the desktops use.
const MODS: [(u16, &str, &str, &str); 4] =
    [(SUPER, "Super", "LOGO", "<Super>"), (CTRL, "Ctrl", "CTRL", "<Control>"), (ALT, "Alt", "ALT", "<Alt>"), (SHIFT, "Shift", "SHIFT", "<Shift>")];

/// Keys without a letter: X's number and name, and what the user reads.
const NAMED: [(u32, &str, &str); 19] = [
    (0x20, "space", "Space"), (0xff08, "BackSpace", "Backspace"), (0xff09, "Tab", "Tab"), (0xff0d, "Return", "Enter"),
    (0xff13, "Pause", "Pause"), (0xff14, "Scroll_Lock", "Scroll Lock"), (0xff50, "Home", "Home"), (0xff51, "Left", "Left"),
    (0xff52, "Up", "Up"), (0xff53, "Right", "Right"), (0xff54, "Down", "Down"), (0xff55, "Prior", "Page Up"),
    (0xff56, "Next", "Page Down"), (0xff57, "End", "End"), (0xff61, "Print", "Print"), (0xff63, "Insert", "Insert"),
    (0xff67, "Menu", "Menu"), (0xffff, "Delete", "Delete"), (0x60, "grave", "`"),
];
/// Signs whose name in X is a word.
const SIGNS: [(char, &str); 10] = [
    (',', "comma"), ('.', "period"), ('/', "slash"), (';', "semicolon"), ('\'', "apostrophe"), ('[', "bracketleft"),
    (']', "bracketright"), ('\\', "backslash"), ('-', "minus"), ('=', "equal"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    pub mods: u16,
    /// X's number for what the key writes without Shift.
    pub sym: u32,
}

/// What a press means while Spee waits for new keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pressed {
    /// Only Shift or the like so far.
    NotYet,
    /// Would be missing when typing.
    Plain,
    Good(Keys),
}

impl Keys {
    pub const USUAL: Keys = Keys { mods: SUPER, sym: 0x7a };

    pub fn pressed(state: u16, sym: u32) -> Pressed {
        let k = Keys { mods: state & (SHIFT | CTRL | ALT | SUPER), sym };
        match sym {
            0 | 0xffe1..=0xffee | 0xff7e | 0xff7f | 0xfe01..=0xfe0f => Pressed::NotYet,
            _ if k.word().is_none() => Pressed::Plain,
            // Keys that write nothing can stand alone.
            0xffbe..=0xffe0 | 0xff13 | 0xff14 => Pressed::Good(k),
            _ if k.mods & !SHIFT == 0 => Pressed::Plain,
            _ => Pressed::Good(k),
        }
    }

    /// Cancels: the same keys and one more.
    pub fn cancel(self) -> Keys {
        let more = [SHIFT, CTRL, ALT, SUPER].into_iter().find(|m| self.mods & m == 0).unwrap_or(0);
        Keys { mods: self.mods | more, ..self }
    }

    /// X's name for the key, and the one on it.
    fn word(self) -> Option<(String, String)> {
        if let Some((_, x, name)) = NAMED.iter().find(|n| n.0 == self.sym) {
            return Some((x.to_string(), name.to_string()));
        }
        match self.sym {
            0xffbe..=0xffe0 => Some(format!("F{}", self.sym - 0xffbd)).map(|f| (f.clone(), f)),
            0x21..=0x7e => {
                let c = self.sym as u8 as char;
                let x = SIGNS.iter().find(|s| s.0 == c).map(|s| s.1.to_string()).or(c.is_ascii_alphanumeric().then(|| c.to_string()))?;
                Some((x, c.to_ascii_uppercase().to_string()))
            }
            _ => None,
        }
    }

    fn with(self, pick: impl Fn(&(u16, &'static str, &'static str, &'static str)) -> String, key: String) -> String {
        MODS.iter().filter(|m| self.mods & m.0 != 0).map(pick).collect::<String>() + &key
    }

    /// For people: Super+Z.
    pub fn name(self) -> String {
        self.with(|m| format!("{}+", m.1), self.word().unwrap_or_default().1)
    }

    /// For the shortcut portal: LOGO+z.
    pub fn portal(self) -> String {
        self.with(|m| format!("{}+", m.2), self.word().unwrap_or_default().0)
    }

    /// For GNOME's settings: <Super>z.
    pub fn gnome(self) -> String {
        self.with(|m| m.3.to_string(), self.word().unwrap_or_default().0)
    }

    /// X's name for the key, which window managers use too.
    pub fn x_name(self) -> String {
        self.word().unwrap_or_default().0
    }

    /// From what people write: "Super+Shift+X", "ctrl+alt+space", "F9".
    pub fn parse(s: &str) -> Option<Keys> {
        let mut parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
        let key = parts.pop()?;
        let mut mods = 0;
        for p in parts {
            mods |= match p.as_str() {
                "super" | "meta" | "win" | "logo" | "mod4" => SUPER,
                "ctrl" | "control" => CTRL,
                "alt" | "mod1" => ALT,
                "shift" => SHIFT,
                _ => return None,
            };
        }
        let named = NAMED.iter().find(|n| n.1.to_lowercase() == key || n.2.to_lowercase() == key).map(|n| n.0);
        let f = || key.strip_prefix('f')?.parse::<u32>().ok().filter(|n| (1..=35).contains(n)).map(|n| 0xffbd + n);
        let one = || Some(key.chars().next().filter(|c| key.len() == 1 && c.is_ascii_graphic())? as u32);
        match Keys::pressed(mods, named.or_else(f).or_else(one)?) {
            Pressed::Good(k) => Some(k),
            _ => None,
        }
    }

    pub fn saved() -> Keys {
        file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| Keys::read(&s)).unwrap_or(Keys::USUAL)
    }

    fn read(s: &str) -> Option<Keys> {
        let (m, k) = s.trim().split_once(' ')?;
        match Keys::pressed(m.parse().ok()?, k.parse().ok()?) {
            Pressed::Good(k) => Some(k),
            _ => None,
        }
    }

    pub fn save(self) {
        let Some(f) = file().filter(|_| self != Keys::saved()) else { return };
        let r = std::fs::create_dir_all(f.parent().expect("has a folder")).and_then(|_| std::fs::write(f, format!("{} {}\n", self.mods, self.sym)));
        crate::debug(|| format!("keys {}: {r:?}", self.name()));
    }
}

fn file() -> Option<PathBuf> {
    Some(crate::state_dir()?.join("shortcut"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_for_people_and_desktops() {
        let k = Keys { mods: SUPER | SHIFT, sym: 0x78 };
        assert_eq!((k.name(), k.portal(), k.gnome()), ("Super+Shift+X".into(), "LOGO+SHIFT+x".into(), "<Super><Shift>x".into()));
        assert_eq!(Keys { mods: 0, sym: 0xffc5 }.name(), "F8");
        assert_eq!(Keys { mods: CTRL | ALT, sym: 0x20 }.portal(), "CTRL+ALT+space");
        assert_eq!(Keys { mods: CTRL, sym: 0x2e }.gnome(), "<Control>period");
        assert_eq!(Keys::USUAL.cancel().name(), "Super+Shift+Z");
        assert_eq!(k.cancel().name(), "Super+Ctrl+Shift+X");
    }

    #[test]
    fn typing_must_stay_possible() {
        for (state, sym) in [(0, 0x61), (SHIFT, 0x61), (0, 0x20), (0, 0xff0d), (2, 0x61), (SUPER, 0x100_0915)] {
            assert_eq!(Keys::pressed(state, sym), Pressed::Plain, "{state} {sym:x}");
        }
        assert_eq!(Keys::pressed(SUPER, 0xffeb), Pressed::NotYet);
        // Caps Lock and Num Lock do not count.
        assert_eq!(Keys::pressed(SUPER | 2 | 16, 0x61), Pressed::Good(Keys { mods: SUPER, sym: 0x61 }));
        assert_eq!(Keys::pressed(0, 0xffc5), Pressed::Good(Keys { mods: 0, sym: 0xffc5 }));
        for s in ["", "x", "0 97", "64", "64 99999999999"] {
            assert_eq!(Keys::read(s), None, "a damaged file");
        }
        assert_eq!(Keys::read("8 120\n"), Some(Keys { mods: ALT, sym: 0x78 }));
    }

    #[test]
    fn keys_as_people_write_them() {
        for (said, name) in [("Super+X", "Super+X"), ("ctrl + alt + d", "Ctrl+Alt+D"), ("f9", "F9"), ("Win+Shift+Space", "Super+Shift+Space"), ("alt+page up", "Alt+Page Up"), ("Ctrl+.", "Ctrl+."), ("super+f", "Super+F")] {
            assert_eq!(Keys::parse(said).map(Keys::name).as_deref(), Some(name), "{said}");
        }
        for bad in ["", "x", "Shift+X", "Hyper+X", "Super+", "Super+xy", "f99"] {
            assert_eq!(Keys::parse(bad), None, "{bad}");
        }
    }
}
