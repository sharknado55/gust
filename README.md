![Gust: fast Windows screenshots](docs/card.jpg)

# Gust

A small, very fast screenshot tool for Windows, in place of the built-in one. One exe under 1 MB, about 3 MB of memory while it waits, and it never goes online.

**[Download gust.exe](https://github.com/sharknado55/gust/releases/latest/download/gust.exe)**, start it, and press Print Screen. There is nothing to install. The file is not signed, so Windows may warn at the first start: **More info**, then **Run anyway**. It can start with Windows if you switch that on in the menu of its icon.

| Key | What it does |
|---|---|
| Print Screen | Snip. Pressed twice: the full screen |
| Win + Shift + S | Snip |
| Ctrl + Print Screen | Full screen |
| Alt + Print Screen | The window in front |
| Win + Print Screen | Full screen, copied and saved as a file |

While snipping: rectangle, freeform, window or full screen (keys 1 to 4, or Tab). Esc or a right click cancels.

Snips go to the clipboard. A right click on the icon beside the clock has delayed snips and switches for saving to a folder instead, the preview, the sound and starting with Windows. A click on the small picture after a snip opens it for drawing: pen, highlighter, eraser, crop, undo, copy, save. Its cross, or a drag to the right or down, sends it away.

While a program that runs as administrator is in front, Windows does not pass keys to Gust, so Win + Shift + S opens the tool of Windows there. Some games run that way. Starting Gust as administrator too gets around it.

Made for Windows 10 and 11. Tested on real PCs with both, with several monitors, and with a game in full screen.

## How fast

From the key to the darkened screen, over 50 presses of Print Screen: usually 14 to 26 ms, 46 ms at worst. The picture behind it freezes about 100 ms after the press. Measured on one laptop with one 1080p screen at 60 Hz, by a second program that watches what Windows puts on the screen (`examples/press.rs`).

## Not tested yet

HDR, touch and pen.

## Build

`cargo build --release` gives `target/release/gust.exe`.

`cargo run --release --example drive -- <folder>` tries everything on screens nobody sees. `--example press` measures with the real keys and takes over the screen for two minutes. `--example game` pretends to be a game that gets in the way. `--example drag -- <gust.exe>` checks the frame of a quick drag on the real screen.

Licence: GPL-3.0. The letters are from Google Sans Flex (SIL Open Font License, see `assets/licences`).
