/**
 * Main Orchestrator - follows the current video, finds its lyrics and keeps
 * the glass panel and karaoke view in step with playback.
 */
import { CONFIDENT_SCORE, activeIndex, buildQueries, cleanTitle, parseLrc, pickBest } from './matching.js';
import { GlassPanel } from './panel.js';
import { Karaoke } from './karaoke.js';
import { Romanizer } from './romanization.js';

const CACHE_LIMIT = 100;
const CACHE_DAYS = 30;

const settings = { enabled: true, fontSize: 20, romanize: false, box: null };

/** Everything about the video on screen. Replaced as a whole when the video changes. */
let current = emptyVideo(null);
let player = null;

function emptyVideo(id) {
  return {
    id,
    info: null, // { id, title, author, duration, category }
    wanted: false, // show the panel for this video
    forced: false, // the user asked for it, although it isn't music
    saved: {}, // { offset, lyricId } remembered for this video
    record: null, // the LRCLIB record on screen
    lines: []
  };
}

// ---------- browser helpers ----------

async function request(message) {
  const reply = await chrome.runtime.sendMessage(message);
  if (!reply || reply.error) throw new Error(reply?.error || 'No reply');
  return reply.data;
}

const saveSettings = (changes) => {
  Object.assign(settings, changes);
  chrome.storage.sync.set(changes).catch(() => {});
};

const saveVideo = (changes) => {
  Object.assign(current.saved, changes);
  chrome.storage.local.set({ [`video:${current.id}`]: current.saved }).catch(() => {});
};

async function readCache(id) {
  const { lyricsCache = {} } = await chrome.storage.local.get('lyricsCache');
  const entry = lyricsCache[id];
  return entry && Date.now() - entry.at < CACHE_DAYS * 864e5 ? entry.record : null;
}

async function writeCache(id, record) {
  const { lyricsCache = {} } = await chrome.storage.local.get('lyricsCache');
  const { trackName, artistName, syncedLyrics, plainLyrics, instrumental } = record;
  lyricsCache[id] = { at: Date.now(), record: { id: record.id, trackName, artistName, syncedLyrics, plainLyrics, instrumental } };
  const newest = Object.entries(lyricsCache).sort((a, b) => b[1].at - a[1].at).slice(0, CACHE_LIMIT);
  await chrome.storage.local.set({ lyricsCache: Object.fromEntries(newest) });
}

const videoIdFromUrl = () =>
  location.pathname === '/watch' ? new URLSearchParams(location.search).get('v') : null;

const getVideo = () => player?.querySelector('video') || null;
const inAd = () => !!player?.classList.contains('ad-showing');

/** Asks bridge.js, which can see YouTube's player. It answers before this returns. */
function askPlayer() {
  let info = null;
  const receive = (e) => { info = JSON.parse(e.detail); };
  document.addEventListener('ytlg-info', receive);
  document.dispatchEvent(new CustomEvent('ytlg-ask'));
  document.removeEventListener('ytlg-info', receive);
  return info;
}

