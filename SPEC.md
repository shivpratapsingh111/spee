# Spee: specification

**Status:** approved and locked on 2026-12-30. It changes only when evidence contradicts it, and each change is recorded at the end.

Spee is on-device English dictation for Linux, powered by TinyASR. Press `Super+Z`, speak, and the finished text is in the app you were already using.

Priorities, highest first: never lose words, no human intervention, feels instant, runs nearly anywhere, private.

"Tested" below means it was run in Phase 2 on the owner's computer (Debian 13, GNOME 48.7, Ryzen 7 7735HS) or, for KDE, with KWin 6.3 in a container. Everything else is a plan.

## 1. A dictation from start to finish

1. **Start.** Tap `Super+Z`, or hold it while speaking. The microphone opens and a small strip appears at the bottom of the screen.
2. **Speak.** Words appear in the text field, underlined because they can still change. Apps that can't show them get a caption in the strip instead.
3. **Finish.** Any of these ends it:
   - a second tap, at once
   - releasing the key, if it was held
   - after a tap, 2 s of silence after a complete sentence or 5 s mid-thought. A line runs down first, and speaking cancels it.
4. **Done.** All the text becomes permanent at once and the strip disappears.

**Cancel** with `Super+Shift+Z` or the cross on the strip. Nothing is inserted. The last text, cancelled or not, stays in memory until the next one: open Spee from the app menu to copy it.

**If the focus moves** while dictating, the live words move along to the newly focused field. Without a field they show in the caption, and the text goes to the app that has the focus at the end. **If you type** while dictating, the words so far become permanent first, then your key arrives, and dictation continues.

## 2. State machine

The speech model loads alongside these states and never delays the microphone. Audio waits in memory until the model is ready.

| State | Event | Next |
|---|---|---|
| **Idle** | Shortcut pressed, normal field | Starting |
| | Shortcut pressed, recognised password field | Problem: password field |
| | 10 min without use | Idle, model unloaded |
| **Starting** | Sound arrives | Listening |
| | 0.3 s without sound | Stay, show "Starting microphone" |
| | No microphone, or none delivers sound within 3 s after one retry | Problem: no microphone |
| | Key released or tapped again | Stay, then finish normally once sound arrives |
| **Listening** | Key still down after 0.4 s | Held |
| | Silence after speech: 1 s if the sentence is complete, 3 s if not | Countdown |
| | Shortcut tapped | Finishing |
| | No speech for 6 s | Idle, nothing inserted |
| | Microphone muted or sending only zeros for 1 s | Stay, show the muted message; close after 10 s |
| **Held** | Key released | Finishing, or Idle if nothing was said |
| **Countdown** | Speech | Listening |
| | Total silence reaches 2 s or 5 s, or shortcut tapped | Finishing |
| **Finishing** | Final text ready | Inserting |
| | Takes over 0.3 s | Stay, show "Finishing" |
| | Engine makes no progress for 10 s, or crashes | Inserting with the words so far, then Problem: recognition failed |
| **Inserting** | Inserted | Idle |
| | Every method failed | Problem: could not insert (text is on the clipboard) |
| **Problem** | 10 s pass | Idle |
| | Shortcut pressed | Starting |

From any dictating state:

| Event | What happens |
|---|---|
| Cancel | Idle. Words are kept as the last text |
| Microphone disconnected | Continue on the new default microphone. If there is none, finish, insert, then show "disconnected" |
| Suspend or screen lock | Finish at once. If the app is no longer reachable, use the clipboard and show the message on return |
| 30 min of dictation | Finish and insert |
| Computer too slow for live words | Words lag, no audio is dropped, and Finishing takes longer |
| Input method service restarts | Reconnect; use the caption meanwhile |

"Complete" means TinyASR's end-of-sentence score is above 0.5 at the latest pause. In the owner's 90 s of free speech, this rule cut off nothing; a fixed 2 s would have cut in three times.

**One gap:** if Spee itself crashes mid-dictation, those words are lost, because nothing is written to disk. Spee restarts by itself. An engine crash alone doesn't lose the words already recognised.

## 3. Design

Every state is drawn, light and dark, in `mockups/states.html`. That page also holds the exact interface text, and it is part of this spec.

