# Glass Lyrics for Windows

Synced lyrics in a small glass bar on your desktop, for whatever is playing: YouTube in any browser, Spotify and most other players.

It is a single `.exe` of about half a megabyte with no browser inside. In testing it used 7 to 10 MB of private memory and under 1% of one CPU core while lyrics were scrolling.

*Looking for the browser extension? It's on the [`extension` branch](../../tree/extension).*

## Install

1. Download **glass-lyrics.exe** from the [latest release](../../releases/latest).
2. Put it somewhere permanent, such as your Documents folder, and open it. It isn't signed, so Windows may say it's from an unknown publisher: choose **More info**, then **Run anyway**.
3. Play a song.

It starts with Windows from then on. To stop that, right-click its icon near the clock and untick **Start with Windows**.

After choosing **Exit**, open it again from the Start menu: search for *Glass Lyrics*.

Needs Windows 10 (1809 or later) or Windows 11, 64-bit.

## Use

- **Move or resize:** drag the bar, or its edges.
- **Options:** right-click the bar or the tray icon for text size, timing and startup.
- **Hide or show:** click the tray icon.

The bar only appears when synced lyrics are found, and leaves 15 seconds after you pause. Point at the tray icon to see what it's doing. Timing fixes are remembered for each song.

## Privacy

While lyrics are switched on, the title and artist of what you play are sent to [LRCLIB](https://lrclib.net), a free community lyrics database, to find the words. That includes videos that aren't music if they have a channel name and last 45 seconds to 20 minutes. Nothing is sent while lyrics are hidden from the tray icon. There are no accounts, analytics or tracking.

Settings are kept in `%LOCALAPPDATA%\GlassLyrics`.

## Remove

Untick **Start with Windows**, choose **Exit**, then delete the `.exe`, the settings folder and the Start menu entry.

## Build

`cargo build --release`, with stable Rust. Pushing a tag like `windows-v1.0.0` makes GitHub build and publish a release.
