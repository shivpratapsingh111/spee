//! The state machine of SPEC.md section 2. It has no desktop, audio or clock access: everything arrives as an
//! `In` with the current time, and leaves as an `Out`.

/// A recognised word. Times are seconds from the start of the dictation.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f32,
    pub end: f32,
    /// Written without a space before it.
    pub join: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum In {
    /// The shortcut went down. Desktops repeat this while it is held.
    KeyDown,
    KeyUp,
    Cancel,
    /// The first sound arrived from the microphone.
    MicReady,
    MicMissing,
    MicLost,
    MicMuted(bool),
    /// Voice detection, about 30 times a second.
    Voice { at: f32, speaking: bool },
    /// The engine's estimate that the sentence ending at `at` is complete.
    SentenceEnd { at: f32, p: f32 },
    /// All words so far; the first `sure` of them will not change.
    Words { words: Vec<Word>, sure: usize },
    /// The engine is alive and working through the audio.
    Progress,
    Final(Vec<Word>),
    EngineFailed,
    ModelDamaged,
    PasswordField,
    /// The user typed, so this text, shown until then, became permanent.
    Typed(String),
    /// Suspend or screen lock.
    Leaving,
    /// Awake and unlocked again.
    Back,
    Inserted(bool),
    /// Show the shortcut once, on the very first start.
    Welcome,
    Tick,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Open the microphone, start a recognition session and take over the text field.
    Start,
    RetryMic,
    /// Stop recording and ask the engine for the final text.
    Finish,
    /// Drop everything belonging to this dictation.
    Abort,
    /// Show these words as provisional; the first `sure` bytes will not change.
    Live { text: String, sure: usize },
    Insert(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    NotInserted,
    Password,
    NoMic,
    MicLost,
    EngineFailed,
    ModelDamaged,
}

/// What the strip should show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Hidden,
    /// Once, on the very first start.
    Welcome,
    StartingMic,
    Listening,
    Held,
    Muted,
    /// Share of the countdown that is left, 0 to 1.
    /// The share that is left, and the whole seconds.
    Countdown(f32, u8),
    Finishing,
    Problem(Problem),
}

const TAP: f64 = 0.4;
/// GNOME sends no release when Super goes up before Z. Then the repeats stop, or never start.
const REPEAT_GAP: f64 = 0.3;
const REPEAT_START: f64 = 1.0;
const MIC_WAIT: f64 = 3.0;
const NO_SPEECH: f32 = 6.0;
const MUTED_CLOSE: f64 = 10.0;
const PROBLEM: f64 = 10.0;
const STALLED: f64 = 10.0;
const INSERT_WAIT: f64 = 8.0;
const LONGEST: f64 = 30.0 * 60.0;
/// Silence at which the countdown starts and ends, after a complete sentence and mid-thought.
const COMPLETE: (f32, f32) = (1.0, 2.0);
const THINKING: (f32, f32) = (3.0, 5.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Starting { retried: bool },
    Listening,
    Finishing,
    Inserting,
    Problem(Problem),
    Welcome,
}

#[derive(Default)]
struct Key {
    down: bool,
    at: f64,
    last: f64,
    repeats: bool,
    /// This press started the dictation, so its release can end it.
    starts: bool,
}

pub struct Core {
    state: State,
    since: f64,
    /// Asleep or locked, so nobody can read a message.
    away: bool,
    began: f64,
    key: Key,
    words: Vec<Word>,
    sure: usize,
    /// Words before this time are already permanent in the app.
    cut: f32,
    at: f32,
    spoke: bool,
    speech_end: f32,
    sentence: Option<(f32, f32)>,
    muted: Option<f64>,
    progress: f64,
    then: Option<Problem>,
    again: bool,
    last: String,
}

