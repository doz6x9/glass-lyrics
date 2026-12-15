# Chrome Web Store listing

Paste these into the Developer Dashboard.

**Name:** Glass Lyrics for YouTube
**Category:** Entertainment
**Language:** English

## Description

See the words while the music plays. Glass Lyrics puts time-synced lyrics in a movable glass panel on top of YouTube music videos.

- Lyrics follow the song line by line
- Drag the panel anywhere and make it any size
- Click a line to jump to it
- Fix the timing once and it is remembered for that video
- Search for another version if the match is wrong
- Fullscreen karaoke view
- Pronunciation in Latin letters for Korean and Japanese kana

Press Alt+L to show or hide lyrics.

Lyrics come from LRCLIB, a community database, so some songs are missing or have no timing. To find lyrics, the video's title and channel name are sent to LRCLIB.

Not affiliated with or endorsed by YouTube or Google.

## Privacy tab

**Single purpose:** Show lyrics for the music video playing on YouTube.

**Permission justifications**
- `storage`: remembers settings, panel position, timing fixes and recently used lyrics.
- Host access to `lrclib.net`: downloads lyrics.
- Content script on `www.youtube.com`: reads the current video's title, channel, length and category, and draws the lyrics panel on the player.

**Remote code:** No.

**Data usage:** Tick **Website content** and **Web history**. The title and channel of the video being watched are sent to LRCLIB, and reviewers may count that as browsing activity. Tick all three certifications about not selling or misusing data.

**Privacy policy URL:** the public link to `PRIVACY.md` in your GitHub repository.

## Images you need

- Icon: `images/icon128.png`
- At least one 1280x800 screenshot. Use a video you have the rights to, because stills from commercial music videos can lead to a takedown.
- A 440x280 small promo tile
