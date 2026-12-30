//! The microphone, through the PulseAudio client library (also served by PipeWire).
//! The server converts to 16 kHz mono. The callback only copies samples into memory allocated in advance.

use crate::{core::In, engine, Msg};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tinyasr::{Vad, VadState};

const RATE: usize = 16_000;
/// Eight seconds. The listener thread empties it every 10 ms.
const RING: usize = RATE * 8;

/// One writer (the audio callback), one reader (the listener thread).
struct Ring {
    data: Vec<AtomicU32>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl Ring {
    fn new() -> Ring {
        Ring { data: (0..RING).map(|_| AtomicU32::new(0)).collect(), head: 0.into(), tail: 0.into() }
    }
    fn write(&self, x: &[f32]) {
        let h = self.head.load(Relaxed);
        let free = RING - h.wrapping_sub(self.tail.load(Acquire));
        let n = x.len().min(free);
        for (i, v) in x[..n].iter().enumerate() {
            self.data[h.wrapping_add(i) % RING].store(v.to_bits(), Relaxed);
        }
        self.head.store(h.wrapping_add(n), Release);
    }
    fn read(&self, out: &mut Vec<f32>) {
        let (t, h) = (self.tail.load(Relaxed), self.head.load(Acquire));
        let mut i = t;
        while i != h {
            out.push(f32::from_bits(self.data[i % RING].load(Relaxed)));
            i = i.wrapping_add(1);
        }
        self.tail.store(h, Release);
    }
}

#[repr(C)]
struct Spec {
    format: c_int,
    rate: u32,
    channels: u8,
}
#[repr(C)]
struct Attr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}
/// The start of pa_source_info, up to the field we need.
#[repr(C)]
struct SourceInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    spec: Spec,
    map_channels: u8,
    map: [c_int; 32],
    owner: u32,
    volume_channels: u8,
    volume: [u32; 32],
    mute: c_int,
}
type InfoCb = extern "C" fn(*mut c_void, *const SourceInfo, c_int, *mut c_void);
type Cb = extern "C" fn(*mut c_void, usize, *mut c_void);

#[link(name = "pulse")]
unsafe extern "C" {
    fn pa_threaded_mainloop_new() -> *mut c_void;
    fn pa_threaded_mainloop_start(m: *mut c_void) -> c_int;
    fn pa_threaded_mainloop_lock(m: *mut c_void);
    fn pa_threaded_mainloop_unlock(m: *mut c_void);
    fn pa_threaded_mainloop_get_api(m: *mut c_void) -> *mut c_void;
    fn pa_context_new(api: *mut c_void, name: *const c_char) -> *mut c_void;
    fn pa_context_connect(c: *mut c_void, server: *const c_char, flags: c_int, api: *const c_void) -> c_int;
    fn pa_context_get_state(c: *mut c_void) -> c_int;
    fn pa_context_disconnect(c: *mut c_void);
    fn pa_context_unref(c: *mut c_void);
    fn pa_context_get_source_info_by_name(c: *mut c_void, name: *const c_char, cb: InfoCb, data: *mut c_void) -> *mut c_void;
    fn pa_operation_unref(o: *mut c_void);
    fn pa_stream_get_device_name(s: *mut c_void) -> *const c_char;
    fn pa_stream_new(c: *mut c_void, name: *const c_char, spec: *const Spec, map: *const c_void) -> *mut c_void;
    fn pa_stream_set_read_callback(s: *mut c_void, cb: Option<Cb>, data: *mut c_void);
    fn pa_stream_connect_record(s: *mut c_void, dev: *const c_char, attr: *const Attr, flags: c_int) -> c_int;
    fn pa_stream_get_state(s: *mut c_void) -> c_int;
    fn pa_stream_get_latency(s: *mut c_void, usec: *mut u64, negative: *mut c_int) -> c_int;
    fn pa_stream_disconnect(s: *mut c_void) -> c_int;
    fn pa_stream_unref(s: *mut c_void);
    fn pa_stream_peek(s: *mut c_void, data: *mut *const c_void, n: *mut usize) -> c_int;
    fn pa_stream_drop(s: *mut c_void) -> c_int;
}
const FLOAT32LE: c_int = 5;
const NOAUTOSPAWN: c_int = 1;
/// Keeps the delay between the microphone and us known: INTERPOLATE_TIMING and AUTO_TIMING_UPDATE.
const TIMING: c_int = 0x2 | 0x8;
const ADJUST_LATENCY: c_int = 0x2000;
const CONTEXT_READY: c_int = 4;
const STREAM_FAILED: c_int = 3;
const APP: &CStr = c"Spee";