impl Core {
    pub fn new() -> Core {
        Core {
            state: State::Idle,
            since: 0.0,
            away: false,
            began: 0.0,
            key: Key::default(),
            words: vec![],
            sure: 0,
            cut: 0.0,
            at: 0.0,
            spoke: false,
            speech_end: 0.0,
            sentence: None,
            muted: None,
            progress: 0.0,
            then: None,
            again: false,
            last: String::new(),
        }
    }

    /// The last text, inserted or cancelled. Kept in memory only.
    pub fn last(&self) -> &str {
        &self.last
    }

    /// Whether words could still be lost if the computer slept now.
    pub fn busy(&self) -> bool {
        !matches!(self.state, State::Idle | State::Problem(_) | State::Welcome)
    }

    pub fn idle(&self) -> bool {
        self.state == State::Idle && !self.key.down
    }

    pub fn key_down(&self) -> bool {
        self.key.down
    }

    fn recording(&self) -> bool {
        matches!(self.state, State::Starting { .. } | State::Listening)
    }

    fn held(&self, now: f64) -> bool {
        self.key.down && self.key.starts && now - self.key.at >= TAP
    }

    fn go(&mut self, now: f64, s: State) {
        self.state = s;
        self.since = now;
    }

    fn silence(&self) -> f32 {
        if self.spoke { self.at - self.speech_end } else { 0.0 }
    }

    /// Where the countdown runs, by whether the sentence sounded complete at the latest pause.
    fn window(&self) -> (f32, f32) {
        let complete = self.sentence.is_some_and(|(at, p)| p > 0.5 && at >= self.speech_end - 0.1);
        if complete { COMPLETE } else { THINKING }
    }

    pub fn view(&self, now: f64) -> View {
        match self.state {
            State::Idle | State::Inserting => View::Hidden,
            State::Starting { .. } if now - self.since > 0.3 => View::StartingMic,
            State::Starting { .. } => View::Listening,
            State::Listening if self.muted.is_some() => View::Muted,
            State::Listening if self.held(now) => View::Held,
            State::Listening => {
                let (from, to) = self.window();
                let s = self.silence();
                if s >= from { View::Countdown(((to - s) / (to - from)).clamp(0.0, 1.0), (to - s).ceil().max(1.0) as u8) } else { View::Listening }
            }
            State::Finishing if now - self.since > 0.3 => View::Finishing,
            State::Finishing => View::Listening,
            State::Problem(p) => View::Problem(p),
            State::Welcome => View::Welcome,
        }
    }

    pub fn handle(&mut self, now: f64, ev: In) -> Vec<Out> {
        let mut out = vec![];
        self.step(now, ev, &mut out);
        out
    }

