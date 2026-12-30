//! The languages: which there are, which one is chosen, and fetching and removing their models. English, Russian and
//! Ukrainian come with Spee. The others are downloaded when the user picks them, and used only if they are exactly the
//! files named in languages.tsv.

use crate::{update, Msg};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Arc, LazyLock};
use std::time::Duration;

/// The same models at a fixed revision, published by the engine's authors.
const FROM: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";

#[derive(Debug)]
pub struct Language {
    pub name: &'static str,
    /// What its speakers call it.
    pub own: &'static str,
    /// Its code in the model.
    pub code: &'static str,
    /// Several languages can share a model.
    pub file: &'static str,
    /// Size of the download, or 0 if it comes with Spee.
    pub size: u64,
    sum: &'static str,
}

impl PartialEq for Language {
    fn eq(&self, other: &Language) -> bool {
        self.code == other.code
    }
}

/// English first, then by name.
pub static ALL: LazyLock<Vec<Language>> = LazyLock::new(|| {
    let lines = include_str!("../languages.tsv").lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split('\t').collect()).collect();
    let file = |n: &str| rows.iter().find(|r| r.len() == 3 && r[0] == n).map_or((0, ""), |r| (r[1].parse().expect("a size"), r[2]));
    let language = |r: &Vec<&'static str>| Language { name: r[0], own: r[1], code: r[2], file: r[3], size: file(r[3]).0, sum: file(r[3]).1 };
    rows.iter().filter(|r| r.len() == 4).map(language).collect()
});

fn folder() -> Option<PathBuf> {
    Some(crate::install::data_home()?.join("spee/languages"))
}

fn setting() -> Option<PathBuf> {
    Some(crate::state_dir()?.join("language"))
}

/// The language chosen last, or English.
pub fn chosen() -> &'static Language {
    let code = setting().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    ALL.iter().find(|l| l.code == code.trim()).unwrap_or(&ALL[0])
}

impl Language {
    pub fn choose(&self) {
        let Some(f) = setting() else { return };
        let r = std::fs::create_dir_all(f.parent().expect("has a folder")).and_then(|_| std::fs::write(f, self.code));
        crate::debug(|| format!("language {}: {r:?}", self.code));
    }

    pub fn comes_with_spee(&self) -> bool {
        self.size == 0
    }

    /// Where its model is. `models` is the folder of those that come with Spee.
    pub fn path(&self, models: &Path) -> PathBuf {
        let name = format!("{}.tzf", self.file);
        if self.comes_with_spee() { models.join(name) } else { folder().unwrap_or_default().join(name) }
    }

    /// The package with fonts for it, on Debian and Ubuntu.
    pub fn fonts(&self) -> &'static str {
        if matches!(self.file, "zh" | "yue" | "ja" | "ko") { "fonts-noto-cjk" } else { "fonts-noto-core" }
    }

    pub fn installed(&self) -> bool {
        self.comes_with_spee() || self.path(Path::new("")).exists()
    }

    /// Removes the model, and with it every language that shares it.
    pub fn remove(&self) {
        if !self.comes_with_spee() {
            let _ = std::fs::remove_file(self.path(Path::new("")));
        }
    }
}

/// Removes every downloaded model.
pub fn remove_all() {
    if let Some(d) = folder() {
        let _ = std::fs::remove_dir_all(&d);
        // Only if nothing else is in it.
        let _ = std::fs::remove_dir(d.parent().expect("has a parent"));
    }
}

/// Removes what a download that was cut off left behind.
pub fn tidy() {
    for f in folder().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|f| f.path()) {
        if f.extension().is_some_and(|e| e == "part" || e == "gz") {
            let _ = std::fs::remove_file(f);
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// The share that has arrived, 0 to 1.
    Got(f32),
    Done,
    Failed,
}

/// Fetches a model in the background. Setting the flag stops it without a further message.
pub fn download(l: &'static Language, tx: Sender<Msg>) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let from = std::env::var("SPEE_LANGUAGES_FROM").unwrap_or(FROM.into());
        let Some(d) = folder() else { return };
        // Its own name, so a stopped download cannot touch the files of one started right after it.
        let gz = d.join(format!("{}-{:?}.gz", l.file, std::thread::current().id()));
        let r = fetch(l, &from, &gz, &stopped, &tx);
        let _ = std::fs::remove_file(&gz);
        let _ = std::fs::remove_file(gz.with_extension("part"));
        crate::debug(|| format!("download of {}: {r:?}, stopped {}", l.file, stopped.load(Relaxed)));
        if !stopped.load(Relaxed) {
            let _ = tx.send(Msg::Download(l, if r.is_ok() { Step::Done } else { Step::Failed }));
        }
    });
    stop
}

fn fetch(l: &'static Language, from: &str, gz: &Path, stop: &AtomicBool, tx: &Sender<Msg>) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(gz.parent().expect("has a folder"))?;
    let mut c = update::downloader(&format!("{from}/{}.tzf.gz", l.file), gz, l.size)?;
    let done = loop {
        if let Some(s) = c.try_wait()? {
            break s;
        }
        if stop.load(Relaxed) {
            let _ = c.kill();
            let _ = c.wait();
            return Err("stopped".into());
        }
        let got = std::fs::metadata(gz).map_or(0, |m| m.len());
        let _ = tx.send(Msg::Download(l, Step::Got((got as f32 / l.size as f32).min(1.0))));
        std::thread::sleep(Duration::from_millis(200));
    };
    if !done.success() {
        return Err("could not download it".into());
    }
    let sum = Command::new("sha256sum").arg(gz).output()?.stdout;
    if !sum.starts_with(l.sum.as_bytes()) {
        return Err("it is not the expected file".into());
    }
    let part = gz.with_extension("part");
    let out = std::fs::File::create(&part)?;
    if !Command::new("gzip").arg("-dc").arg(gz).stdin(Stdio::null()).stdout(out.try_clone()?).status()?.success() {
        return Err("could not unpack it".into());
    }
    // After a power cut the name must not point to half a file.
    out.sync_all()?;
    if stop.load(Relaxed) {
        return Err("stopped".into());
    }
    Ok(std::fs::rename(part, l.path(Path::new("")))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_complete() {
        assert_eq!((ALL.len(), ALL[0].code), (92, "en"));
        for (i, l) in ALL.iter().enumerate() {
            assert!(l.comes_with_spee() == (l.file == "en-ru-uk") && (l.comes_with_spee() || l.sum.len() == 64), "{l:?}");
            assert!(ALL[..i].iter().all(|o| o.code != l.code && o.name != l.name), "{l:?} is there twice");
        }
    }
}