async function waitForInfo(video) {
  for (let i = 0; i < 80 && video === current; i++) {
    const info = askPlayer();
    if (info?.id === video.id) return info;
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  return null;
}

// ---------- panel ----------

const offset = () => current.saved.offset || 0;

function setOffset(seconds) {
  const rounded = Math.round(seconds * 10) / 10 || 0;
  saveVideo({ offset: rounded });
  panel.setOffset(rounded);
}

function seek(time) {
  const video = getVideo();
  if (video && !inAd()) video.currentTime = Math.max(0, time + offset() + 0.01);
}

const panel = new GlassPanel({
  onClose: () => toggle(),
  onSeek: (line) => seek(line.time),
  onSyncHere: (line) => { if (getVideo() && !inAd()) setOffset(getVideo().currentTime - line.time); },
  onNudge: (seconds) => setOffset(offset() + seconds),
  onResetTiming: () => setOffset(0),
  onFontSize: (delta) => {
    saveSettings({ fontSize: Math.min(40, Math.max(12, settings.fontSize + delta)) });
    panel.setFontSize(settings.fontSize);
  },
  onKaraoke: openKaraoke,
  onRomanize: () => {
    saveSettings({ romanize: !settings.romanize });
    if (current.record) showRecord(current.record);
  },
  onSearch: search,
  onPick: (record) => {
    saveVideo({ lyricId: record.id, offset: 0 });
    writeCache(current.id, record).catch(() => {});
    panel.toggleSearch(false);
    showRecord(record);
  },
  onLayout: (box) => saveSettings({ box })
});

const karaoke = new Karaoke({
  onSeek: seek,
  onPlayPause: () => {
    const video = getVideo();
    if (video?.paused) video.play();
    else video?.pause();
  }
});

function openKaraoke() {
  const video = current;
  if (!video.lines.length) return;
  karaoke.open({
    lines: video.lines.filter((line) => line.text),
    title: video.record.trackName,
    artist: video.record.artistName,
    artUrl: `https://i.ytimg.com/vi/${video.id}/hqdefault.jpg`,
    romanized: settings.romanize,
    getTime: () => (inAd() || !getVideo() ? null : getVideo().currentTime - offset())
  });
}

const openSearch = () => panel.toggleSearch(true, current.info ? cleanTitle(current.info.title) : '');

function withRomanization(line) {
  return settings.romanize && Romanizer.needsRomanization(line.text)
    ? { ...line, romanized: Romanizer.romanize(line.text) }
    : line;
}

function showRecord(record) {
  current.record = record;
  panel.setHeading(record.trackName, record.artistName);
  panel.setRomanize({
    available: Romanizer.needsRomanization(record.syncedLyrics || record.plainLyrics || ''),
    on: settings.romanize
  });
  current.lines = record.syncedLyrics ? parseLrc(record.syncedLyrics).map(withRomanization) : [];
  if (current.lines.length) {
    panel.showSynced(current.lines);
    panel.setOffset(offset());
  } else if (record.plainLyrics) {
    panel.showPlain(record.plainLyrics.split(/\r?\n/).map((text) => withRomanization({ text })));
  } else {
    panel.showMessage(record.instrumental ? 'This one is instrumental.' : 'These lyrics are empty.', 'Search', openSearch);
  }
}

// ---------- finding lyrics ----------

async function findLyrics(video) {
  let best = null;
  let failure = null;
  for (const params of buildQueries(video.info)) {
    let results;
    try {
      results = await request({ type: 'search', params });
    } catch (error) {
      failure = error;
      break; // the service is struggling, so don't pile on
    }
    if (video !== current) return null;
    const found = pickBest(results, video.info);
    if (found && found.score > (best?.score || 0)) best = found;
    if (best?.score >= CONFIDENT_SCORE) break;
  }
  if (!best && failure) throw failure;
  return best?.result || null;
}

async function load() {
  const video = current;
  panel.toggleSearch(false);
  panel.setHeading('Lyrics');
  panel.setRomanize({ available: false, on: false });
  panel.showMessage('Finding lyrics…');
  try {
    const key = `video:${video.id}`;
    video.saved = (await chrome.storage.local.get(key))[key] || {};
    video.info = await waitForInfo(video);
    if (video !== current) return;

    // Only music is looked up automatically, so other titles never leave the browser.
    video.wanted = video.forced || !!video.saved.lyricId || video.info?.category === 'Music';
    if (!video.wanted) return;
    if (!video.info) {
      panel.showMessage("Couldn't read this video's title.", 'Search', openSearch);
      return;
    }
    panel.setHeading(video.info.title);

    let record = await readCache(video.id);
    if (!record) {
      record = video.saved.lyricId
        ? await request({ type: 'get', id: video.saved.lyricId })
        : await findLyrics(video);
      if (record) await writeCache(video.id, record);
    }
    if (video !== current) return;
    if (record) showRecord(record);
    else panel.showMessage('No lyrics found for this video.', 'Search', openSearch);
  } catch (error) {
    if (video !== current) return;
    console.warn('[Glass Lyrics]', error);
    panel.showMessage("Couldn't reach the lyrics service.", 'Try again', load);
  }
}

async function search(text) {
  const video = current;
  panel.showSearchStatus('Searching…');
  try {
    const list = (await request({ type: 'search', params: { q: text } })) || [];
    if (video !== current) return;
    const usable = list.filter((record) => record.syncedLyrics || record.plainLyrics);
    if (usable.length) panel.showSearchResults(usable);
    else panel.showSearchStatus('Nothing found. Try just the song name.');
  } catch {
    if (video === current) panel.showSearchStatus("Couldn't reach the lyrics service. Try again.");
  }
}

// ---------- showing and hiding ----------

function show() {
  if (!current.id) return;
  if (!settings.enabled) saveSettings({ enabled: true });
  if (!current.wanted) {
    current.forced = current.wanted = true;
    load();
  } else if (!current.record) {
    load();
  }
  tick();
}

function toggle() {
  if (!current.id) return;
  if (!settings.enabled || !current.wanted) {
    show();
    return;
  }
  // Closing it on a video that isn't music shouldn't switch lyrics off everywhere.
  if (current.forced) current.forced = current.wanted = false;
  else saveSettings({ enabled: false });
  tick();
}

/** A small music-note button in YouTube's own control bar. */
function ensurePlayerButton() {
  const controls = player.querySelector('.ytp-right-controls');
  if (!controls || controls.querySelector('.ytlg-player-button')) return;
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'ytp-button ytlg-player-button';
  button.title = 'Lyrics';
  button.setAttribute('aria-label', 'Show or hide lyrics');
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', 'M12 3v10.55A4 4 0 1 0 14 17V7h4V3z');
  path.setAttribute('fill', 'currentColor');
  svg.append(path);
  button.append(svg);
  button.addEventListener('click', (e) => {
    e.stopPropagation();
    toggle();
  });
  controls.prepend(button);
}

function tick() {
  if (!chrome.runtime?.id) {
    // The extension was updated or removed while this page stayed open.
    clearInterval(timer);
    karaoke.close();
    panel.root.remove();
    document.querySelector('.ytlg-player-button')?.remove();
    return;
  }

  const id = videoIdFromUrl();
  if (id !== current.id) {
    current = emptyVideo(id);
    karaoke.close();
    if (id && settings.enabled) load();
  }

  player = document.getElementById('movie_player');
  if (!player) return;
  panel.attach(player);
  ensurePlayerButton();

  // During ads the video's clock belongs to the ad, so step aside.
  const visible = !!current.id && settings.enabled && current.wanted && !inAd();
  panel.setVisible(visible);
  if (visible && current.lines.length && getVideo()) {
    panel.setActive(activeIndex(current.lines, getVideo().currentTime - offset()));
  }
}

// ---------- start ----------

chrome.runtime.onMessage.addListener((message) => {
  if (message.type === 'toggle') toggle();
  if (message.type === 'show') show();
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area !== 'sync') return;
  for (const [key, { newValue }] of Object.entries(changes)) {
    if (key in settings && newValue !== undefined) settings[key] = newValue;
  }
  if (changes.fontSize) panel.setFontSize(settings.fontSize);
  if (changes.enabled && settings.enabled && current.id && !current.record) load();
});

let timer = 0;
chrome.storage.sync.get(Object.keys(settings)).then((stored) => {
  Object.assign(settings, stored);
  if (settings.box) panel.setBox(settings.box);
  panel.setFontSize(settings.fontSize);
  timer = setInterval(tick, 100);
});