    fn step(&mut self, now: f64, ev: In, out: &mut Vec<Out>) {
        match ev {
            In::KeyDown => {
                let gap = now - self.key.last;
                self.key.last = now;
                if self.key.down && gap < REPEAT_START {
                    self.key.repeats = true;
                    return;
                }
                self.key = Key { down: true, at: now, last: now, repeats: false, starts: false };
                self.press(now, out);
            }
            In::KeyUp => self.release(now, now, out),
            In::Cancel => {
                if self.recording() || self.state == State::Finishing {
                    self.keep(&self.words.clone());
                    out.push(Out::Abort);
                    self.go(now, State::Idle);
                } else if matches!(self.state, State::Problem(_) | State::Welcome) {
                    self.go(now, State::Idle);
                }
            }
            In::MicReady => {
                if matches!(self.state, State::Starting { .. }) {
                    self.go(now, State::Listening);
                    self.progress = now;
                }
            }
            In::MicMissing => {
                if let State::Starting { retried } = self.state {
                    if retried {
                        self.problem(now, Problem::NoMic, out);
                    } else {
                        self.go(now, State::Starting { retried: true });
                        out.push(Out::RetryMic);
                    }
                }
            }
            In::MicLost => {
                if self.recording() {
                    self.then = Some(Problem::MicLost);
                    self.finish(now, out);
                }
            }
            In::MicMuted(m) => {
                if !m {
                    self.muted = None;
                } else if self.recording() && self.muted.is_none() {
                    self.muted = Some(now);
                }
            }
            In::Voice { at, speaking } => {
                self.at = at;
                if speaking {
                    self.spoke = true;
                    self.speech_end = at;
                }
                self.silence_rules(now, out);
            }
            In::SentenceEnd { at, p } => self.sentence = Some((at, p)),
            In::Words { words, sure } => {
                self.progress = now;
                if self.recording() || self.state == State::Finishing {
                    self.words = words;
                    self.sure = sure;
                    let text = self.text(&self.words);
                    let sure = self.text(&self.words[..self.sure.min(self.words.len())]).len();
                    out.push(Out::Live { text, sure });
                }
            }
            In::Progress => self.progress = now,
            In::Final(words) => {
                if self.state == State::Finishing {
                    self.words = words;
                    self.insert(now, out);
                }
            }
            In::EngineFailed => self.engine_failed(now, out),
            In::ModelDamaged => {
                if self.recording() || self.state == State::Finishing {
                    self.problem(now, Problem::ModelDamaged, out);
                }
            }
            In::PasswordField => {
                // Only at the start. Later, the words so far must survive a visit to a password field.
                if self.recording() && self.words.is_empty() {
                    self.problem(now, Problem::Password, out);
                }
            }
            In::Typed(shown) => {
                if self.recording() || self.state == State::Finishing {
                    self.keep(&self.words.clone());
                    // Newer words may have arrived in the meantime, so count what was really shown.
                    let n = count(&shown);
                    let last = (1..=self.words.len()).find(|k| count(&self.text(&self.words[..*k])) >= n);
                    // The next word starts after the middle of the last permanent one, however it is revised.
                    if let Some(w) = last.or(self.words.len().checked_sub(1)).and_then(|k| self.words.get(k.max(1) - 1)) {
                        self.cut = (w.start + w.end) / 2.0;
                    }
                }
            }
            In::Back => {
                self.away = false;
                // The message waited for the user.
                if let State::Problem(_) = self.state {
                    self.since = now;
                }
            }
            In::Leaving => {
                self.away = true;
                if self.recording() {
                    self.finish(now, out);
                }
            }
            In::Inserted(ok) => {
                if self.state == State::Inserting {
                    let p = if ok { self.then.take() } else { Some(Problem::NotInserted) };
                    self.go(now, p.map_or(State::Idle, State::Problem));
                    // A message about the text goes first. Starting would hide it, and the next text could replace this one.
                    if std::mem::take(&mut self.again) && p.is_none() {
                        self.start(now, out);
                    }
                }
            }
            In::Welcome => {
                if self.state == State::Idle {
                    self.go(now, State::Welcome);
                }
            }
            In::Tick => self.tick(now, out),
        }
    }

    fn press(&mut self, now: f64, out: &mut Vec<Out>) {
        match self.state {
            State::Idle | State::Problem(_) | State::Welcome => {
                self.key.starts = true;
                self.start(now, out);
            }
            State::Starting { .. } | State::Listening => self.finish(now, out),
            // The previous text is still on its way: start right after it.
            State::Finishing | State::Inserting => {
                self.key.starts = true;
                self.again = true;
            }
        }
    }

    /// The key went up at `at`; `now` can be later when the release had to be guessed.
    fn release(&mut self, now: f64, at: f64, out: &mut Vec<Out>) {
        let held = self.key.starts && at - self.key.at >= TAP;
        self.key.down = false;
        self.key.starts = false;
        if held && self.again {
            self.again = false;
        } else if held && self.recording() {
            self.finish(now, out);
        }
    }

    fn start(&mut self, now: f64, out: &mut Vec<Out>) {
        self.words.clear();
        self.sure = 0;
        self.cut = 0.0;
        self.at = 0.0;
        self.spoke = false;
        self.speech_end = 0.0;
        self.sentence = None;
        self.muted = None;
        self.then = None;
        self.again = false;
        self.began = now;
        self.progress = now;
        self.go(now, State::Starting { retried: false });
        out.push(Out::Start);
    }

