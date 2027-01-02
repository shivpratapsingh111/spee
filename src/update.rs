//! Updates for installs by script: once a day, and when its window opens, Spee asks GitHub for the newest version and
//! sends nothing else. An update counts only with a valid signature that names this very version and kind of processor.
//! Copies from a package only look when the user asks, and only say what they found.

use crate::{install, Msg};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// Both can be set when building, for tests.
const KEY: Option<&str> = option_env!("SPEE_UPDATE_KEY");
const FROM: &str = match option_env!("SPEE_UPDATE_FROM") {
    Some(u) => u,
    None => "https://github.com/shivpratapsingh111/spee/releases/latest/download",
};
const FIRST: Duration = Duration::from_secs(if option_env!("SPEE_UPDATE_FROM").is_some() { 3 } else { 300 });
pub const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
pub const VERSION: &str = match option_env!("SPEE_TEST_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// Where people download Spee.
pub const PAGE: &str = "https://github.com/shivpratapsingh111/spee/releases/latest";

type R<T> = Result<T, Box<dyn std::error::Error>>;

/// What Spee knows about newer versions, for its window.
#[derive(Clone, Debug, PartialEq)]
pub enum Newer {
    /// Nobody has looked yet.
    Unknown,
    Looking,
    Latest,
    Is(String),
    Installing,
    /// In place; it runs from the next start on.
    Installed,
    Failed,
}

/// One at a time: they share a folder.
static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn key() -> Option<String> {
    let k = KEY.unwrap_or(include_str!("../build/spee.pub"));
    k.lines().last().map(str::trim).filter(|k| !k.is_empty()).map(String::from)
}

/// Checks now and then, for as long as Spee runs.
pub fn watch(tx: Sender<Msg>) {
    let (Some(root), Some(key)) = (install::root(), key()) else { return };
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            if !root.join("no-updates").exists() {
                match check(&root, &key) {
                    Ok(true) => {
                        // Spee decides when it is a good moment.
                        while tx.send(Msg::Updated).is_ok() {
                            std::thread::sleep(HOUR);
                        }
                        return;
                    }
                    r => {
                        if let Ok(false) = r {
                            let _ = tx.send(Msg::Newer(Newer::Latest));
                        }
                        crate::debug(|| format!("update: {r:?}"))
                    }
                }
            }
            std::thread::sleep(DAY);
        }
    });
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut n = v.split('.').map(|p| p.parse().ok());
    let r = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(r)
}

/// Starts a download with the system's own tools, so Spee itself contains no network code.
pub fn downloader(url: &str, to: &Path, most: u64) -> std::io::Result<Child> {
    let mut curl = Command::new("curl");
    curl.args(["-fsSL", "--connect-timeout", "20", "--speed-time", "60", "--speed-limit", "100", "--max-time", "900", "--max-filesize", &most.to_string(), "-A", "spee", "-o"]).arg(to).arg(url);
    let mut wget = Command::new("wget");
    wget.args(["-q", "--timeout=60", "-U", "spee", "-O"]).arg(to).arg(url);
    let start = |c: &mut Command| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    start(&mut curl).or_else(|_| start(&mut wget))
}

fn fetch(name: &str, to: &Path, most: u64) -> R<()> {
    let done = downloader(&format!("{FROM}/{name}"), to, most)?.wait()?.success();
    if !done || std::fs::metadata(to)?.len() > most {
        return Err(format!("could not download {name}").into());
    }
    Ok(())
}

/// The newest version, if it is newer than this one.
pub fn newest() -> R<Option<String>> {
    let f = crate::state_dir().ok_or("no home folder")?.join(format!("newest-{}", std::process::id()));
    std::fs::create_dir_all(f.parent().expect("has a folder"))?;
    let new = fetch("version", &f, 100).and_then(|_| Ok(std::fs::read_to_string(&f)?.trim().to_string()));
    let _ = std::fs::remove_file(&f);
    let new = new?;
    Ok((numbers(&new).ok_or("not a version")? > numbers(VERSION).ok_or("not a version")?).then_some(new))
}

/// Whether this copy can replace itself. Packages are updated by their system.
pub fn can_install() -> bool {
    install::root().is_some() && key().is_some()
}