extern "C" fn on_audio(s: *mut c_void, _: usize, ring: *mut c_void) {
    // SAFETY: `ring` is the leaked Ring given to pa_stream_set_read_callback; `s` is the live stream, and the library
    // guarantees `data` holds `n` bytes of the requested format until pa_stream_drop.
    unsafe {
        let ring = &*(ring as *const Ring);
        loop {
            let (mut data, mut n) = (null(), 0);
            if pa_stream_peek(s, &mut data, &mut n) < 0 || n == 0 {
                return;
            }
            if !data.is_null() {
                ring.write(std::slice::from_raw_parts(data as *const f32, n / 4));
            }
            pa_stream_drop(s);
        }
    }
}

extern "C" fn on_source(_: *mut c_void, info: *const SourceInfo, _: c_int, muted: *mut c_void) {
    // SAFETY: `muted` is the leaked flag; `info` is valid during the call, or null at the end of the list.
    unsafe {
        if let Some(i) = info.as_ref() {
            (*(muted as *const AtomicBool)).store(i.mute != 0, Relaxed);
        }
    }
}

struct Pulse {
    main: *mut c_void,
    context: *mut c_void,
    stream: *mut c_void,
    ring: &'static Ring,
    muted: &'static AtomicBool,
}

impl Pulse {
    fn new() -> Pulse {
        // SAFETY: plain construction; the main loop lives as long as the program.
        unsafe {
            let main = pa_threaded_mainloop_new();
            assert!(!main.is_null() && pa_threaded_mainloop_start(main) == 0, "no audio thread");
            Pulse { main, context: null_mut(), stream: null_mut(), ring: Box::leak(Box::new(Ring::new())), muted: Box::leak(Box::default()) }
        }
    }

    fn locked<T>(&mut self, f: impl FnOnce(&mut Pulse) -> T) -> T {
        // SAFETY: every use of context and stream happens under this lock.
        unsafe { pa_threaded_mainloop_lock(self.main) };
        let r = f(self);
        unsafe { pa_threaded_mainloop_unlock(self.main) };
        r
    }

    /// Connects to the audio server. The connection stays open between dictations; the microphone does not.
    fn connect(&mut self) -> bool {
        // SAFETY: see `locked`; a dead context is released before it is replaced.
        let state = |p: &mut Pulse| p.locked(|p| if p.context.is_null() { -1 } else { unsafe { pa_context_get_state(p.context) } });
        if !(0..=CONTEXT_READY).contains(&state(self)) {
            self.locked(|p| unsafe {
                if !p.context.is_null() {
                    pa_context_disconnect(p.context);
                    pa_context_unref(p.context);
                }
                p.context = pa_context_new(pa_threaded_mainloop_get_api(p.main), APP.as_ptr());
                pa_context_connect(p.context, null(), NOAUTOSPAWN, null());
            });
        }
        for _ in 0..200 {
            match state(self) {
                CONTEXT_READY => return true,
                0..CONTEXT_READY => std::thread::sleep(Duration::from_millis(5)),
                _ => return false,
            }
        }
        false
    }