    fn finish(&mut self, now: f64, out: &mut Vec<Out>) {
        self.muted = None;
        self.progress = now;
        self.go(now, State::Finishing);
        out.push(Out::Finish);
    }

    fn insert(&mut self, now: f64, out: &mut Vec<Out>) {
        let words = std::mem::take(&mut self.words);
        let text = self.text(&words);
        if text.is_empty() {
            out.push(Out::Abort);
            let p = self.then.take();
            self.go(now, p.map_or(State::Idle, State::Problem));
            if std::mem::take(&mut self.again) && p.is_none() {
                self.start(now, out);
            }
            return;
        }
        self.keep(&words);
        self.go(now, State::Inserting);
        out.push(Out::Insert(close(text)));
    }

    fn problem(&mut self, now: f64, p: Problem, out: &mut Vec<Out>) {
        out.push(Out::Abort);
        self.go(now, State::Problem(p));
    }

    fn engine_failed(&mut self, now: f64, out: &mut Vec<Out>) {
        if self.recording() || self.state == State::Finishing {
            self.then = Some(Problem::EngineFailed);
            if self.recording() {
                out.push(Out::Finish);
            }
            self.insert(now, out);
        }
    }

    fn silence_rules(&mut self, now: f64, out: &mut Vec<Out>) {
        if self.state != State::Listening || self.key.down && self.key.starts {
            return;
        }
        if !self.spoke {
            if self.at >= NO_SPEECH && self.muted.is_none() {
                // Voice detection can miss quiet speech, so recognised words still count.
                if self.words.is_empty() {
                    out.push(Out::Abort);
                    self.go(now, State::Idle);
                } else {
                    self.finish(now, out);
                }
            }
        } else if self.silence() >= self.window().1 {
            self.finish(now, out);
        }
    }

    fn tick(&mut self, now: f64, out: &mut Vec<Out>) {
        if self.key.down {
            if self.key.repeats && now - self.key.last > REPEAT_GAP {
                self.release(now, self.key.last, out);
            } else if !self.key.repeats && now - self.key.at > REPEAT_START {
                // Either a tap whose release was not reported, or key repeat is off. Treat it as a tap, but still
                // accept a real release later.
                self.key.down = false;
            }
        }
        let waited = now - self.since;
        match self.state {
            State::Starting { .. } if waited > MIC_WAIT => self.step(now, In::MicMissing, out),
            State::Starting { .. } | State::Listening if now - self.began > LONGEST => self.finish(now, out),
            State::Listening if self.muted.is_some_and(|t| now - t > MUTED_CLOSE) => {
                self.muted = None;
                if self.words.is_empty() {
                    out.push(Out::Abort);
                    self.go(now, State::Idle);
                } else {
                    self.finish(now, out);
                }
            }
            State::Finishing if now - self.progress > STALLED => self.engine_failed(now, out),
            // The desktop never confirmed the paste.
            State::Inserting if waited > INSERT_WAIT => self.step(now, In::Inserted(false), out),
            State::Problem(_) | State::Welcome if waited > PROBLEM && !self.away => self.go(now, State::Idle),
            _ => {}
        }
    }

    fn keep(&mut self, words: &[Word]) {
        let t = join(words);
        if !t.is_empty() {
            self.last = t;
        }
    }

    /// The words that are not yet permanent in the app.
    fn text(&self, words: &[Word]) -> String {
        if self.cut == 0.0 {
            return join(words);
        }
        let from = words.iter().position(|w| w.start >= self.cut).unwrap_or(words.len());
        join(&words[from..])
    }
}

