//! Where Spee is installed, keeping it running, and removing it.
//!
//! An install by script looks like this: `~/.local/share/spee/versions/<version>/` holds the program and its models,
//! `current` and `previous` point to two of them, `bad` names a version that did not start, and `good` the one that
//! has run for a minute.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Spee ends with this after an update, to be started again.
pub const AGAIN: i32 = 75;
const CHILD: &str = "SPEE_CHILD";

pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
}

/// The folder of an install by script, if this program belongs to one. Packages are updated by their system.
pub fn root() -> Option<PathBuf> {
    let root = data_home()?.join("spee").canonicalize().ok()?;
    std::env::current_exe().ok()?.starts_with(root.join("versions")).then_some(root)
}

const AUTOSTART: &str = "autostart/org.spee.Spee.desktop";

/// The user's own autostart entry. It takes the place of the one a package brings.
fn autostart() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(config.join(AUTOSTART))
}

fn starts_for_everyone() -> bool {
    std::env::var("XDG_CONFIG_DIRS").unwrap_or("/etc/xdg".into()).split(':').any(|d| Path::new(d).join(AUTOSTART).exists())
}

/// Whether Spee starts when the user logs in.
pub fn starts_at_login() -> bool {
    match autostart().and_then(|f| std::fs::read_to_string(f).ok()) {
        Some(s) => !s.lines().any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false")),
        None => starts_for_everyone(),
    }
}

pub fn start_at_login(on: bool) {
    let Some(f) = autostart() else { return };
    if on && starts_for_everyone() {
        let _ = std::fs::remove_file(f);
        return;
    }
    let exe = root().map(|r| r.join("current/spee")).or(std::env::current_exe().ok()).unwrap_or("spee".into());
    let mut entry = include_str!("../packaging/autostart.desktop").replace("@SPEE@", &exe.to_string_lossy());
    if !on {
        entry += "Hidden=true\n";
    }
    let r = std::fs::create_dir_all(f.parent().expect("has a folder")).and_then(|_| std::fs::write(f, entry));
    crate::debug(|| format!("start at login {on}: {r:?}"));
}

/// Whether Spee updates itself. None where a package manager does it.
pub fn updates() -> Option<bool> {
    root().map(|r| !r.join("no-updates").exists())
}

pub fn set_updates(on: bool) {
    let Some(f) = root().map(|r| r.join("no-updates")) else { return };
    let _ = if on { std::fs::remove_file(f) } else { std::fs::write(f, "") };
}

/// Points `name` to a version, in one step.
pub fn point(root: &Path, name: &str, to: &Path) -> std::io::Result<()> {
    let new = root.join(format!("{name}.new"));
    let _ = std::fs::remove_file(&new);
    std::os::unix::fs::symlink(Path::new("versions").join(to.file_name().unwrap_or_default()), &new)?;
    std::fs::rename(new, root.join(name))
}

/// Goes back to the version before this one and remembers not to install this one again.
fn go_back(root: &Path) -> bool {
    let (Ok(now), Ok(before)) = (root.join("current").canonicalize(), root.join("previous").canonicalize()) else { return false };
    // Only a version that never ran is to blame. Later it is the desktop that ends Spee, at logout for example.
    if now == before || std::fs::read(root.join("good")).is_ok_and(|g| g == now.file_name().unwrap_or_default().as_encoded_bytes()) {
        return false;
    }
    crate::debug(|| format!("going back to {}", before.display()));
    let _ = std::fs::write(root.join("bad"), now.file_name().unwrap_or_default().as_encoded_bytes());
    point(root, "current", &before).is_ok()
}

/// Remembers, after a minute, that this version runs here.
pub fn prove() {
    let Some(root) = root() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        let _ = std::fs::write(root.join("good"), crate::update::VERSION);
    });
}