- **Layout.** One strip, bottom centre, 28 px above the edge. While listening it is a pill of 79 × 32 px: seven bars that follow the voice, and a cross that cancels. It grows only when it has something to say. As a caption it is 560 px wide with up to three lines; older lines scroll out. It never takes keyboard focus.
- **Type.** The system's interface font: 22 px for caption words, 14 to 15 px for the rest.
- **Glass.** The strip is a drop of glass: round ends, a bright rim that catches the light, a soft shadow and a see-through body. With only the bars on it, it is about half clear. With text it is 90% solid, or 64 to 70% where the desktop blurs what is behind it (KDE). Bars keep a contrast of 3 to 1 and text 4.5 to 1 on any background. With high contrast switched on it is solid with a strong outline.
- **Colour.** Near-black and near-white only, following the system's light or dark setting. No accent colour.
- **Provisional words** are underlined in the app (the app draws them), and dimmer with a dotted underline in the caption. Confirmed caption words never move when later ones change.
- **Voice level.** Five bars driven by the real microphone. Flat means silence.
- **Motion.** Only the level and the countdown line move. With reduced motion, the countdown is a number and the level changes in steps.
- **Shortcut names** show what the user actually chose, not always `Super+Z`.
- **Screen readers.** Not supported in version 1. The README says so.

## 4. Technology

| Choice | Deciding reason | Strongest rejected alternative |
|---|---|---|
| **Rust** | TinyASR is Rust, so it all fits in one program | C++ with Qt |
| **Strip drawn by Spee itself** | It must control its position and never take focus | GTK4, which can't place its own window |
| **PulseAudio interface** | One path covers PulseAudio and PipeWire. *Not tested yet* | Native PipeWire, plus a second path for PulseAudio |

Planned libraries, each for one job: D-Bus (`zbus`), X11 (`x11rb`), Wayland (`wayland-client`), PulseAudio client, 2D drawing (`tiny-skia`), text layout (`cosmic-text`), HTTPS (`ureq`) and signature check (`minisign-verify`).

## 5. Architecture

```
microphone → audio thread → fixed buffer → engine thread → words → main thread → insertion
                          └ level ───────────────────────────────→ strip
```

| Module | Job |
|---|---|
| `core` | The state machine. Plain code with no desktop, audio or clock access, so every transition can be tested |
| `engine` | TinyASR, model loading, end-of-sentence score. Takes the language as a parameter |
| `audio` | Microphone, conversion to 16 kHz mono, level, mute and disconnection |
| `shortcut` | Shortcut portal, X11 key grab, older-GNOME fallback |
| `insert` | Input method, paste, clipboard |
| `sublime` | Sublime Text's add-on: adding, removing and talking to it |
| `strip` | Drawing and placing the strip and the Last text window |
| `update` | Daily check, signature, swap and rollback |

**Threads.** The audio callback only copies samples into a buffer allocated in advance: no allocation, locks or inference. The engine thread moves them into a queue that can grow, so a slow computer never drops audio (30 min is about 115 MB). The engine uses up to 4 threads, and its fast mode when it can't keep up. The main thread handles everything else.

### The hard problems

| Problem | Solution |
|---|---|
| **1. Inserting text** | See the order below |
| **2. Shortcut** | The desktop's shortcut portal on Wayland, a key grab on X11. On GNOME before 48, a GNOME custom shortcut with tap only |
| **3. Unstable text** | Input method provisional text, which can be rewritten freely; caption otherwise |
| **4. Knowing when I'm finished** | End-of-sentence score plus silence, with a visible countdown |
| **5. Language** | English first; others can be downloaded (section 13) |
| **6. Focus** | An unmanaged X11 window everywhere. Tested on Wayland to keep focus, even when Cancel is clicked |
| **7. First run** | See below |
| **8. Real audio** | The Starting, muted and disconnected paths in section 2 |

**Insertion order**

1. **Input method.** Never touches the clipboard.
   - *GNOME:* Spee registers with IBus while running and is active only while dictating.
   - *KDE:* Spee is KDE's input method itself. It sets KDE's "Virtual Keyboard" setting while running and clears it on exit, only if that setting was empty. If another program uses it, Spee leaves it alone and uses step 2.
   - *X11:* IBus if it is running. xterm works this way but needs the caption.
2. **Clipboard and paste.** Set the clipboard, send `Ctrl+V` (`Ctrl+Shift+V` in recognised terminals), wait until the app reads it, then restore the old clipboard. Wayland asks for the remote control permission the first time. If declined, Spee doesn't ask again until its next start.
3. **Clipboard only**, with the message. Also used when no app reads the clipboard within 1 s.

**First run.** Install, accept the desktop's shortcut prompt (GNOME shows one; KDE showed none), press `Super+Z`. The model is already included. The first start shows "Press Super+Z and start speaking" for 10 s.

### Known limits