/// Whether the letter belongs to a script that is written without spaces between words: Thai, Lao, Burmese, Khmer,
/// Chinese and Japanese, with their punctuation.
fn dense(c: char) -> bool {
    matches!(c as u32, 0x0e00..=0x0eff | 0x1000..=0x109f | 0x1780..=0x17ff | 0x3000..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef | 0x20000..=0x3ffff)
}

/// Chinese and Japanese, which have no spaces even between sentences.
fn wide(c: char) -> bool {
    dense(c) && c as u32 >= 0x3000
}

/// Adds a space, so the next dictation joins on neatly, where the script uses spaces.
pub fn close(mut s: String) -> String {
    if !s.ends_with(wide) {
        s.push(' ');
    }
    s
}

/// The number of words, or letters where words are not separated.
fn count(s: &str) -> usize {
    ends(s).count()
}

/// Where each word ends, or each letter where words are not separated.
fn ends(s: &str) -> impl Iterator<Item = usize> + '_ {
    s.char_indices().filter_map(move |(i, c)| {
        let end = i + c.len_utf8();
        (!c.is_whitespace() && (dense(c) || s[end..].chars().next().is_none_or(|n| n.is_whitespace() || dense(n)))).then_some(end)
    })
}

/// What follows as many words as `before` has.
pub fn after<'a>(s: &'a str, before: &str) -> &'a str {
    match count(before) {
        0 => s,
        n => s[ends(s).nth(n - 1).unwrap_or(s.len())..].trim_start(),
    }
}