    fn open(&mut self) -> bool {
        self.close();
        if !self.connect() {
            return false;
        }
        self.ring.read(&mut Vec::new());
        self.muted.store(false, Relaxed);
        self.locked(|p| unsafe {
            let spec = Spec { format: FLOAT32LE, rate: RATE as u32, channels: 1 };
            let any = u32::MAX;
            let attr = Attr { maxlength: any, tlength: any, prebuf: any, minreq: any, fragsize: (RATE / 50 * 4) as u32 };
            p.stream = pa_stream_new(p.context, c"Dictation".as_ptr(), &spec, null());
            if p.stream.is_null() {
                return false;
            }
            pa_stream_set_read_callback(p.stream, Some(on_audio), p.ring as *const Ring as *mut c_void);
            pa_stream_connect_record(p.stream, null(), &attr, ADJUST_LATENCY | TIMING) == 0
        })
    }

    /// Samples the microphone has heard that have not reached us yet. Large with Bluetooth or on a busy computer.
    fn behind(&mut self) -> usize {
        let (mut usec, mut negative) = (0, 0);
        let known = self.locked(|p| !p.stream.is_null() && unsafe { pa_stream_get_latency(p.stream, &mut usec, &mut negative) } == 0);
        if known && negative == 0 { usec.min(1_000_000) as usize * RATE / 1_000_000 } else { RATE / 20 }
    }

    fn failed(&mut self) -> bool {
        self.locked(|p| p.stream.is_null() || unsafe { pa_stream_get_state(p.stream) } >= STREAM_FAILED)
    }

    /// Asks the server whether this microphone is muted. The answer lands in `muted` a moment later.
    fn ask_muted(&mut self) {
        self.locked(|p| unsafe {
            if !p.stream.is_null() && pa_stream_get_state(p.stream) == 2 {
                let name = pa_stream_get_device_name(p.stream);
                let o = pa_context_get_source_info_by_name(p.context, name, on_source, p.muted as *const AtomicBool as *mut c_void);
                if !o.is_null() {
                    pa_operation_unref(o);
                }
            }
        })
    }

    fn close(&mut self) {
        self.locked(|p| unsafe {
            if !p.stream.is_null() {
                pa_stream_set_read_callback(p.stream, None, null_mut());
                pa_stream_disconnect(p.stream);
                pa_stream_unref(p.stream);
                p.stream = null_mut();
            }
        })
    }
}

pub enum Cmd {
    Open(u64),
    Retry,
    Finish,
    Abort,
}

