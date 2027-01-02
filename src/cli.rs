//! What Spee does when something follows its name on the command line.

use crate::{ask_running, install, keys::Keys, update};
use std::process::exit;
use std::time::Duration;

const HELP: &str = "\
Spee: press a shortcut, speak, and the text is in the app you were already using.

  spee                   Open Spee's window. Starts Spee if it isn't running
  spee --background      Start Spee without its window, as at login
  spee --toggle          Start a dictation, or finish the one that is running
  spee --cancel          Cancel the dictation
  spee --press           For a key that is held while speaking: it went down
  spee --release         ... and it went up again
  spee --shortcut KEYS   Use other keys, for example: spee --shortcut Ctrl+Alt+D
  spee --status          Whether Spee is running, its version and its shortcut
  spee --update          Look for a newer version and install it
  spee --quit            Stop Spee
  spee --uninstall       Remove Spee and everything it has stored
  spee --version
  spee --help

Your window manager can also have the keys: bind one to `spee --toggle`, or
its press to `spee --press` and its release to `spee --release`.";

/// Does what the command line asks. Returns only if Spee itself is to start: true for a start without its window.
pub fn run() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut background = false;
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        // With or without the dashes.
        match a.trim_start_matches('-').to_lowercase().as_str() {
            "background" => background = true,
            "input-method" => crate::kwin::helper(),
            "toggle" => tell("Toggle"),
            "press" => tell("Press"),
            "release" => tell("Release"),
            "cancel" => tell("Cancel"),
            "quit" => {
                if !ask_running("Quit", &()) {
                    println!("Spee is not running.");
                }
            }
            "version" | "v" => println!("spee {}", update::VERSION),
            "help" | "h" => println!("{HELP}"),
            "uninstall" => install::uninstall(),
            "update" => update(),
            "status" => status(),
            "shortcut" => shortcut(rest.next()),
            _ => {
                eprintln!("spee: there is no command {a}\n\n{HELP}");
                exit(2);
            }
        }
        if a.trim_start_matches('-').to_lowercase() != "background" {
            exit(0);
        }
    }
    background
}

fn tell(method: &str) {
    if !ask_running(method, &()) {
        eprintln!("Spee is not running. Start it with: spee");
        exit(1);
    }
}

fn status() {
    match crate::ask::<String>("Status") {
        Some(s) => println!("{s}"),
        // A version before this command existed.
        None if ask_running("Toggle", &()) => println!("Spee is running, in an older version than this command ({}).", update::VERSION),
        None => {
            println!("Spee {} is not running. Start it with: spee", update::VERSION);
            exit(1);
        }
    }
}

fn update() {
    match update::newest() {
        Err(e) => {
            eprintln!("Couldn't look for a newer version: {e}");
            exit(1);
        }
        Ok(None) => println!("Spee {} is the latest version.", update::VERSION),
        Ok(Some(v)) if !update::can_install() => {
            println!("Spee {v} is out; this is {}. This copy came as a package, so download the new one:\n{}", update::VERSION, update::PAGE)
        }
        Ok(Some(v)) => {
            println!("Updating Spee {} to {v}", update::VERSION);
            if let Err(e) = update::install() {
                eprintln!("Couldn't update: {e}");
                exit(1);
            }
            // A running Spee starts again as soon as no dictation is in its way.
            match ask_running("Updated", &()) {
                true => println!("Spee {v} is installed and starting."),
                false => println!("Spee {v} is installed."),
            }
        }
    }
}

fn shortcut(keys: Option<&String>) {
    let Some(k) = keys.and_then(|k| Keys::parse(k)) else {
        eprintln!("Name the keys like this: spee --shortcut Super+X\nThey need Super, Ctrl or Alt, unless it is a key like F9 that writes nothing.");
        exit(2);
    };
    if !ask_running("Keys", &(k.mods, k.sym)) {
        k.save();
        return println!("Spee is not running. It will use {} from its next start.", k.name());
    }
    // The desktop may have to agree, and may ask the user.
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        if Keys::saved() == k {
            return println!("The shortcut is now {}.", k.name());
        }
    }
    println!("{} is not in use yet: another program has these keys, or your desktop is asking you about them.", k.name());
    exit(1);
}
