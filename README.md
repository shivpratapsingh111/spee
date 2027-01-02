<img src="packaging/icons/128.png" width="96" alt="">

# Spee

Press `Super+Z`, speak, and the text is in the app you were already using. The words appear while you speak.

Dictation for Linux that runs on your own computer, in English and 72 other languages. Your voice is never stored and never sent anywhere.

## Install

For you alone, no password needed. Updates itself:

```sh
curl -fsSL https://raw.githubusercontent.com/shivpratapsingh111/spee/main/install.sh | sh
```

Or, on Debian and Ubuntu, download the `.deb` from [Releases](https://github.com/shivpratapsingh111/spee/releases) and run `sudo apt install ./spee_*.deb`. Then open Spee once from the app menu. On Fedora, download the `.rpm` and run `sudo dnf install ./spee-*.rpm`. These versions don't update themselves: Spee's window has a row that looks for a newer one when you click it.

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

In the same window you can turn starting at login and automatic updates on or off. Its last row shows the version you have, and offers the newer one when there is one.

## i3, Sway, Hyprland and other window managers

Run `spee` to open the window. These start only what their configuration names, so for starting at login add `exec spee --background` there (Hyprland: `exec-once`).

- **i3** and other X11 window managers: Spee takes `Super+Z` itself. If your configuration already uses it, Spee says so and you pick other keys in its window.
- **Sway**: Spee adds its keys to the running Sway, and again after each reload. Your configuration file is not touched.
- **Hyprland**: the same, through `hyprctl`.
- **river, niri, labwc, Wayfire and the like** give programs no keys. Give a key to the command `spee --toggle` in their settings; Spee's window says so too.

On Sway, Hyprland and their relatives the words appear in the app while you speak, in apps that talk to input methods (GTK, Qt, foot, kitty, Firefox and more). If another input method such as Fcitx 5 is running, it keeps that place and Spee pastes the text when you finish. Older X11 apps get it pasted too. Where neither works, the text is on your clipboard; for that, have `wl-clipboard` installed. Spee draws through XWayland, which must be on (it is by default).

## Commands

| | |
|---|---|
| `spee` | Open the window. Starts Spee if it isn't running |
| `spee --background` | Start without the window |
| `spee --toggle` | Start a dictation, or finish the running one |
| `spee --press`, `spee --release` | For a key you hold while speaking: down and up |
| `spee --cancel` | Cancel the dictation |
| `spee --shortcut Ctrl+Alt+D` | Use other keys |
| `spee --status` | Whether Spee runs, its version, its keys and where they come from |
| `spee --update` | Look for a newer version and install it |
| `spee --quit` | Stop Spee |
| `spee --uninstall` | Remove Spee and what it stored |
| `spee --version`, `spee --help` | |

If something doesn't work, the output of `spee --status` is the first thing to put in a bug report.

## Where it works

For 64-bit Intel, AMD and ARM computers, and Linux versions from 2022 on. 2 GB of memory is enough.

| Desktop | Words appear in the app | Good to know |
|---|---|---|
| **GNOME 48 and later** | Yes | Older X11 apps without input method support get the text pasted at the end |
| **GNOME before 48** | Yes | Tap only, no holding |
| **KDE Plasma 6** | Yes | Uses the "Virtual Keyboard" setting while running. If another program has it, Spee asks once for permission to paste instead |
| **Other X11 desktops, i3** | With IBus running | Otherwise in the strip, then pasted |
| **Sway** | Yes | Needs XWayland. See above |
| **Hyprland** | Yes | Built from Hyprland's documentation and not yet tried on a real Hyprland: please report what `spee --status` says |
| **river, niri, labwc, Wayfire** | Yes | You give a key to `spee --toggle` yourself |

- Spee's own window and messages are in English.
- **No screen reader support** in this version.
- **Sublime Text** needs a small add-on to show words while you speak: open Spee from the app menu and turn on **Live words in Sublime Text**. It is one file in Sublime's `Packages/Spee` folder, talks only to Spee on your computer, and the same switch removes it. Without it, the words appear in the strip, and in the file when you finish. If the words still appear in the strip after adding it, restart Sublime Text.
- Password fields are left alone when the app says they are one.
- On KDE, letters you type during a dictation can get lost in some apps, such as Kate. The dictated words are safe.
- Without a recent processor (before about 2013) text arrives one to two seconds after you finish.
- Tested in virtual desktops, on one real GNOME computer and on ARM servers. Not yet tried: Bluetooth headsets, real ARM desktops, real old computers.

## Uninstall

`spee --uninstall`. For the `.deb`, then also `sudo apt remove spee`; for the `.rpm`, `sudo dnf remove spee`.

You can turn automatic updates off in Spee's window. Spee asks GitHub for the newest version once a day and when you open its window, and sends nothing about you. With updates off, and in the `.deb` and `.rpm`, it asks only when you click the version row or run `spee --update`.

## Build it yourself

Needs Docker, and installs nothing else on your computer:

```sh
tools/fetch-models.sh && tools/cargo.sh build --release && tools/try.sh
```

`tests/all.sh` runs the desktop tests in hidden sessions. `tools/wm.sh i3` (or `sway`, `labwc`) opens that window manager in a window on your desktop, with the Spee you built running in it. How and why everything works is in [SPEC.md](SPEC.md).

Apache License 2.0. Speech recognition by [TinyASR](https://github.com/dkaraush/tinyasr). All credits are in [packaging/CREDITS](packaging/CREDITS).
