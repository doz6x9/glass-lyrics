/**
 * Matching Module - pure functions that turn a video title into searches,
 * decide whether a search result is really that song, and parse LRC text.
 */

const NOISE =
  /\b(official|video|audio|lyrics?|lyrical|visuali[sz]er|hd|hq|4k|8k|mv|m\/v|remaster(ed)?|prod|feat|ft|full song|explicit|clean version|color coded)\b/i;
const TRAILING_NOISE =
  /\s+(the\s+)?(official\s+)?(music\s+|lyrics?\s+|lyrical\s+|full\s+)?(video|audio|visuali[sz]er|lyrics|m\/v|mv)(\s+(song|hd|4k))*\s*$/i;

/** Drop "(Official Video)", "ft. X" and similar, but keep "(Remix)" or "(Taylor's Version)". */
export function cleanTitle(title) {
  return title
    .replace(/[([{【]([^)\]}】]*)[)\]}】]/g, (whole, inner) => (NOISE.test(inner) ? ' ' : whole))
    .replace(/\s(feat|ft)\.?\s.*?(?=\s[-–—|]\s|$)/i, ' ')
    .replace(TRAILING_NOISE, '')
    .replace(/["“”]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

export const cleanChannel = (name) =>
  name.replace(/\s*-\s*Topic$/i, '').replace(/\s*VEVO$/i, '').trim();

/** "Artist - Song | Film" -> ["Artist", "Song", "Film"] */
const splitTitle = (title) =>
  title.split(/\s+[-–—]\s+|\s*[|｜]+\s*|:\s+/).map(cleanTitle).filter(Boolean);

/** Song names in quotes: BTS 'Dynamite' Official MV, YOASOBI「アイドル」 */
const quotedParts = (title) => [
  ...title.matchAll(/(?:^|\s)["“'‘]([^"”’]{2,}?)["”'’](?=\s|$)/g),
  ...title.matchAll(/[「『]([^」』]+)[」』]/g)
].map((m) => cleanTitle(m[1])).filter(Boolean);

export function tokenize(text) {
  const plain = text
    .toLowerCase()
    .normalize('NFD')
    .replace(/[̀-ͯ'’]/g, '') // Latin accents only; Indic vowel signs must stay
    .normalize('NFC');
  return plain.match(/[\p{L}\p{M}\p{N}]+/gu) || [];
}

/** LRCLIB searches to try for { title, author }, most specific first. */
export function buildQueries(video) {
  const channel = cleanChannel(video.author || '');
  const parts = splitTitle(video.title);
  const quoted = quotedParts(video.title);
  const queries = [];
  for (const name of quoted) queries.push({ artist_name: channel, track_name: name });
  if (/\s[-–—]\s/.test(video.title) && parts.length >= 2) {
    // Nobody agrees on "Artist - Song" or "Song - Artist", so try both.
    queries.push({ artist_name: parts[0], track_name: parts[1] });
    queries.push({ artist_name: parts[1], track_name: parts[0] });
  }
  if (parts[0]) queries.push({ artist_name: channel, track_name: parts[0] });
  queries.push({ q: cleanTitle(video.title).replace(/[|｜]/g, ' ') });
  if (parts[0]) queries.push({ track_name: parts[0] });

  const seen = new Set();
  return queries.filter((query) => {
    const key = JSON.stringify(query);
    return !seen.has(key) && seen.add(key);
  });
}

/** Word overlap of two token lists, 0 to 1. */
function overlap(a, b) {
  const A = new Set(a);
  const B = new Set(b);
  if (!A.size || !B.size) return 0;
  let shared = 0;
  for (const word of A) if (B.has(word)) shared++;
  return (2 * shared) / (A.size + B.size);
}

/** A score this high means right title, right artist, synced and near-identical length. */
export const CONFIDENT_SCORE = 8.5;

/** How well an LRCLIB result fits { title, author, duration }. 0 means "not this song". */
export function scoreResult(result, video) {
  if (!result.syncedLyrics && !result.plainLyrics) return 0;

  const context = video.title + ' ' + cleanChannel(video.author || '');
  const contextWords = new Set(tokenize(context));
  const contextJoined = tokenize(context).join('');
  let artist = 0;
  let artistWords = [];
  for (const name of (result.artistName || '').split(/,|&|;|\/|\bfeat\b\.?|\bft\b\.?|\sx\s/i)) {
    const words = tokenize(name);
    if (!words.length) continue;
    const joined = words.join('');
    // Joined form also matches channels like "TheWeekndVEVO".
    const score = joined.length > 3 && contextJoined.includes(joined)
      ? 1
      : words.filter((w) => contextWords.has(w)).length / words.length;
    if (score > artist) [artist, artistWords] = [score, words];
  }

  const trackName = result.trackName || '';
  const withoutArtist = (words) => words.filter((word) => !artistWords.includes(word));
  const tracks = [cleanTitle(trackName), splitTitle(trackName)[0] || ''].map(tokenize);
  const allParts = [...splitTitle(video.title), ...quotedParts(video.title)].map(tokenize);
  // The artist's name is not evidence for the song title, unless it is all there is (self-titled songs).
  const named = allParts.filter((words) => withoutArtist(words).length);
  let title = 0;
  for (const part of named.length ? named : allParts) {
    for (const track of tracks) {
      title = Math.max(title, overlap(track, part), overlap(withoutArtist(track), withoutArtist(part)));
    }
  }

  const gap = video.duration ? Math.abs((result.duration || 0) - video.duration) : Infinity;
  if (title < 0.6) return 0;
  // Without the artist, only an exact multi-word title of the same length will do.
  if (artist < 0.5 && !(gap <= 3 && title >= 0.9 && tracks[0].length >= 2)) return 0;

  const length = gap <= 2 ? 1 : gap <= 5 ? 0.8 : gap <= 15 ? 0.4 : 0;
  return title * 3 + artist * 2 + length * 3 + (result.syncedLyrics ? 2 : 0);
}

export function pickBest(results, video) {
  let best = null;
  for (const result of results || []) {
    const score = scoreResult(result, video);
    if (score > (best?.score || 0)) best = { result, score };
  }
  return best;
}

const STAMP = /(\d+):(\d+)(?:[.:](\d+))?/;
/** "01:02.5", "01:02.50" and "01:02.500" are all 62.5 seconds. */
function toSeconds(stamp) {
  const [, min, sec, frac] = STAMP.exec(stamp);
  return Number(min) * 60 + Number(sec) + (frac ? Number(`0.${frac}`) : 0);
}

/**
 * LRC text -> [{ time, endTime, text, words? }] in order.
 * Blank lines are kept: they mark where singing stops.
 * `words` is only present when the file really has <mm:ss.xx> word stamps.
 */
export function parseLrc(lrc) {
  const shift = Number(/\[offset:\s*([+-]?\d+)\s*\]/i.exec(lrc)?.[1] || 0) / 1000;
  const lines = [];
  for (const raw of lrc.split(/\r?\n/)) {
    const match = /^\s*((?:\[\d+:\d+(?:[.:]\d+)?\]\s*)+)(.*)$/.exec(raw);
    if (!match) continue;
    const text = match[2].replace(/<[\d:.]+>/g, ' ').replace(/\s+/g, ' ').trim();
    const words = [...match[2].matchAll(/<(\d+:\d+(?:[.:]\d+)?)>([^<]+)/g)]
      .map((m) => ({ time: Math.max(0, toSeconds(m[1]) - shift), word: m[2].trim() }))
      .filter((w) => w.word);
    for (const stamp of match[1].matchAll(/\[([^\]]+)\]/g)) {
      const line = { time: Math.max(0, toSeconds(stamp[1]) - shift), text };
      if (words.length) line.words = words;
      lines.push(line);
    }
  }
  lines.sort((a, b) => a.time - b.time);
  lines.forEach((line, i) => { line.endTime = lines[i + 1]?.time ?? line.time + 8; });
  return lines;
}

/** Index of the line being sung at `time`, or -1 before the first one. */
export function activeIndex(lines, time) {
  let low = 0;
  let high = lines.length;
  while (low < high) {
    const mid = (low + high) >> 1;
    if (lines[mid].time <= time) low = mid + 1;
    else high = mid;
  }
  return low - 1;
}
