<img src="packaging/icons/128.png" width="96" alt="">

# Spee

Press `Super+Z`, speak, and the text is in the app you were already using. The words appear while you speak.

Dictation for Linux that runs on your own computer, in English and 72 other languages. Your voice is never stored and never sent anywhere.

## Install

For you alone, no password needed. Updates itself:

```sh
curl -fsSL https://raw.githubusercontent.com/shivpratapsingh111/spee/main/install.sh | sh
```

Or, on Debian and Ubuntu, download the `.deb` from [Releases](https://github.com/shivpratapsingh111/spee/releases) and run `sudo apt install ./spee_*.deb`. Then open Spee once from the app menu. On Fedora, download the `.rpm` and run `sudo dnf install ./spee-*.rpm`. These versions don't update themselves.

GNOME asks once whether Spee may use its shortcuts. Press **Add**.

## Use

| | |
|---|---|
| **Start** | Tap `Super+Z`, or hold it while you speak |
| **Finish** | Tap again, release, or just stop talking: a line shows the seconds left |
| **Cancel** | `Super+Shift+Z` (your own keys plus `Shift`), or click the cross on the strip |
| **Get your last text back** | Open Spee from the app menu |
| **Other keys** | Open Spee, click **Shortcut** and press the keys you want |

If there is no text field, the text goes to your clipboard and Spee says so.

## Languages and settings

Open Spee from the app menu. English, Russian and Ukrainian are already there. Under **Language**, pick another one: Spee downloads it (30 to 40 MB, from [Hugging Face](https://huggingface.co/TelegramMessenger/TinyASR)), checks it and switches to it. Spee listens in one language at a time.

If a language needs a font your computer doesn't have, the list says which package to install.

On a window manager without an app menu, such as i3, run `spee` to open the window. Keys can also be set in its own configuration: `spee --toggle` starts and stops, `spee --cancel` cancels. i3 starts only what its configuration names, so for starting at login add `exec spee --background` there.

In the same window you can turn starting at login and automatic updates on or off.

## Where it works

For 64-bit Intel, AMD and ARM computers, and Linux versions from 2022 on. 2 GB of memory is enough.

| Desktop | Words appear in the app | Good to know |
|---|---|---|
| **GNOME 48 and later** | Yes | Older X11 apps without input method support get the text pasted at the end |
| **GNOME before 48** | Yes | Tap only, no holding |
| **KDE Plasma 6** | Yes | Uses the "Virtual Keyboard" setting while running. If another program has it, Spee asks once for permission to paste instead |
| **Other X11 desktops** | With IBus running | Otherwise in the strip, then pasted |
| **Sway, Hyprland and similar** | Not supported | |

- Spee's own window and messages are in English.
- **No screen reader support** in this version.
- **Sublime Text** needs a small add-on to show words while you speak: open Spee from the app menu and turn on **Live words in Sublime Text**. It is one file in Sublime's `Packages/Spee` folder, talks only to Spee on your computer, and the same switch removes it. Without it, the words appear in the strip, and in the file when you finish. If the words still appear in the strip after adding it, restart Sublime Text.
- Password fields are left alone when the app says they are one.
- On KDE, letters you type during a dictation can get lost in some apps, such as Kate. The dictated words are safe.
- Without a recent processor (before about 2013) text arrives one to two seconds after you finish.
- Tested in virtual desktops, on one real GNOME computer and on ARM servers. Not yet tried: Bluetooth headsets, real ARM desktops, real old computers.

## Uninstall

`spee --uninstall`. For the `.deb`, then also `sudo apt remove spee`; for the `.rpm`, `sudo dnf remove spee`.

You can turn automatic updates off in Spee's window. Spee asks GitHub for the newest version once a day and sends nothing about you.

## Build it yourself

Needs Docker, and installs nothing else on your computer:

```sh
tools/fetch-models.sh && tools/cargo.sh build --release && tools/try.sh
```

`tests/all.sh` runs the desktop tests in hidden sessions. How and why everything works is in [SPEC.md](SPEC.md).

Apache License 2.0. Speech recognition by [TinyASR](https://github.com/dkaraush/tinyasr). All credits are in [packaging/CREDITS](packaging/CREDITS).
