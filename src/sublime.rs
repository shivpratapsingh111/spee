//! Live words inside Sublime Text, which ignores an input method's provisional words. A small add-on, put there only
//! when the user asks for it, writes them into the text and answers whether it could.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

const ADDON: &str = include_str!("../packaging/Spee.py");
const FILE: &str = "Spee.py";
const PYTHON: &str = ".python-version";

/// Where the add-on goes. None without Sublime Text.
fn folder() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let packages = ["sublime-text", "sublime-text-3"].map(|n| config.join(n).join("Packages")).into_iter().find(|p| p.is_dir())?;
    Some(packages.join("Spee"))
}

fn installed() -> Option<String> {
    // Somebody else's file of that name is not ours to change.
    std::fs::read_to_string(folder()?.join(FILE)).ok().filter(|s| s.starts_with("\"\"\"Spee's add-on"))
}

/// Whether the add-on is there, or None if there is no Sublime Text.
pub fn added() -> Option<bool> {
    folder().map(|_| installed().is_some())
}

pub fn add() -> bool {
    let Some(d) = folder() else { return false };
    if d.join(FILE).exists() && installed().is_none() {
        return false;
    }
    let r = std::fs::create_dir_all(&d)
        .and_then(|_| std::fs::write(d.join(PYTHON), "3.8\n"))
        .and_then(|_| std::fs::write(d.join("new"), ADDON))
        // In one step, because Sublime Text loads it at once.
        .and_then(|_| std::fs::rename(d.join("new"), d.join(FILE)));
    crate::debug(|| format!("sublime: added {r:?}"));
    r.is_ok()
}

pub fn remove() {
    if let (Some(d), Some(_)) = (folder(), installed()) {
        let _ = std::fs::remove_file(d.join(FILE));
        let _ = std::fs::remove_file(d.join(PYTHON));
        // Only if nothing else is in it.
        let _ = std::fs::remove_dir(d);
    }
}

/// Brings an add-on the user has already asked for up to date.
pub fn refresh() {
    if installed().is_some_and(|s| s != ADDON) {
        add();
    }
}

#[derive(PartialEq)]
enum Answer {
    Here,
    Elsewhere,
    /// The user changed the words so far, so they stay.
    Kept,
}

/// The connection for one dictation.
#[derive(Default)]
pub struct Sublime {
    link: Option<UnixStream>,
    /// The words now in Sublime Text.
    shown: String,
    typed: Option<String>,
}

impl Sublime {
    pub fn open(&mut self) {
        *self = Sublime::default();
        let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") else { return };
        self.link = UnixStream::connect(PathBuf::from(d).join("spee-sublime")).ok();
        crate::debug(|| format!("sublime: {}", if self.link.is_some() { "connected" } else { "not there" }));
    }

    fn ask(&mut self, kind: char, text: &str, wait: u64) -> Answer {
        let Some(c) = &mut self.link else { return Answer::Elsewhere };
        let mut a = [0];
        let wait = Some(Duration::from_millis(wait));
        let r = c
            .set_read_timeout(wait)
            .and_then(|_| c.set_write_timeout(wait))
            .and_then(|_| c.write_all(format!("{kind}{text}\0").as_bytes()))
            .and_then(|_| c.read_exact(&mut a));
        if let Err(e) = r {
            crate::debug(|| format!("sublime: {e}"));
            // Whatever it still does with the words must be undone, because they go another way now.
            let _ = c.write_all(b"X\0");
            self.link = None;
            self.shown.clear();
            return Answer::Elsewhere;
        }
        match a[0] {
            b'y' => {
                if self.shown.is_empty() {
                    crate::debug(|| "sublime: live words in the text".into());
                }
                self.shown = text.into();
                Answer::Here
            }
            b'k' => Answer::Kept,
            _ => {
                self.shown.clear();
                Answer::Elsewhere
            }
        }
    }

    /// Shows the words if Sublime Text has the focus.
    pub fn show(&mut self, s: &str) -> bool {
        if s.is_empty() && self.shown.is_empty() || self.typed.is_some() {
            return self.typed.is_some();
        }
        match self.ask('L', s, 300) {
            Answer::Here => true,
            Answer::Elsewhere => false,
            Answer::Kept => {
                self.typed = Some(std::mem::take(&mut self.shown));
                true
            }
        }
    }

    pub fn shows_words(&self) -> bool {
        !self.shown.is_empty()
    }

    pub fn take_typed(&mut self) -> Option<String> {
        self.typed.take()
    }

    /// Makes the final text permanent if Sublime Text has the focus.
    pub fn insert(&mut self, s: &str) -> bool {
        let before = self.shown.clone();
        let ok = match self.ask('F', s, 1500) {
            Answer::Here => true,
            Answer::Elsewhere => false,
            Answer::Kept => {
                let rest = after(s, before.split_whitespace().count());
                rest.trim().is_empty() || self.ask('F', rest, 1500) == Answer::Here
            }
        };
        if ok {
            *self = Sublime::default();
        }
        ok
    }

    /// Takes unfinished words out again.
    pub fn close(&mut self) {
        self.show("");
        *self = Sublime::default();
    }
}

/// What follows the first `n` words.
fn after(s: &str, n: usize) -> &str {
    let mut rest = s;
    for _ in 0..n {
        rest = rest.trim_start();
        rest = &rest[rest.find(char::is_whitespace).unwrap_or(rest.len())..];
    }
    rest.trim_start()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_of_the_text() {
        assert_eq!(after("And so  my\n\nfellow Americans ", 3), "fellow Americans ");
        assert_eq!(after("And so", 0), "And so");
        assert_eq!(after("And so ", 5), "");
    }

    /// Sublime Text that hangs, or an add-on that went away, must not cost more than a moment.
    #[test]
    fn silent_addon() {
        let (a, mut b) = UnixStream::pair().unwrap();
        let mut s = Sublime { link: Some(a), ..Default::default() };
        let t = std::time::Instant::now();
        assert!(!s.show("words"));
        assert!(!s.show("more words") && !s.insert("more words "));
        assert!(t.elapsed() < Duration::from_millis(600));
        let mut got = String::new();
        b.read_to_string(&mut got).unwrap();
        assert_eq!(got, "Lwords\0X\0");
    }
}
