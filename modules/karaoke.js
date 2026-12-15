/**
 * Karaoke Module - full-window lyrics with album art and colours from the thumbnail.
 */
import { ColorExtractor } from './color-utils.js';
import { LyricsRenderer } from './lyrics/LyricsRenderer.js';

export class Karaoke {
  /** @param {object} on - onSeek(time), onPlayPause() */
  constructor(on) {
    this.on = on;
    this.root = null;
    this.renderer = null;
    this.frame = 0;
    this.handleKey = this.handleKey.bind(this);
  }

  get isOpen() {
    return this.root !== null;
  }

  /** @param {() => number|null} getTime - current lyric time, or null to hold still */
  open({ lines, title, artist, artUrl, romanized, getTime }) {
    this.close();

    const background = document.createElement('div');
    background.className = 'ytlg-k-background';
    const art = document.createElement('img');
    art.src = artUrl;
    art.alt = '';
    const name = document.createElement('div');
    name.className = 'ytlg-k-title';
    name.textContent = title;
    const by = document.createElement('div');
    by.className = 'ytlg-k-artist';
    by.textContent = artist;
    const info = document.createElement('div');
    info.className = 'ytlg-k-info';
    info.append(art, name, by);
    const lyrics = document.createElement('div');
    lyrics.id = 'fullscreen-lyrics-container';
    const exit = document.createElement('button');
    exit.type = 'button';
    exit.className = 'ytlg-btn ytlg-solid ytlg-k-exit';
    exit.textContent = 'Exit (Esc)';
    exit.addEventListener('click', () => this.close());

    this.root = document.createElement('div');
    this.root.className = 'ytlg-k';
    this.root.setAttribute('role', 'dialog');
    this.root.setAttribute('aria-label', 'Fullscreen karaoke');
    this.root.append(background, info, lyrics, exit);
    // In browser fullscreen only the fullscreen element's children are visible.
    (document.fullscreenElement || document.body).append(this.root);
    exit.focus();

    this.renderer = new LyricsRenderer(lyrics, lines, {
      highlightMode: lines.some((line) => line.words) ? 'word' : 'line',
      showRomanization: romanized
    });
    this.renderer.OnSeekRequest.Connect((time) => this.on.onSeek(time));
    document.addEventListener('keydown', this.handleKey, true);
    this.tint(background, artUrl);

    let last = null;
    const draw = () => {
      const time = getTime();
      if (time !== null) {
        this.renderer.Animate(time, 1 / 60, last === null || Math.abs(time - last) > 1);
        last = time;
      }
      this.frame = requestAnimationFrame(draw);
    };
    this.frame = requestAnimationFrame(draw);
  }

  async tint(background, artUrl) {
    try {
      const [first, second = first] = await ColorExtractor.extractDominantColors(artUrl, 2);
      background.style.background = `linear-gradient(180deg, ${first}, ${second})`;
    } catch {
      // Keep the plain dark background from the stylesheet.
    }
  }

  handleKey(e) {
    if (e.key === 'Escape') this.close();
    else if (e.key === ' ' && e.target.tagName !== 'BUTTON') this.on.onPlayPause();
    else return;
    e.preventDefault();
    e.stopImmediatePropagation(); // otherwise YouTube reacts to the same key
  }

  close() {
    if (!this.root) return;
    cancelAnimationFrame(this.frame);
    document.removeEventListener('keydown', this.handleKey, true);
    this.renderer.Destroy();
    this.root.remove();
    this.root = this.renderer = null;
  }
}
