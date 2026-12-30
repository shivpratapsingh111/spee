//! The text field that has the focus, through whichever input method service the desktop has.

use crate::{ibus::Ibus, kwin::Kwin, Msg};
use std::sync::mpsc::Sender;

pub enum Field {
    Ibus(Ibus),
    Kwin(Kwin),
}
use Field::*;

impl Field {
    pub fn new(tx: Sender<Msg>) -> Field {
        if Kwin::wanted() { Kwin(Kwin::new(tx)) } else { Ibus(Ibus::new(tx)) }
    }

    pub fn connect(&mut self, fd: std::os::fd::OwnedFd) {
        if let Kwin(k) = self {
            k.connect(fd)
        }
    }

    /// Takes over the field for a dictation. False if the desktop offers no input method.
    pub fn attach(&mut self) -> bool {
        match self {
            Ibus(i) => i.attach(),
            Kwin(k) => k.attach(),
        }
    }

    pub fn detach(&mut self) {
        match self {
            Ibus(i) => i.detach(),
            Kwin(k) => k.show(""),
        }
    }

    pub fn quit(&mut self) {
        self.detach();
        if let Kwin(k) = self {
            k.quit()
        }
    }

    /// Shows provisional words in the field.
    pub fn show(&self, s: &str) {
        match self {
            Ibus(i) => i.show(s),
            Kwin(k) => k.show(s),
        }
    }

    /// Text that became permanent since the last call because the user typed.
    pub fn take_typed(&self) -> Option<String> {
        match self {
            Ibus(i) => i.take_typed(),
            Kwin(_) => None,
        }
    }

    /// Whether the focused field can show provisional words.
    pub fn shows_words(&self) -> bool {
        match self {
            Ibus(i) => i.shows_words(),
            Kwin(k) => k.shows_words(),
        }
    }

    /// Whether the focused field is a password field.
    pub fn password(&self) -> bool {
        match self {
            Ibus(i) => i.password(),
            Kwin(k) => k.password(),
        }
    }

    /// Makes the text permanent in the focused field. False if there is no field to put it in.
    pub fn insert(&self, s: &str) -> bool {
        match self {
            Ibus(i) => i.insert(s),
            Kwin(k) => k.insert(s),
        }
    }
}
