//! Turns a media title into searches, decides whether a result is really that
//! song, and parses LRC text. Pure functions, no I/O.

use serde::Deserialize;
use windows::Win32::Globalization::{NormalizationD, NormalizeString};

pub struct Song {
    pub title: String,
    pub artist: String,
    /// Seconds, 0 when unknown.
    pub duration: f64,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub track_name: Option<String>,
    pub artist_name: Option<String>,
    pub duration: Option<f64>,
    pub synced_lyrics: Option<String>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Line {
    pub time: f64,
    pub text: String,
}

/// A score this high means right title, right artist and near-identical length.
pub const CONFIDENT: f64 = 7.5;

const NOISE: &[&str] = &[
    "official", "video", "audio", "lyric", "lyrics", "lyrical", "visualizer", "visualiser", "hd", "hq", "4k", "8k",
    "mv", "m/v", "remaster", "remastered", "prod", "feat", "ft", "full song", "explicit", "clean version",
    "color coded",
];

/// `needle` inside `text` with no letter or digit touching it. Both lower case.
fn has_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Drops "(Official Video)" but keeps "(Remix)" or "(Taylor's Version)".
fn drop_noisy_brackets(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{', '【']) {
        let inner_at = open + rest[open..].chars().next().map_or(1, char::len_utf8);
        let Some(len) = rest[inner_at..].find([')', ']', '}', '】']) else { break };
        let close = inner_at + len;
        let end = close + rest[close..].chars().next().map_or(1, char::len_utf8);
        let inner = rest[inner_at..close].to_lowercase();
        out.push_str(&rest[..open]);
        if NOISE.iter().any(|word| has_word(&inner, word)) {
            out.push(' ');
        } else {
            out.push_str(&rest[open..end]);
        }
        rest = &rest[end..];
    }
    out + rest
}

fn drop_featured(words: Vec<&str>) -> Vec<&str> {
    let is_featured = |w: &&str| matches!(w.to_lowercase().as_str(), "feat" | "feat." | "ft" | "ft.");
    let Some(start) = words.iter().skip(1).position(is_featured).map(|i| i + 1) else { return words };
    let end = words[start..].iter().position(|w| matches!(*w, "-" | "–" | "—" | "|")).map_or(words.len(), |i| start + i);
    [&words[..start], &words[end..]].concat()
}

/// "Hello Official Music Video HD" -> "Hello"
fn drop_trailing_noise(words: &mut Vec<&str>) {
    let is = |word: Option<&&str>, set: &[&str]| word.is_some_and(|w| set.contains(&w.to_lowercase().as_str()));
    let mut n = words.len();
    while is(words[..n].last(), &["song", "hd", "4k"]) {
        n -= 1;
    }
    if !is(words[..n].last(), &["video", "audio", "visualizer", "visualiser", "lyrics", "m/v", "mv"]) {
        return;
    }
    n -= 1;
    for set in [&["music", "lyric", "lyrics", "lyrical", "full"][..], &["official"], &["the"]] {
        if is(words[..n].last(), set) {
            n -= 1;
        }
    }
    if n > 0 {
        words.truncate(n);
    }
}

pub fn clean_title(title: &str) -> String {
    let title = drop_noisy_brackets(title);
    let mut words = drop_featured(title.split_whitespace().collect());
    drop_trailing_noise(&mut words);
    let joined = words.join(" ").replace(['"', '“', '”'], " ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_artist(name: &str) -> String {
    let name = name.trim();
    let name = name.strip_suffix("- Topic").unwrap_or(name).trim();
    name.strip_suffix("VEVO").unwrap_or(name).trim().to_string()
}

/// "Artist - Song | Film" -> ["Artist", "Song", "Film"]
fn split_title(title: &str) -> Vec<String> {
    let mut text = title.replace(['|', '｜'], "\n").replace(": ", "\n");
    for dash in [" - ", " – ", " — "] {
        text = text.replace(dash, "\n");
    }
    text.split('\n').map(clean_title).filter(|part| !part.is_empty()).collect()
}

/// Song names in quotes: BTS 'Dynamite' Official MV, YOASOBI「アイドル」
fn quoted_parts(title: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for (open, close) in [('「', '」'), ('『', '』'), ('“', '”'), ('‘', '’'), ('"', '"'), ('\'', '\'')] {
        // Straight quotes double as apostrophes, so they must hug a whole phrase.
        let strict = open == close;
        let mut from = 0;
        while let Some(at) = title[from..].find(open).map(|i| from + i) {
            let inner_at = at + open.len_utf8();
            from = inner_at;
            if strict && title[..at].chars().next_back().is_some_and(|c| !c.is_whitespace()) {
                continue;
            }
            let end = title[inner_at..].match_indices(close).map(|(i, _)| inner_at + i).find(|&i| {
                !strict || title[i + close.len_utf8()..].chars().next().map_or(true, char::is_whitespace)
            });
            if let Some(end) = end {
                parts.push(clean_title(&title[inner_at..end]));
                from = end + close.len_utf8();
            }
        }
    }
    parts.retain(|part| !part.is_empty());
    parts
}

fn decompose(text: &str) -> String {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if text.is_ascii() || wide.is_empty() {
        return text.to_string();
    }
    let mut out = vec![0u16; wide.len() * 4 + 16];
    let len = unsafe { NormalizeString(NormalizationD, &wide, Some(&mut out)) };
    if len > 0 { String::from_utf16_lossy(&out[..len as usize]) } else { text.to_string() }
}

/// Lower-case words without Latin accents. Indic vowel signs and kana marks stay.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in decompose(&text.to_lowercase()).chars() {
        let mark = matches!(c, '\u{0900}'..='\u{0DFF}' if c != '।' && c != '॥') || matches!(c, '\u{3099}' | '\u{309A}');
        if matches!(c, '\u{0300}'..='\u{036F}' | '\'' | '’') {
            continue;
        } else if c.is_alphanumeric() || mark {
            words.last_mut().unwrap().push(c);
        } else if !words.last().unwrap().is_empty() {
            words.push(String::new());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

pub type Query = Vec<(&'static str, String)>;

/// LRCLIB searches to try, most specific first.
pub fn build_queries(song: &Song) -> Vec<Query> {
    let artist = clean_artist(&song.artist);
    let parts = split_title(&song.title);
    let pair = |artist: &str, track: &str| vec![("artist_name", artist.to_string()), ("track_name", track.to_string())];
    let mut queries: Vec<Query> = quoted_parts(&song.title).iter().map(|name| pair(&artist, name)).collect();
    if parts.len() >= 2 {
        // Nobody agrees on "Artist - Song" or "Song - Artist", so try both.
        queries.push(pair(&parts[0], &parts[1]));
        queries.push(pair(&parts[1], &parts[0]));
    }
    if let Some(first) = parts.first() {
        queries.push(pair(&artist, first));
    }
    queries.push(vec![("q", clean_title(&song.title).replace(['|', '｜'], " "))]);
    if let Some((first, others)) = parts.split_first() {
        // "Song | Same in Bangla | Channel | Singer": one of the other parts may be the artist on file.
        queries.extend(others.iter().take(4).map(|other| vec![("q", format!("{first} {other}"))]));
        queries.push(vec![("track_name", first.clone())]);
    }
    let mut unique: Vec<Query> = Vec::new();
    for query in queries {
        if !unique.contains(&query) {
            unique.push(query);
        }
    }
    unique
}

/// Word overlap of two lists, 0 to 1.
fn overlap(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let shared = a.iter().filter(|word| b.contains(word)).count();
    (2 * shared) as f64 / (a.len() + b.len()) as f64
}

/// How well a record fits the song. 0 means "not this song".
pub fn score(record: &Record, song: &Song) -> f64 {
    if record.synced_lyrics.as_deref().unwrap_or("").is_empty() {
        return 0.0;
    }
    let context = tokenize(&format!("{} {}", song.title, clean_artist(&song.artist)));
    let joined = context.concat();
    let (mut artist, mut artist_words) = (0.0, Vec::new());
    let names = record.artist_name.clone().unwrap_or_default().to_lowercase();
    let names = names.replace(" feat. ", ",").replace(" feat ", ",").replace(" ft. ", ",").replace(" x ", ",");
    for name in names.split([',', '&', ';', '/']) {
        let words = tokenize(name);
        if words.is_empty() {
            continue;
        }
        let whole = words.concat();
        // The joined form also matches channels like "TheWeekndVEVO".
        let fit = if whole.chars().count() > 3 && joined.contains(&whole) {
            1.0
        } else {
            words.iter().filter(|word| context.contains(word)).count() as f64 / words.len() as f64
        };
        if fit > artist {
            (artist, artist_words) = (fit, words);
        }
    }

    let name = record.track_name.clone().unwrap_or_default();
    let without_artist =
        |words: &[String]| words.iter().filter(|word| !artist_words.contains(word)).cloned().collect::<Vec<_>>();
    let tracks = [tokenize(&clean_title(&name)), tokenize(split_title(&name).first().map_or("", |s| s))];
    let all: Vec<Vec<String>> =
        split_title(&song.title).iter().chain(&quoted_parts(&song.title)).map(|part| tokenize(part)).collect();
    // The artist's name is no evidence for the title, unless it is all there is (self-titled songs).
    let named: Vec<_> = all.iter().filter(|part| !without_artist(part).is_empty()).cloned().collect();
    let mut title: f64 = 0.0;
    for part in if named.is_empty() { &all } else { &named } {
        for track in &tracks {
            title = title.max(overlap(track, part)).max(overlap(&without_artist(track), &without_artist(part)));
        }
    }

    let gap = if song.duration > 0.0 { (record.duration.unwrap_or(0.0) - song.duration).abs() } else { f64::MAX };
    let lucky = gap <= 3.0 && title >= 0.9 && tracks[0].len() >= 2;
    if title < 0.6 || (artist < 0.5 && !lucky) {
        return 0.0;
    }
    let length = match gap {
        g if g <= 2.0 => 1.0,
        g if g <= 5.0 => 0.8,
        g if g <= 15.0 => 0.4,
        _ => 0.0,
    };
    title * 3.0 + artist * 2.0 + length * 3.0
}

/// "01:02.5", "01:02.50" and "01:02.500" are all 62.5 seconds.
fn parse_stamp(stamp: &str) -> Option<f64> {
    let (minutes, seconds) = stamp.split_once(':')?;
    let minutes: u32 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().replace(':', ".").parse().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then_some(minutes as f64 * 60.0 + seconds)
}

/// LRC text -> lines in order. Blank lines stay: they mark where singing stops.
pub fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut shift = 0.0;
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(time) = parse_stamp(tag) {
                times.push(time);
            } else if let Some(ms) = tag.strip_prefix("offset:").and_then(|v| v.trim().parse::<f64>().ok()) {
                shift = ms / 1000.0;
            } else {
                break;
            }
            rest = after.trim_start();
        }
        if times.is_empty() {
            continue;
        }
        // Remove <00:12.34> word stamps.
        let mut text = String::new();
        for (i, piece) in rest.split('<').enumerate() {
            match piece.split_once('>') {
                Some((stamp, after)) if i > 0 && parse_stamp(stamp).is_some() => text.push_str(after),
                _ if i > 0 => { text.push('<'); text.push_str(piece) }
                _ => text.push_str(piece),
            }
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.extend(times.into_iter().map(|time| Line { time, text: text.clone() }));
    }
    for line in &mut lines {
        line.time = (line.time - shift).max(0.0);
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

/// The line being sung at `time`, or None before the first one.
pub fn active_line(lines: &[Line], time: f64) -> Option<usize> {
    lines.partition_point(|line| line.time <= time).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str) -> Song {
        Song { title: title.into(), artist: artist.into(), duration: 200.0 }
    }
    fn record(track: &str, artist: &str) -> Record {
        Record {
            track_name: Some(track.into()),
            artist_name: Some(artist.into()),
            duration: Some(200.0),
            synced_lyrics: Some("[00:01.00]x".into()),
        }
    }

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title("Blinding Lights (Official Video)"), "Blinding Lights");
        assert_eq!(clean_title("Love Story (Taylor's Version) [Official Lyric Video]"), "Love Story (Taylor's Version)");
        assert_eq!(clean_title("Closer ft. Halsey"), "Closer");
        assert_eq!(clean_title("Hello Official Music Video"), "Hello");
        assert_eq!(clean_title("Video"), "Video");
        assert_eq!(clean_title("Broken (bracket"), "Broken (bracket");
    }

    #[test]
    fn matches_different_title_styles() {
        for (title, channel, track, artist) in [
            ("The Weeknd - Blinding Lights (Official Video)", "TheWeekndVEVO", "Blinding Lights", "The Weeknd"),
            ("Blinding Lights - The Weeknd", "Lyrics Channel", "Blinding Lights", "The Weeknd"),
            ("Hello", "Adele - Topic", "Hello", "Adele"),
            ("BTS (방탄소년단) 'Dynamite' Official MV", "HYBE LABELS", "Dynamite", "BTS"),
            ("YOASOBI「アイドル」 Official Music Video", "Ayase / YOASOBI", "アイドル", "YOASOBI"),
            ("Kesariya - Brahmastra | Ranbir Kapoor | Pritam | Arijit Singh", "Sony Music India", "Kesariya", "Pritam, Arijit Singh"),
            ("Beyoncé - Halo", "BeyoncéVEVO", "Halo", "Beyonce"),
            ("तुम ही हो - अरिजीत सिंह", "T-Series", "तुम ही हो", "अरिजीत सिंह"),
            ("Black Sabbath - Black Sabbath", "x", "Black Sabbath", "Black Sabbath"),
        ] {
            assert!(score(&record(track, artist), &song(title, channel)) > 0.0, "{title}");
        }
    }

    #[test]
    fn rejects_other_songs() {
        let video = song("The Weeknd - Blinding Lights", "TheWeekndVEVO");
        for (track, artist) in [("Save Your Tears", "The Weeknd"), ("Unrelated", "Nobody"), ("The Weeknd", "The Weeknd")] {
            assert_eq!(score(&record(track, artist), &video), 0.0, "{track}");
        }
        assert_eq!(score(&record("Silent", "Band"), &song("Band - Listen", "Band")), 0.0);
        assert_eq!(score(&record("Hello", "Someone Else"), &song("Hello", "Adele")), 0.0);
        let slug = song("Devon Again - slug (VEVO DSCVR Artists To Watch 2027)", "DevonAgainVEVO");
        assert_eq!(score(&record("Nosebleeds (with Devon Again)", "Someone, Devon Again"), &slug), 0.0);
    }

    #[test]
    fn searches_both_orders() {
        let queries = build_queries(&song("The Weeknd - Blinding Lights (Official Video)", "Uploader"));
        assert_eq!(queries[0], vec![("artist_name", "The Weeknd".into()), ("track_name", "Blinding Lights".to_string())]);
        assert_eq!(queries[1][0].1, "Blinding Lights");
    }

    #[test]
    fn finds_songs_filed_under_another_artist_name() {
        let video = Song {
            title: "Gulbahar | গুলবাহার | Ishaan এর Gaan | Shuvendu Das Shuvo | Official Music Video".into(),
            artist: "Ishaan এর Gaan".into(),
            duration: 263.0,
        };
        let queries = build_queries(&video);
        assert!(queries.contains(&vec![("q", "Gulbahar Shuvendu Das Shuvo".to_string())]));
        assert!(queries.contains(&vec![("track_name", "Gulbahar".to_string())]));
        let found = |artist: &str, duration| score(&Record { duration: Some(duration), ..record("Gulbahar", artist) }, &video);
        assert!(found("Ishaan & Shuvendu Das Shuvo", 252.0) > 0.0);
        assert_eq!(found("Ömer Faruk Bostan", 263.0), 0.0); // another song with the same name and length
    }

    #[test]
    fn parses_lrc() {
        let times = |lrc| parse_lrc(lrc).iter().map(|line| line.time).collect::<Vec<_>>();
        assert_eq!(times("[00:10.5]a\n[00:20.50]b\n[00:30.500]c"), [10.5, 20.5, 30.5]);
        let lines = parse_lrc("[ar:x]\n[offset:500]\n[00:10.00][00:20.00]again\n[00:15.00]\n[00:30.00]<00:30.00>one <00:31.00>two");
        let got: Vec<_> = lines.iter().map(|l| (l.time, l.text.as_str())).collect();
        assert_eq!(got, [(9.5, "again"), (14.5, ""), (19.5, "again"), (29.5, "one two")]);
        assert_eq!([5.0, 9.5, 14.0, 99.0].map(|t| active_line(&lines, t)), [None, Some(0), Some(0), Some(3)]);
    }
}