/// Installs the newest version now, because the user asked. True if there was one.
pub fn install() -> R<bool> {
    let (Some(root), Some(key)) = (install::root(), key()) else { return Err("this copy is updated by its package".into()) };
    // Whoever asks by hand may try again a version that once did not start.
    let _ = std::fs::remove_file(root.join("bad"));
    check(&root, &key)
}

/// Looks for a newer version, for the window.
pub fn look(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let r = newest();
        crate::debug(|| format!("newest version: {r:?}"));
        let _ = tx.send(Msg::Newer(match r {
            Ok(Some(v)) => Newer::Is(v),
            Ok(None) => Newer::Latest,
            Err(_) => Newer::Failed,
        }));
    });
}

/// Installs the newest version, for the window.
pub fn install_now(tx: Sender<Msg>) {
    std::thread::spawn(move || {
        let r = install();
        crate::debug(|| format!("update by hand: {r:?}"));
        let _ = tx.send(Msg::Newer(match r {
            Ok(true) => Newer::Installed,
            Ok(false) => Newer::Latest,
            Err(_) => Newer::Failed,
        }));
    });
}

/// Installs a newer version if there is one. It runs from the next start on.
fn check(root: &Path, key: &str) -> R<bool> {
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    // Another check may have installed it meanwhile.
    if root.join("current").canonicalize().ok().and_then(|c| Some(numbers(c.file_name()?.to_str()?)? > numbers(VERSION)?)) == Some(true) {
        return Ok(true);
    }
    let tmp = root.join("download");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let r = install_newer(root, key, &tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn install_newer(root: &Path, key: &str, tmp: &Path) -> R<bool> {
    fetch("version", &tmp.join("version"), 100)?;
    let new = std::fs::read_to_string(tmp.join("version"))?.trim().to_string();
    if numbers(&new).ok_or("not a version")? <= numbers(VERSION).ok_or("not a version")? {
        return Ok(false);
    }
    if std::fs::read_to_string(root.join("bad")).is_ok_and(|b| b.trim() == new) {
        return Err(format!("{new} did not start before").into());
    }
    let arch = std::env::consts::ARCH;
    let name = format!("spee-{arch}.tar.gz");
    fetch(&name, &tmp.join("a"), 200 << 20)?;
    fetch(&format!("{name}.minisig"), &tmp.join("s"), 4096)?;
    let signature = minisign_verify::Signature::decode(&std::fs::read_to_string(tmp.join("s"))?)?;
    minisign_verify::PublicKey::from_base64(key)?.verify(&std::fs::read(tmp.join("a"))?, &signature, false)?;
    // The signature covers this comment too, so an old signed version cannot pass as a new one.
    if signature.trusted_comment() != format!("spee {new} {arch}") {
        return Err("the signature is for something else".into());
    }
    let out = tmp.join("new");
    std::fs::create_dir(&out)?;
    if !Command::new("tar").arg("-xzf").arg(tmp.join("a")).arg("-C").arg(&out).args(["--strip-components=1", "--no-same-owner"]).status()?.success() {
        return Err("could not unpack".into());
    }
    let said = Command::new(out.join("spee")).arg("--version").output()?.stdout;
    if String::from_utf8_lossy(&said).trim() != format!("spee {new}") {
        return Err("the new version does not run here".into());
    }
    let to = root.join("versions").join(&new);
    let _ = std::fs::remove_dir_all(&to);
    std::fs::rename(&out, &to)?;
    // After a power cut the files must be there before anything points to them.
    sync(&to)?;
    let now = root.join("current").canonicalize()?;
    install::point(root, "previous", &now)?;
    install::point(root, "current", &to)?;
    sync(root)?;
    // Only these two are kept.
    for d in std::fs::read_dir(root.join("versions"))?.flatten().map(|d| d.path()).filter(|d| *d != to && *d != now) {
        let _ = std::fs::remove_dir_all(d);
    }
    crate::debug(|| format!("updated to {new}"));
    Ok(true)
}

/// Writes everything on this file system to the disk.
fn sync(at: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let d = std::fs::File::open(at)?;
    // SAFETY: the descriptor is open for the whole call.
    if unsafe { libc::syncfs(d.as_raw_fd()) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::numbers;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert_eq!(numbers("1.2.3"), Some([1, 2, 3]));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "../../x"] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
    }
}
