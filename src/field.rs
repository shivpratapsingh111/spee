//! The text field that has the focus, through whichever input method service the desktop has.

use crate::{ibus::Ibus, kwin::Kwin, sublime::Sublime, wlr::Wlr, Msg};
use std::sync::mpsc::Sender;

enum Via {
    Ibus(Ibus),
    Kwin(Kwin),
}
use Via::*;

pub struct Field {
    via: Via,
    /// On Sway, Hyprland and the like. It goes first wherever a text field answers it; older apps are left to IBus.
    wlr: Option<Wlr>,
    /// Goes first where its add-on is installed.
    sublime: Sublime,
}

impl Field {
    pub fn new(tx: Sender<Msg>) -> Field {
        let wlr = if Kwin::wanted() { None } else { Wlr::new(tx.clone()) };
        Field { via: if Kwin::wanted() { Kwin(Kwin::new(tx)) } else { Ibus(Ibus::new(tx)) }, wlr, sublime: Sublime::default() }
    }

    pub fn connect(&mut self, fd: std::os::fd::OwnedFd) {
        if let Kwin(k) = &mut self.via {
            k.connect(fd)
        }
    }

    /// Takes over the field for a dictation. False if the desktop offers no input method.
    pub fn attach(&mut self) -> bool {
        self.sublime.open();
        let wlr = self.wlr.as_ref().is_some_and(|w| w.attach());
        let via = match &mut self.via {
            Ibus(i) => i.attach(),
            Kwin(k) => k.attach(),
        };
        wlr || via
    }

    pub fn detach(&mut self) {
        self.sublime.close();
        self.wlr.iter().for_each(|w| w.detach());
        match &mut self.via {
            Ibus(i) => i.detach(),
            Kwin(k) => k.show(""),
        }
    }

    pub fn quit(&mut self) {
        self.detach();
        if let Kwin(k) = &mut self.via {
            k.quit()
        }
    }

    /// Shows provisional words in the field.
    pub fn show(&mut self, s: &str) {
        let s = if self.sublime.show(s) { "" } else { s };
        if let Some(w) = self.wlr.as_ref().filter(|w| w.shows_words()) {
            return w.show(s);
        }
        match &mut self.via {
            Ibus(i) => i.show(s),
            Kwin(k) => k.show(s),
        }
    }

    /// Text that became permanent since the last call because the user typed.
    pub fn take_typed(&mut self) -> Option<String> {
        if let Some(t) = self.sublime.take_typed() {
            return Some(t);
        }
        match &self.via {
            Ibus(i) => i.take_typed(),
            Kwin(_) => None,
        }
    }

    /// Whether the focused field can show provisional words.
    pub fn shows_words(&self) -> bool {
        self.sublime.shows_words()
            || self.wlr.as_ref().is_some_and(|w| w.shows_words())
            || match &self.via {
                Ibus(i) => i.shows_words(),
                Kwin(k) => k.shows_words(),
            }
    }

    /// Whether the focused field is a password field.
    pub fn password(&self) -> bool {
        self.wlr.as_ref().is_some_and(|w| w.password())
            || match &self.via {
                Ibus(i) => i.password(),
                Kwin(k) => k.password(),
            }
    }

    /// Makes the text permanent in the focused field. False if there is no field to put it in.
    pub fn insert(&mut self, s: &str) -> bool {
        if self.sublime.insert(s) || self.wlr.as_ref().is_some_and(|w| w.insert(s)) {
            return true;
        }
        match &mut self.via {
            Ibus(i) => i.insert(s),
            Kwin(k) => k.insert(s),
        }
    }
}
