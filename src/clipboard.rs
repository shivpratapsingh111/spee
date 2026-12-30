//! The clipboard, through X11. That works without keyboard focus, also on Wayland, where the desktop passes it on.

use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type R<T> = Result<T, Box<dyn std::error::Error>>;

pub struct Clipboard {
    x: Arc<RustConnection>,
    win: Window,
    clipboard: Atom,
    targets: Atom,
    utf8: Atom,
    mime: Atom,
    text: String,
}

impl Clipboard {
    pub fn new(x: Arc<RustConnection>, win: Window) -> R<Clipboard> {
        let atom = |n: &str| -> R<Atom> { Ok(x.intern_atom(false, n.as_bytes())?.reply()?.atom) };
        let (clipboard, targets) = (atom("CLIPBOARD")?, atom("TARGETS")?);
        let (utf8, mime) = (atom("UTF8_STRING")?, atom("text/plain;charset=utf-8")?);
        Ok(Clipboard { x, win, clipboard, targets, utf8, mime, text: String::new() })
    }

    pub fn set(&mut self, text: &str) -> bool {
        self.text = text.to_string();
        let r = (|| -> R<bool> {
            self.x.set_selection_owner(self.win, self.clipboard, x11rb::CURRENT_TIME)?;
            Ok(self.x.get_selection_owner(self.clipboard)?.reply()?.owner == self.win)
        })();
        r.unwrap_or(false)
    }

    /// Another app wants the text.
    pub fn answer(&self, e: &SelectionRequestEvent) -> R<()> {
        // Old apps leave the property empty and expect the target's name.
        let property = if e.property == x11rb::NONE { e.target } else { e.property };
        let known = if e.target == self.targets {
            let all = [self.targets, self.utf8, self.mime];
            self.x.change_property32(PropMode::REPLACE, e.requestor, property, AtomEnum::ATOM, &all)?;
            true
        } else if e.target == self.utf8 || e.target == self.mime {
            self.x.change_property8(PropMode::REPLACE, e.requestor, property, e.target, self.text.as_bytes())?;
            true
        } else {
            false
        };
        let done = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: e.time,
            requestor: e.requestor,
            selection: e.selection,
            target: e.target,
            property: if known { property } else { x11rb::NONE },
        };
        self.x.send_event(false, e.requestor, EventMask::NO_EVENT, done)?;
        self.x.flush()?;
        Ok(())
    }

    /// Another app copied something, so our text is no longer needed.
    pub fn lost(&mut self) {
        self.text.clear();
    }
}