/// Words as text. Paragraph breaks arrive as words of their own. The engine adds "..." when it thinks the speaker was
/// cut off; the speaker did not say that.
fn join(words: &[Word]) -> String {
    let mut s = String::new();
    for w in words {
        if w.text.starts_with('\n') {
            s.push_str(&w.text);
            continue;
        }
        if !s.is_empty() && !w.join && !s.ends_with('\n') && !(s.ends_with(wide) && w.text.starts_with(wide)) {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    let t = s.trim();
    t.strip_suffix("...").or(t.strip_suffix('…')).unwrap_or(t).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_without_spaces() {
        assert_eq!(close("Hola.".into()), "Hola. ");
        assert_eq!(close("你好。".into()), "你好。");
        assert_eq!(close("สวัสดี".into()), "สวัสดี ");
        assert_eq!(close("नमस्ते।".into()), "नमस्ते। ");
        assert_eq!((count("And so  my"), count("今天 iPhone 很好。"), count("")), (3, 6, 0));
        assert_eq!(after("And so  my\n\nfellow Americans ", "and so my"), "fellow Americans ");
        assert_eq!(after("今天天气很好。", "今天天"), "气很好。");
        assert_eq!((after("And so", ""), after("And so ", "a b c d")), ("And so", ""));
        let w = |t: &str, join| Word { text: t.into(), start: 0.0, end: 0.0, join };
        assert_eq!(join(&[w("你好。", false), w("今", false), w("天", true)]), "你好。今天");
        assert_eq!(join(&[w("好", false), w("iPhone", false)]), "好 iPhone");
    }

    fn words(s: &str) -> Vec<Word> {
        s.split(' ')
            .enumerate()
            .map(|(i, t)| Word { text: t.into(), start: i as f32, end: i as f32 + 0.8, join: false })
            .collect()
    }

    /// Runs the machine with a clock that ticks every 50 ms.
    struct Sim {
        c: Core,
        t: f64,
        out: Vec<Out>,
    }
    impl Sim {
        fn new() -> Sim {
            Sim { c: Core::new(), t: 100.0, out: vec![] }
        }
        fn ev(&mut self, e: In) -> &mut Sim {
            let o = self.c.handle(self.t, e);
            self.out.extend(o);
            self
        }
        fn wait(&mut self, s: f64) -> &mut Sim {
            for _ in 0..(s / 0.05).round() as usize {
                self.t += 0.05;
                self.ev(In::Tick);
            }
            self
        }
        fn voice(&mut self, s: f64, speaking: bool) -> &mut Sim {
            for _ in 0..(s / 0.05).round() as usize {
                self.t += 0.05;
                let at = self.c.at + 0.05;
                self.ev(In::Voice { at, speaking }).ev(In::Tick);
            }
            self
        }
        fn tap(&mut self) -> &mut Sim {
            self.ev(In::KeyDown).wait(0.1).ev(In::KeyUp)
        }
        fn listening() -> Sim {
            let mut s = Sim::new();
            s.tap().ev(In::MicReady);
            assert_eq!(s.take(), [Out::Start]);
            s
        }
        fn say(&mut self, t: &str) -> &mut Sim {
            let w = words(t);
            self.voice(1.0, true).ev(In::Words { sure: w.len(), words: w })
        }
        fn pause(&mut self, p: f32) -> &mut Sim {
            let at = self.c.at + 0.24;
            self.ev(In::SentenceEnd { at, p })
        }
        fn take(&mut self) -> Vec<Out> {
            std::mem::take(&mut self.out).into_iter().filter(|o| !matches!(o, Out::Live { .. })).collect()
        }
        fn view(&self) -> View {
            self.c.view(self.t)
        }
    }

    #[test]
    fn tap_speak_tap() {
        let mut s = Sim::listening();
        s.say("hello there").tap();
        assert_eq!(s.take(), [Out::Finish]);
        s.ev(In::Final(words("Hello there...")));
        assert_eq!(s.take(), [Out::Insert("Hello there ".into())]);
        s.ev(In::Inserted(true));
        assert_eq!((s.view(), s.c.last()), (View::Hidden, "Hello there"));
        assert!(s.c.idle());
    }

    #[test]
    fn hold_and_release() {
        let mut s = Sim::new();
        s.ev(In::KeyDown).ev(In::MicReady).say("hello");
        assert_eq!(s.view(), View::Held);
        s.voice(0.2, false);
        s.ev(In::KeyUp);
        assert_eq!(s.take(), [Out::Start, Out::Finish]);
    }

    #[test]
    fn holding_ignores_silence() {
        let mut s = Sim::new();
        s.ev(In::KeyDown).ev(In::MicReady);
        for i in 0..200 {
            s.voice(0.05, i < 20).ev(In::KeyDown);
        }
        assert_eq!((s.take(), s.view()), (vec![Out::Start], View::Held));
    }

    #[test]
    fn release_guessed_from_repeats() {
        let mut s = Sim::new();
        s.ev(In::KeyDown).ev(In::MicReady).voice(0.5, true);
        for _ in 0..30 {
            s.ev(In::KeyDown).voice(0.05, true);
        }
        assert_eq!(s.take(), [Out::Start]);
        s.voice(0.4, true);
        assert_eq!(s.take(), [Out::Finish]);
    }

    #[test]
    fn tap_without_reported_release() {
        let mut s = Sim::new();
        s.ev(In::KeyDown).ev(In::MicReady).voice(3.0, true);
        assert_eq!((s.take(), s.view()), (vec![Out::Start], View::Listening));
        s.ev(In::KeyDown);
        assert_eq!(s.take(), [Out::Finish]);
    }

    #[test]
    fn late_release_without_key_repeat() {
        let mut s = Sim::new();
        s.ev(In::KeyDown).ev(In::MicReady).voice(3.0, true).ev(In::KeyUp);
        assert_eq!(s.take(), [Out::Start, Out::Finish]);
    }

    #[test]
    fn complete_sentence_ends_after_two_seconds() {
        let mut s = Sim::listening();
        s.say("done").pause(0.9).voice(0.9, false);
        assert_eq!(s.view(), View::Listening);
        s.voice(0.6, false);
        assert!(matches!(s.view(), View::Countdown(x, 1) if x > 0.3 && x < 0.7));
        s.voice(0.4, false);
        assert_eq!(s.take(), []);
        s.voice(0.2, false);
        assert_eq!(s.take(), [Out::Finish]);
    }

    #[test]
    fn thinking_pause_gets_five_seconds() {
        let mut s = Sim::listening();
        s.say("and").pause(0.1).voice(4.8, false);
        assert_eq!(s.take(), []);
        s.voice(0.3, false);
        assert_eq!(s.take(), [Out::Finish]);
    }

    #[test]
    fn speech_cancels_countdown_and_old_sentence_end() {
        let mut s = Sim::listening();
        s.say("one").pause(0.9).voice(1.8, false).voice(0.5, true);
        assert_eq!(s.view(), View::Listening);
        s.voice(2.5, false);
        assert_eq!((s.take(), s.view()), (vec![], View::Listening));
    }

    #[test]
    fn nothing_said_closes() {
        let mut s = Sim::listening();
        s.voice(6.2, false);
        assert_eq!((s.take(), s.view()), (vec![Out::Abort], View::Hidden));
    }

    #[test]
    fn cancel_keeps_words() {
        let mut s = Sim::listening();
        s.say("keep me").ev(In::Cancel);
        assert_eq!((s.take(), s.c.last(), s.view()), (vec![Out::Abort], "keep me", View::Hidden));
        s.ev(In::Final(words("late")));
        assert_eq!(s.take(), []);
        // An accidental press afterwards must not wipe them.
        s.tap().ev(In::MicReady).voice(6.2, false);
        assert_eq!(s.c.last(), "keep me");
    }

    #[test]
    fn slow_then_missing_microphone() {
        let mut s = Sim::new();
        s.tap().wait(0.4);
        assert_eq!(s.view(), View::StartingMic);
        s.wait(3.0);
        assert_eq!(s.take(), [Out::Start, Out::RetryMic]);
        s.wait(3.1);
        assert_eq!((s.take(), s.view()), (vec![Out::Abort], View::Problem(Problem::NoMic)));
        s.wait(10.1);
        assert_eq!(s.view(), View::Hidden);
    }

    #[test]
    fn muted_microphone() {
        let mut s = Sim::listening();
        s.ev(In::MicMuted(true));
        assert_eq!(s.view(), View::Muted);
        s.wait(5.0).ev(In::MicMuted(false));
        assert_eq!(s.view(), View::Listening);
        s.ev(In::MicMuted(true)).wait(10.1);
        assert_eq!((s.take(), s.view()), (vec![Out::Abort], View::Hidden));
    }

    #[test]
    fn lost_microphone_inserts_first() {
        let mut s = Sim::listening();
        s.say("so far").ev(In::MicLost).ev(In::Final(words("So far.")));
        assert_eq!(s.take(), [Out::Finish, Out::Insert("So far. ".into())]);
        s.ev(In::Inserted(true));
        assert_eq!(s.view(), View::Problem(Problem::MicLost));
    }

    #[test]
    fn engine_crash_and_stall_insert_words_so_far() {
        let mut s = Sim::listening();
        s.say("so far").ev(In::EngineFailed);
        assert_eq!(s.take(), [Out::Finish, Out::Insert("so far ".into())]);
        s.ev(In::Inserted(true));
        assert_eq!(s.view(), View::Problem(Problem::EngineFailed));

        let mut s = Sim::listening();
        s.say("so far").tap().wait(9.0).ev(In::Progress).wait(9.0);
        assert_eq!((s.take(), s.view()), (vec![Out::Finish], View::Finishing));
        s.wait(1.5);
        assert_eq!(s.take(), [Out::Insert("so far ".into())]);
    }

    #[test]
    fn failed_insert_wins_over_other_problems() {
        let mut s = Sim::listening();
        s.say("a").ev(In::MicLost).ev(In::Final(words("a"))).ev(In::Inserted(false));
        assert_eq!(s.view(), View::Problem(Problem::NotInserted));
        s.take();
        s.tap();
        assert_eq!(s.take(), [Out::Start]);
    }

    #[test]
    fn password_and_damaged_model() {
        let mut s = Sim::listening();
        s.ev(In::PasswordField);
        assert_eq!((s.take(), s.view()), (vec![Out::Abort], View::Problem(Problem::Password)));
        let mut s = Sim::listening();
        s.say("keep me").ev(In::PasswordField).tap().ev(In::Final(words("Keep me.")));
        assert_eq!(s.take(), [Out::Finish, Out::Insert("Keep me. ".into())]);
        let mut s = Sim::listening();
        s.ev(In::ModelDamaged);
        assert_eq!((s.take(), s.view()), (vec![Out::Abort], View::Problem(Problem::ModelDamaged)));
    }

    #[test]
    fn typing_makes_words_permanent_once() {
        let mut s = Sim::listening();
        s.say("one two").ev(In::Typed("one two".into())).say("one too three");
        assert!(matches!(s.out.last(), Some(Out::Live { text, sure: 5 }) if text == "three"));
        s.take();
        s.tap().ev(In::Final(words("One two, three.")));
        assert_eq!(s.take(), [Out::Finish, Out::Insert("three. ".into())]);
        assert_eq!(s.c.last(), "One two, three.");
    }

    #[test]
    fn press_while_finishing_starts_the_next_one() {
        let mut s = Sim::listening();
        s.say("one").tap().tap().ev(In::Final(words("One.")));
        s.ev(In::Inserted(true));
        assert_eq!(s.take(), [Out::Finish, Out::Insert("One. ".into()), Out::Start]);
    }

    #[test]
    fn welcome_and_unconfirmed_paste() {
        let mut s = Sim::new();
        s.ev(In::Welcome);
        assert_eq!(s.view(), View::Welcome);
        s.tap().ev(In::MicReady).say("hi").tap().ev(In::Final(words("Hi.")));
        assert_eq!(s.take(), [Out::Start, Out::Finish, Out::Insert("Hi. ".into())]);
        s.wait(8.1);
        assert_eq!(s.view(), View::Problem(Problem::NotInserted));
    }

    #[test]
    fn leaving_and_half_an_hour_finish() {
        let mut s = Sim::listening();
        s.say("bye").ev(In::Leaving);
        assert_eq!(s.take(), [Out::Finish]);
        let mut s = Sim::listening();
        s.say("long").wait(1801.0);
        assert_eq!(s.take()[0], Out::Finish);
    }

    #[test]
    fn a_failed_insert_is_shown_before_a_new_start() {
        let mut s = Sim::listening();
        s.say("one").tap();
        s.tap().ev(In::Final(words("one"))).take();
        s.ev(In::Inserted(false));
        assert_eq!(s.view(), View::Problem(Problem::NotInserted));
        assert!(!s.take().contains(&Out::Start));
    }

    #[test]
    fn words_that_arrive_while_typing_are_not_dropped() {
        let mut s = Sim::listening();
        s.say("a b c").ev(In::Typed("a b".into())).ev(In::Words { words: words("a b c d"), sure: 0 });
        let o = &s.out;
        assert!(matches!(o.last(), Some(Out::Live { text, .. }) if text == "c d"), "{o:?}");
    }

    #[test]
    fn a_message_waits_for_the_user() {
        let mut s = Sim::listening();
        s.say("bye").ev(In::Leaving).ev(In::Final(words("bye"))).ev(In::Inserted(false)).wait(3600.0);
        assert_eq!(s.view(), View::Problem(Problem::NotInserted));
        s.ev(In::Back).wait(9.0);
        assert_eq!(s.view(), View::Problem(Problem::NotInserted));
        s.wait(2.0);
        assert_eq!(s.view(), View::Hidden);
    }

    #[test]
    fn paragraphs_and_joined_words() {
        let mut w = words("One. \n\n Two");
        w.push(Word { text: "s…".into(), start: 9.0, end: 9.1, join: true });
        assert_eq!(join(&w), "One.\n\nTwos");
    }
}
