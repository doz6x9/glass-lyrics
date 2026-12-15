# Glass Lyrics for YouTube

Time-synced lyrics in a movable glass panel on top of YouTube music videos.

*Want lyrics for Spotify and other apps too? Try [Glass Lyrics for Windows](../../tree/windows-app), a tiny desktop app.*

Based on [Youtube-Lyrics-Extensions](https://github.com/dupitydumb/Youtube-Lyrics-Extensions) by AvKov, used under the MIT licence. Not affiliated with YouTube or Google.

## Install

Works in Chrome, Brave, Edge and other Chromium browsers on a computer. It takes about a minute.

1. **[Download the ZIP](../../archive/refs/heads/extension.zip)** and extract it somewhere permanent, such as your Documents folder. The browser runs the extension from there, so don't delete it afterwards.
2. Open `chrome://extensions` (or `brave://extensions`, `edge://extensions`) and turn on **Developer mode**.
3. Click **Load unpacked** and choose the extracted folder, the one with `manifest.json` in it.
4. Refresh any open YouTube tabs and play a music video.

**To update:** download the ZIP again, replace the files in the same folder, click the reload arrow on the extension's card and refresh YouTube.

**No lyrics?** Check that the video is a song, then use **Search** in the panel. For videos outside YouTube's Music category, click the music note in the player first.

## Use

- **Show or hide:** `Alt+L`, or the music note in YouTube's control bar.
- **Move:** drag the song title. **Resize:** drag the bottom-right corner.
- **Jump:** click a line to go to that point in the video.
- **Fix timing:** hover for `−` and `+` (0.5 seconds each), or Shift+click the line being sung right now.
- **Wrong song:** hover, click **Search** and pick the right one.
- **Karaoke:** hover and click `⛶`. Press Esc to leave.
- **Korean and Japanese songs:** `Aa` shows the pronunciation in Latin letters (Kanji are left as they are).

Timing and song choices are remembered for each video.

## Develop

No build step. `node --test test/matching.test.mjs` runs the tests and `python scripts/package.py` creates the Web Store zip in `dist/`.

| File | Job |
|---|---|
| `background.js` | Requests to LRCLIB, the only network access |
| `bridge.js` | Reads the current video's title, channel, length and category from YouTube's player |
| `modules/main.js` | Follows the video and ties everything together |
| `modules/matching.js` | Title cleanup, song matching, LRC parsing |
| `modules/panel.js`, `modules/karaoke.js` | The two views |

Lyrics come from [LRCLIB](https://lrclib.net). See [PRIVACY.md](PRIVACY.md) for what is sent.
