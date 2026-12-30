//! The speech engine with a public recording: every word arrives, whatever the size of the pieces, and in time.
//! Needs the models: tools/fetch-models.sh

use std::time::Instant;
use tinyasr::{Event, Models, Options, Session};

const TEXT: &str = "and so my fellow americans ask not what your country can do for you ask what you can do for your country";

fn recording() -> Vec<f32> {
    let b = std::fs::read("tests/fixtures/jfk.wav").unwrap();
    assert_eq!(b[22..28], [1, 0, 0x80, 0x3e, 0, 0], "16 kHz mono");
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect()
}

fn models() -> Models {
    let mut m = Models::load_file("models/en-ru-uk.tzf", "models/silero_vad.onnx").expect("run tools/fetch-models.sh first");
    m.set_threads(2);
    m
}

fn hear(m: &Models, pcm: &[f32], piece: usize, low_cpu: bool) -> String {
    let mut s = Session::new(m, "en", Options { low_cpu, ..Default::default() }).unwrap();
    let mut events: Vec<Event> = pcm.chunks(piece).flat_map(|c| s.push(c)).collect();
    events.extend(s.finish());
    text(events)
}

fn text(events: Vec<Event>) -> String {
    let mut words = vec![];
    for e in events {
        match e {
            Event::Commit(w) => words.extend(w),
            Event::Replace(w) => words = w,
            _ => {}
        }
    }
    let t: String = words.iter().map(|w| if w.join { w.text.clone() } else { format!(" {}", w.text) }).collect();
    t.to_lowercase().chars().filter(|c| c.is_alphabetic() || c.is_whitespace()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn every_word_arrives() {
    let (m, pcm) = (models(), recording());
    for (piece, low) in [(160, false), (8000, false), (pcm.len(), false), (8000, true)] {
        let t = Instant::now();
        assert_eq!(hear(&m, &pcm, piece, low), TEXT, "pieces of {piece}, fast mode {low}");
        println!("pieces of {piece}, fast mode {low}: {:.1} times faster than speech", pcm.len() as f64 / 16e3 / t.elapsed().as_secs_f64());
    }
}

/// Three of 90 timings lost "ask": the engine cut between the sentences, and a later pass placed the word just before
/// the cut. The clock is a pretended one, so the engine looks at the same moments on every computer.
#[test]
fn next_sentence_keeps_its_first_word() {
    use std::{cell::Cell, rc::Rc};
    let m = models();
    let pcm = [vec![0.0; 9591], recording()].concat();
    let asked = Rc::new(Cell::new(0));
    let a = asked.clone();
    // For each piece the engine reads the clock twice around its first pass and twice around the second, which
    // seems to take 0.2 s.
    let clock = move || {
        a.set(a.get() + 1);
        if a.get() % 4 == 0 { 0.2 } else { 0.0 }
    };
    let mut s = Session::new(&m, "en", Options { clock: Some(Box::new(clock)), ..Default::default() }).unwrap();
    let mut events = vec![];
    for c in pcm.chunks(640) {
        asked.set(0);
        events.extend(s.push(c));
    }
    events.extend(s.finish());
    assert_eq!(text(events), TEXT);
}

#[test]
fn stopping_mid_word_loses_nothing_before_it() {
    let (m, pcm) = (models(), recording());
    let t = hear(&m, &pcm[..16_000 * 25 / 10], 8000, false);
    assert!(t.starts_with("and so my fellow"), "{t}");
}

#[test]
fn silence_gives_no_words() {
    assert_eq!(hear(&models(), &vec![0.0; 16_000 * 5], 8000, false), "");
}

#[test]
fn damaged_models_are_reported() {
    let d = std::env::temp_dir().join("spee-damaged.tzf");
    let b = std::fs::read("models/en-ru-uk.tzf").unwrap();
    std::fs::write(&d, &b[..b.len() / 2]).unwrap();
    let r = std::panic::catch_unwind(|| Models::load_file(&d, "models/silero_vad.onnx").is_ok());
    assert!(!matches!(r, Ok(true)), "half a model must not load");
    let _ = std::fs::remove_file(d);
}

/// Real speech in the other languages, once tests/fetch-languages.py has fetched it. Prints what was heard, because only
/// a person can judge it, and fails when a language is mostly wrong.
fn languages(part: usize) {
    let table = std::fs::read_to_string("languages.tsv").unwrap();
    let list = std::fs::read_to_string("tests/samples.txt").unwrap();
    let letters = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<Vec<_>>();
    let mut bad = vec![];
    for (name, code) in list.lines().map(|l| l.split_once(' ').unwrap()).skip(part).step_by(8) {
        let file = table.lines().filter_map(|l| l.split('\t').collect::<Vec<_>>().try_into().ok()).find(|r: &[&str; 4]| r[2] == code).unwrap()[3];
        let model = if file == "en-ru-uk" { format!("models/{file}.tzf") } else { format!("tests/run/languages/{file}.tzf") };
        if !std::path::Path::new(&format!("tests/run/samples/{name}-2.txt")).exists() || !std::path::Path::new(&model).exists() {
            continue;
        }
        let mut m = Models::load_file(model, "models/silero_vad.onnx").unwrap();
        m.set_threads(1);
        let (mut wrong, mut all, mut out) = (0, 0, String::new());
        for k in 0..2 {
            let b = std::fs::read(format!("tests/run/samples/{name}-{k}.wav")).unwrap();
            let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
            let pcm: Vec<f32> = match b[20] {
                3 => b[at..].chunks_exact(4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]])).collect(),
                _ => b[at..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect(),
            };
            let mut s = Session::new(&m, code, Options::default()).unwrap();
            let mut events: Vec<Event> = pcm.chunks(4000).flat_map(|c| s.push(c)).collect();
            events.extend(s.finish());
            let mut words = vec![];
            for e in events {
                match e {
                    Event::Commit(w) => words.extend(w),
                    Event::Replace(w) => words = w,
                    _ => {}
                }
            }
            let heard: String = words.iter().map(|w| if w.join { w.text.clone() } else { format!(" {}", w.text) }).collect();
            // Said by nobody: the model's guess at the silence after the sentence.
            assert!(!heard.ends_with("はい。") && !heard.ends_with("Hvala."), "{heard}");
            let said = std::fs::read_to_string(format!("tests/run/samples/{name}-{k}.txt")).unwrap();
            let (a, b) = (letters(&heard), letters(&said));
            let mut row: Vec<usize> = (0..=b.len()).collect();
            for (i, x) in a.iter().enumerate() {
                let mut last = std::mem::replace(&mut row[0], i + 1);
                for j in 0..b.len() {
                    let cost = (last + usize::from(*x != b[j])).min(row[j] + 1).min(row[j + 1] + 1);
                    last = std::mem::replace(&mut row[j + 1], cost);
                }
            }
            wrong += row[b.len()];
            all += b.len();
            out += &format!("{code} heard:{heard}\n{code} said:  {said}\n");
        }
        let share = 100 * wrong / all;
        println!("{out}{code}: {share}% of the letters differ");
        if share > 35 {
            bad.push(code);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn languages_1() {
    languages(0);
}

#[test]
fn languages_2() {
    languages(1);
}

#[test]
fn languages_3() {
    languages(2);
}

#[test]
fn languages_4() {
    languages(3);
}

#[test]
fn languages_5() {
    languages(4);
}

#[test]
fn languages_6() {
    languages(5);
}

#[test]
fn languages_7() {
    languages(6);
}

#[test]
fn languages_8() {
    languages(7);
}