- After a mouse click elsewhere while dictating, Chrome-based apps may keep the unfinished words, so they can appear twice.
- Websites can see the provisional words in their own text fields, even if you cancel.
- The input method gives no receipt, so Spee can't always know that an app accepted the text. The last text covers this.
- Password fields can only be recognised when the app reports them.
- Pasted text may be saved by clipboard history tools, such as the extension on the owner's computer.
- GNOME shows its orange sharing icon while the paste permission is in use, so Spee closes that session after each paste.

## 6. Models

| File | Job | Size |
|---|---|---|
| `en-ru-uk` | English recognition | 38.3 MB (33.4 MB compressed) |
| `silero_vad` | Detects speech | 2.2 MB |
| `tinypar` | Paragraph breaks | 0.8 MB |

- **Source.** TinyASR commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`. Its source code is copied into our repository. Models are fetched once at build time and checked against SHA-256 values stored there.
- **Storage.** Shipped uncompressed inside each package, next to the program. Users never download a model separately.
- **Loading.** At login, then after a shortcut press if unloaded. Unloaded after 10 idle minutes.
- **Damage.** If loading fails, self-updating installs fetch the same signed release again. Other installs show the message.

## 7. Budgets

| What | Target | Measured on 2026-12-30, version 0.1.0 |
|---|---|---|
| Download | 45 MB | 39 MB |
| Idle memory, model unloaded | 20 MB | 14 MB |
| Idle memory, model loaded | 75 MB | 69 MB |
| Memory while dictating | 170 MB | 88 MB in an 11 s dictation |
| Speech lost at the start | 100 ms | About 80 ms, wired headset, other audio tool |
| Strip visible after the press | 100 ms | 3 ms after Spee gets the key, plus one screen refresh |
| Finish to final text, this computer | 200 ms typical, 350 ms slow case | 159 and 239 ms, engine only |
| Same, forced to no-AVX code | 1.5 s typical, 2.5 s slow case | 1.1 and 1.9 s, fast mode, 2 threads |
| Model load | 300 ms | 155 to 180 ms |
| Word errors, public test speech | 10% | 8.1%, or about 0.7 points more in fast mode |
| Idle processor use | 0.1% | 0 to 0.1% (0 to 2 ticks in 20 s) |

A real computer without AVX will be slower than this simulation. There, live words may lag well behind speech.

## 8. Packages, installing and updating

**Primary format: a plain archive with one program and its models**, installed into the home folder by a one-line script, with no password. It works across distributions and isn't sandboxed. Flatpak was rejected because its sandbox is expected to block the input method.

| Way to install | Updates |
|---|---|
| Script, or archive from GitHub Releases | By itself: daily check, applied when idle, previous version kept |
| `.deb` from GitHub Releases | By hand, until the apt repository exists |
| `sudo apt install spee` | Later, through apt only |
| Build from source | By hand |

- **Updates.** Spee asks GitHub for the newest version once a day and when its window opens, and sends nothing else. An update must carry a valid signature. If the new version fails to start twice, the previous one returns; a version that has run for a minute is never taken back, because what ends it later is the desktop (at logout the screen goes first), not the update. The window's last row shows the version, looks for a newer one, and installs it on a click.
- **Window managers.** On Sway and Hyprland Spee adds its keys to the running compositor (`swaymsg bindsym`, `hyprctl`), which start `spee --press` and `spee --release`; it adds them again after a reload and removes them when it quits. Where nothing gives a program keys, the user gives one to `spee --toggle`. Text goes through the second input method protocol, taken only for the length of a dictation.
- **Starting.** Spee starts right after installing and at each login.
- **Uninstall.** `spee --uninstall`, or remove the package. Spee stops, clears its KDE setting or GNOME shortcut, and removes its files.
- **Reach.** Programs are built against an older system library (glibc 2.35), so they should run on distributions from 2022 on.

## 9. Repository and releases

- One repository, Apache 2.0, local until milestone 1 works, then the owner's GitHub **after asking**. Versions start at 0.1. Version 1.0 is when the brief's "Done means" is met.
- **CI** on GitHub for x86_64 and aarch64: build, tests, recorded speech, package install and removal. aarch64 runs on GitHub's ARM servers, so it's real ARM, but not a real ARM desktop.
- **Signing.** The signing key stays on the owner's computer, not on GitHub, so a stolen GitHub account can't push updates. The cost is one command per release.
- **Credits** ship with the app: TinyASR (Apache 2.0), its models (trained on YODAS, CC BY 3.0), Silero VAD (MIT) and every library.
- Check the trademark registers for "Spee" before the first public release.

## 10. Tests

- **State machine:** every row in section 2, with a fake clock.
- **Speech:** public recordings checked for word errors, lost audio and the budgets. The owner's voice is never a fixture.
- **Audio failures:** a virtual microphone that mutes, disconnects, goes silent and changes rate.
- **Desktops:** hidden GNOME and KDE sessions as in Phase 2, plus virtual machines for X11 and older systems.
- **Failures:** every Problem state triggered on purpose.

## 11. Milestones

Each ends in something you can run. Untested risks come as early as possible.

| # | You can run | Also settles |
|---|---|---|
| **1. The loop** | `Super+Z`, speak, text in your GNOME apps, basic strip | PulseAudio interface |
| **2. Never lose words** | Caption, paste, clipboard message, cancel, Last text, all failure states | The remote control prompt |
| **3. Other desktops** | KDE, X11 and an older system in virtual machines | X11, tap-only fallback, typing while dictating on KDE |
| **4. Real audio and slow machines** | Unplugging, Bluetooth, suspend; no-AVX, ARM and 2 GB runs | Speed on emulated hardware |
| **5. Finish** | Final design, scaling, reduced motion | Strip on fractional scaling |
| **6. Release 0.1** | Script, `.deb`, self-update, README; published after asking | A clean-machine install |

**Will still be untested on real hardware:** ARM desktops and old computers. Bluetooth depends on the owner having a headset.

## 12. Assumptions you can overrule

1. A press shorter than 0.4 s is a tap.
2. Dictation closes after 6 s without speech and ends at 30 min.
3. Problem messages stay for 10 s.
4. Inserted text ends with a space, so the next dictation joins on neatly.
5. The strip appears on the screen with the focused window, or the main one if that is unknown.
6. On GNOME before 48, Spee adds one GNOME custom shortcut and removes it on uninstall.
7. The KDE setting is cleared whenever Spee exits, not only on uninstall.
8. The signing key stays on your computer.
9. The project folder keeps its old working name on the owner's computer.
10. Building uses the Rust container image already downloaded, so nothing is installed on your system. Running Spee on your desktop does add an app entry and autostart; I'll ask before doing that.

## 13. Changes since approval

- **2026-12-30, insertion on GNOME.** GNOME reports the same input focus for an empty desktop and for a text field, so an insertion could silently go nowhere. Spee now counts a field as real only if the app reports a text cursor. Seen in Text Editor, Chrome, Firefox and Terminator; absent on the empty desktop, in the file manager and on a web page without a field.
- **2026-12-30, audio threads.** Voice detection runs on its own small thread next to the engine, so the countdown and level stay right when recognition falls behind.
- **2026-12-30, focus changes.** Terminals lose and regain the focus when a shortcut is pressed, which looks exactly like switching apps, and Spee then stopped showing live words. They now follow the focused field instead of moving to the caption.
- **2026-12-30, pasting without a prompt.** On GNOME, Spee pastes into older X11 apps without any permission. The remote control permission is therefore not requested on GNOME: a Wayland app without input method support looks the same as no text field at all, so asking would interrupt people who only forgot to click a field. There the text goes to the clipboard, with the message.
- **2026-12-30, clipboard histories.** Text that is only on the clipboard for pasting carries the mark that asks clipboard histories to skip it. The old clipboard is restored in all its formats, pictures included.
- **2026-12-30, one empty file.** `~/.local/state/spee/started` remembers that the first-start hint was shown.
- **2026-12-30, KDE's helper.** KDE notices the setting only while it is running, so Spee repeats it until the helper reports. When Spee ends, the setting is empty again.
- **2026-12-30, X11 while holding.** X11 takes the keyboard focus from the app while the shortcut is held, so there the words show in the caption. After a tap they show in the field.
- **2026-12-30, older GNOME.** Before GNOME 48 Spee adds two custom shortcuts, which only know taps, and removes them when it ends.
- **2026-12-30, one more file.** Where KDE's input method setting is taken by another program, `~/.local/state/spee/paste-permission` keeps the desktop's token, so the question comes only once.
- **2026-12-30, two cores.** On a computer with two cores the engine uses both, not one.
- **2026-12-30, liquid glass.** The owner asked for it. GNOME does not let programs like this blur what is behind them, so there the glass is only slightly see-through. The flat look is kept at git tag `m4`.
- **2026-12-30, two processes.** A small first process starts Spee, starts it again after a crash, and goes back to the previous version when an update does not start. The last text does not survive an update, so an update waits until the last dictation is an hour old.
- **2026-12-30, damaged models.** Spee always shows the message; installing again fixes it. The automatic repair was dropped, because the updater only accepts newer versions.
- **2026-12-30, KDE strip.** The strip is an unmanaged X11 window on KDE too. It works there, so the layer-shell version was not needed.
- **2026-12-30, typing on KDE.** Dictated words survive typing at the same time. In Kate the typed letters are lost.
- **2026-12-30, message before a new start.** If a text could not be inserted, its message is shown even when the shortcut was already pressed again; the new dictation then needs another press. Otherwise the next text could replace the first on the clipboard unseen.
- **2026-12-30, recovery.** Spee starts itself again when the screen server or the desktop's shortcut service was replaced. Asking the new service from the same process was not enough: KDE often accepted the shortcut and then never reported it.
- **2026-12-30, smaller strip.** After the owner's first real use: a small, clearer pill without shortcut hints. How to finish is said once, in the welcome message.
- **2026-12-30, apps that ignore live words.** Sublime Text accepts text but silently drops provisional words. An app that shows them moves its text cursor, so when the cursor rests for 0.7 seconds the words go to the caption.
- **2026-12-30, sound on its way.** Finishing now waits for sound the audio server has not delivered yet, so a slow microphone does not clip the last word.
- **2026-12-30, Sublime Text add-on.** The owner wants live words in the file itself. Sublime Text drops provisional words, tells the desktop there is no text before its cursor (so replacing text is refused), and reports neither deletions nor clicks (so correcting with Backspace could hit other text). A small add-on (`packaging/Spee.py`) knows which words are Spee's and changes only those. The owner chose that it is added with a button in Spee's window, never by itself. Spee talks to it over a socket in the session's private folder and goes on as before whenever it does not answer in time.
- **2026-12-30, a lost first word.** In 3 of 90 timings the engine dropped the first word of a sentence that followed another without a pause: it cut between the two, and a later pass placed that word just before the cut. The pinned engine copy now carries one change of ours for this, marked "Spee:" in `session.rs`; with it, 0 of 90. The test `next_sentence_keeps_its_first_word` keeps it that way. Carry the change over when the engine is updated.
- **2026-12-30, settings and languages.** The owner asked for both, and for the window in the look of the strip. The window now has its own glass, head and shadow, and a few settings: language, starting at login, updates and Sublime Text. Models come from the engine authors' Hugging Face page at a fixed revision, only when the user picks a language, and only a file with the checksum in `languages.tsv` is used. They are in `~/.local/share/spee/languages`, the choice in `~/.local/state/spee/language`. A damaged model is deleted, so that it can be downloaded again.
- **2026-12-30, scripts without spaces.** Chinese and Japanese get no spaces between sentences or dictations. Where Spee counts words to see what an app has kept, it counts letters in these two and in Thai, Lao, Burmese and Khmer.
- **2026-12-30, two more engine changes.** Tests with real speech in 67 languages showed two faults. The Japanese and Bosnian models wrote a word nobody said ("yes", "thanks") on the silence after a sentence; such a rest is now skipped when nothing in it was heard. And several model files do not name their full stop, so sentences ended in two. Both changes are marked "Spee:" in `vendor/tinyasr`; carry them over when the engine is updated.
- **2026-12-31, motion.** The owner saw a glitch when the language page opened: the window grew, and until the desktop had followed, half a page showed. The window now always has room for the taller page and only the glass in it changes. The owner also asked for small animations: the pages change places (0.34 s), switches turn (0.22 s), what is under the mouse lights up (0.14 s), and the strip fades in and out (0.2 s). Its first picture still comes at once. With the desktop's "reduce animation" setting nothing moves.
- **2026-12-31, after daily use.** The strip is a little larger again (40 high instead of 32). Its cross lights up under the mouse, darkens when pressed, and stays under the mouse when the strip grows; before, it moved away when a pause began. The desktop is told where the window's glass ends, so GNOME's overview puts the app's icon there and not below the empty room.
- **2026-12-31, choosing the shortcut.** A user of i3 had `Super+Z` in use already; Spee then had no shortcut and no way to set one. The window now has a **Shortcut** row: click it and press the new keys. Where Spee holds the keys itself (X11) they work at once, and taken ones are named. The desktop's shortcut service remembers keys by name and ignores later wishes, so there other keys get another name, and GNOME asks once more. Saying no keeps the old keys. Plain letters are refused, because they would be missing when typing. Cancel is the same keys plus Shift, or plus Ctrl if Shift is already used. The choice is in `~/.local/state/spee/shortcut`.
- **2026-12-31, starting shows the window.** Started from the app menu, Spee used to stay invisible until the menu entry was clicked a second time, which felt stuck. It now opens its window at once (about a quarter of a second after the click). Started at login or after a crash it stays invisible. When quitting, it gives up its name first, so a click right after that starts a new Spee instead of reaching the one that ends.