/// Whether the window should open although nobody started Spee by hand: it was open when the user asked for an update.
pub fn window_wanted(set: Option<bool>) -> bool {
    let Some(f) = crate::state_dir().map(|d| d.join("show-window")) else { return false };
    match set {
        Some(true) => std::fs::write(f, "").is_ok(),
        _ => std::fs::remove_file(f).is_ok(),
    }
}

/// True in the process that does the work. The first process only starts it, and starts it again after a crash.
pub fn is_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

pub fn keep_running() -> i32 {
    // SAFETY: standard use of a signal set in a program with one thread.
    let signals = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGCHLD] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    let (mut crashes, mut again) = (0, false);
    loop {
        let root = root();
        let exe = root.as_ref().map(|r| r.join("current/spee")).filter(|e| e.exists()).or(std::env::current_exe().ok());
        let mut c = Command::new(exe.unwrap_or("spee".into()));
        c.args(std::env::args_os().skip(1)).env(CHILD, "1");
        // SAFETY: only calls that are allowed between fork and exec.
        unsafe {
            c.pre_exec(move || {
                libc::pthread_sigmask(libc::SIG_UNBLOCK, &signals, std::ptr::null_mut());
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        if crashes > 0 || again {
            // A restart nobody asked for must not open a window.
            c.arg("--background");
        }
        let start = Instant::now();
        let code = match c.spawn() {
            Ok(mut child) => loop {
                let mut got = 0;
                // SAFETY: waits for one of the signals blocked above.
                unsafe { libc::sigwait(&signals, &mut got) };
                if got != libc::SIGCHLD {
                    // SAFETY: the child has not been waited for, so its number is still its own.
                    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
                    let _ = child.wait();
                    return 0;
                }
                if let Ok(Some(s)) = child.try_wait() {
                    break s.code();
                }
            },
            Err(_) => None,
        };
        match code {
            Some(0) => return 0,
            Some(AGAIN) => {
                (crashes, again) = (0, true);
                continue;
            }
            _ => {}
        }
        crashes = if start.elapsed() > Duration::from_secs(60) { 1 } else { crashes + 1 };
        crate::debug(|| format!("ended with {code:?}, {crashes} in a row"));
        if crashes == 2 && root.is_some_and(|r| go_back(&r)) {
            crashes = 0;
        } else if crashes > 3 {
            return 1;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Removes everything an install by script has added, and everything Spee has stored.
pub fn uninstall() {
    let Some(data) = data_home() else { return };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    crate::ask_running("Quit", &());
    // Give it a moment to put the desktop's settings back.
    std::thread::sleep(Duration::from_millis(700));
    crate::oldkeys::remove_gnome();
    crate::kwin::clear_setting();
    crate::sublime::remove();
    crate::languages::remove_all();
    let _ = autostart().map(std::fs::remove_file);
    if let Some(d) = crate::state_dir() {
        let _ = std::fs::remove_dir_all(d);
    }
    if root().is_none() {
        return println!("Spee's settings are removed. Remove the program itself with your package manager: sudo apt remove spee, or on Fedora sudo dnf remove spee");
    }
    for f in [
        data.join("applications/org.spee.Spee.desktop"),
        data.join("applications/org.spee.InputMethod.desktop"),
        home.join(".local/bin/spee"),
    ] {
        let _ = std::fs::remove_file(f);
    }
    // One folder of icons for each size.
    for size in std::fs::read_dir(data.join("icons/hicolor")).into_iter().flatten().flatten().map(|d| d.path()) {
        for f in ["org.spee.Spee.png", "org.spee.Spee.svg", "org.spee.Spee-symbolic.svg"] {
            let _ = std::fs::remove_file(size.join("apps").join(f));
        }
        // Only if nothing else is in it.
        let _ = std::fs::remove_dir(size.join("apps")).and_then(|_| std::fs::remove_dir(size));
    }
    match std::fs::remove_dir_all(data.join("spee")) {
        Ok(()) => println!("Spee is removed."),
        Err(e) => println!("Couldn't remove {}: {e}", data.join("spee").display()),
    }
}