/// The listener thread: reads the microphone, finds speech and silence, and passes the audio on. It is separate from
/// recognition, so the countdown and the level stay right on a computer that cannot keep up.
pub fn run(vad: Option<Vad>, rx: Receiver<Cmd>, engine: Sender<engine::Cmd>, tx: Sender<Msg>) {
    let mut p = Pulse::new();
    p.connect();
    let mut buf = Vec::new();
    // A dictation that started before the one before it was closed.
    let mut next: Option<u64> = None;
    'idle: loop {
        let id = loop {
            if let Some(id) = next.take() {
                break id;
            }
            match rx.recv() {
                Ok(Cmd::Open(id)) => break id,
                // The engine may still be working on the audio of a finished dictation.
                Ok(Cmd::Abort) => drop(engine.send(engine::Cmd::Abort)),
                Ok(_) => {}
                Err(_) => return,
            }
        };
        let send = |e: In| tx.send(Msg::Dictation(id, e)).ok();
        let Some(vad) = &vad else {
            send(In::ModelDamaged);
            continue;
        };
        let _ = engine.send(engine::Cmd::Start(id));
        let since = Instant::now();
        let mut opened = p.open();
        let (mut st, mut pending) = (VadState::new(), Vec::<f32>::new());
        let (mut n, mut speaking, mut ready, mut failing) = (0usize, false, false, false);
        let (mut all_zero, mut muted) = (true, false);
        let mut asked = Instant::now() - Duration::from_secs(1);
        // When a disconnected microphone was replaced by the new default one.
        let mut replaced: Option<Instant> = None;
        // After "finish" while still speaking, a little more is recorded so the last sound is not clipped.
        let mut last: Option<(usize, Instant)> = None;
        let mut finish = false;
        loop {
            match rx.recv_timeout(Duration::from_millis(10)) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Cmd::Open(id)) => {
                    p.close();
                    let _ = engine.send(engine::Cmd::Abort);
                    next = Some(id);
                    continue 'idle;
                }
                Ok(Cmd::Retry) => {
                    opened = p.open();
                    failing = false;
                }
                Ok(Cmd::Finish) => finish = true,
                Ok(Cmd::Abort) => {
                    p.close();
                    let _ = engine.send(engine::Cmd::Abort);
                    continue 'idle;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            buf.clear();
            p.ring.read(&mut buf);
            if !buf.is_empty() {
                if !ready {
                    ready = true;
                    send(In::MicReady);
                }
                n += buf.len();
                // Only silence from the very beginning means muted: noise filters also send zeros between words.
                all_zero &= buf.iter().all(|x| *x == 0.0);
                replaced = None;
                pending.extend_from_slice(&buf);
                let _ = engine.send(engine::Cmd::Audio(buf.clone()));
                let mut done = 0;
                for c in pending.chunks_exact(512) {
                    let prob = vad.chunk(&mut st, c);
                    speaking = prob > if speaking { 0.35 } else { 0.5 };
                    done += 512;
                    let level = (c.iter().map(|x| x * x).sum::<f32>() / 512.0).sqrt();
                    let _ = tx.send(Msg::Level(level));
                    send(In::Voice { at: (n - pending.len() + done) as f32 / RATE as f32, speaking });
                }
                pending.drain(..done);
            }
            if std::mem::take(&mut finish) {
                // What was said before the press may still be on its way.
                let behind = p.behind();
                let more = behind + if speaking { RATE * 3 / 20 } else { 0 };
                crate::debug(|| format!("finishing: {:.1} s heard in {:.1} s, {} ms on the way, speaking {speaking}", n as f32 / RATE as f32, since.elapsed().as_secs_f32(), behind * 1000 / RATE));
                last = Some((n + more, Instant::now() + Duration::from_millis((more * 1000 / RATE) as u64 + 500)));
            }
            if asked.elapsed() > Duration::from_millis(250) {
                asked = Instant::now();
                p.ask_muted();
            }
            if ready && muted != (p.muted.load(Relaxed) || all_zero && n > RATE) {
                muted = !muted;
                send(In::MicMuted(muted));
            }
            let mut gone = !opened || p.failed();
            if gone && ready && !failing && last.is_none() && replaced.is_none() {
                crate::debug(|| "microphone gone, trying the default one".into());
                replaced = Some(Instant::now());
                opened = p.open();
                gone = !opened;
            }
            let silent = replaced.is_some_and(|t| t.elapsed() > Duration::from_millis(1500));
            if (gone || silent) && !failing && last.is_none() {
                failing = true;
                send(if ready { In::MicLost } else { In::MicMissing });
            }
            // A microphone that went quiet must not hold up the text.
            if last.is_some_and(|(l, by)| n >= l || gone || Instant::now() > by) {
                p.close();
                buf.clear();
                p.ring.read(&mut buf);
                let _ = engine.send(engine::Cmd::Audio(std::mem::take(&mut buf)));
                let _ = engine.send(engine::Cmd::Finish);
                continue 'idle;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_order_and_never_overwrites() {
        let r = Ring::new();
        let mut out = vec![];
        let mut next = 0f32;
        for _ in 0..40 {
            let x: Vec<f32> = (0..7001).map(|i| next + i as f32).collect();
            next += 7001.0;
            r.write(&x);
            r.read(&mut out);
        }
        assert!(out.len() == 40 * 7001 && out.iter().enumerate().all(|(i, x)| *x == i as f32));
        r.write(&vec![1.0; RING]);
        r.write(&[2.0]);
        out.clear();
        r.read(&mut out);
        assert!(out.len() == RING && out.iter().all(|x| *x == 1.0));
    }
}
