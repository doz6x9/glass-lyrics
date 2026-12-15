/**
 * Glass Panel Module - the draggable lyrics panel that sits on top of the video.
 * Only draws and reports clicks; main.js decides what happens.
 */

const CONTROL_BAR = 64; // keep clear of YouTube's bottom controls
const MIN_WIDTH = 240;
const MIN_HEIGHT = 170;
const SCROLL_PAUSE = 4000; // after the user scrolls, wait this long before following again

const clamp = (value, low, high) => Math.min(Math.max(value, low), Math.max(low, high));

function el(tag, className, props = {}, ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  Object.assign(node, props);
  node.append(...children);
  return node;
}

function button(text, label, onclick, className = '') {
  const node = el('button', `ytlg-btn ${className}`, { type: 'button', textContent: text, title: label, onclick });
  node.setAttribute('aria-label', label);
  return node;
}

export class GlassPanel {
  /**
   * @param {object} on - onClose, onSeek(line), onSyncHere(line), onNudge(seconds),
   *   onResetTiming, onFontSize(delta), onKaraoke, onRomanize, onSearch(text),
   *   onPick(result), onLayout({ x, y, w, h })
   */
  constructor(on) {
    this.on = on;
    this.box = { x: 1, y: 0.35, w: 340, h: 330 }; // x and y are 0..1 of the free space
    this.player = null;
    this.synced = false;
    this.active = -1;
    this.pauseUntil = 0;
    this.build();
    this.sizeWatcher = new ResizeObserver(() => this.layout());
  }

  build() {
    this.song = el('div', 'ytlg-song');
    this.artist = el('div', 'ytlg-artist');
    const head = el('div', 'ytlg-head', {},
      el('div', 'ytlg-meta', {}, this.song, this.artist),
      button('✕', 'Hide lyrics', () => this.on.onClose(), 'ytlg-close'));

    this.body = el('div', 'ytlg-body', { tabIndex: 0 });
    this.input = el('input', 'ytlg-input', { type: 'text', placeholder: 'Song and artist' });
    this.input.setAttribute('aria-label', 'Song and artist');
    this.results = el('div', 'ytlg-results');
    const form = el('form', 'ytlg-form', {}, this.input,
      el('button', 'ytlg-btn ytlg-solid', { type: 'submit', textContent: 'Search' }));
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      const text = this.input.value.trim();
      if (text) this.on.onSearch(text);
    });
    this.search = el('div', 'ytlg-search', { hidden: true }, form, this.results);

    this.offset = button('0s', 'Reset timing', () => this.on.onResetTiming(), 'ytlg-offset');
    this.timing = el('div', 'ytlg-group', { hidden: true },
      button('−', 'Show lyrics 0.5 seconds earlier', () => this.on.onNudge(-0.5)),
      this.offset,
      button('+', 'Show lyrics 0.5 seconds later', () => this.on.onNudge(0.5)));
    this.roman = button('Aa', 'Show pronunciation in Latin letters', () => this.on.onRomanize());
    this.roman.hidden = true;
    this.karaoke = button('⛶', 'Fullscreen karaoke', () => this.on.onKaraoke());
    this.karaoke.hidden = true;
    this.searchToggle = button('Search', 'Find different lyrics', () => this.toggleSearch());
    const tools = el('div', 'ytlg-tools', {},
      this.timing,
      el('div', 'ytlg-group', {},
        button('A−', 'Smaller text', () => this.on.onFontSize(-2)),
        button('A+', 'Larger text', () => this.on.onFontSize(2)),
        this.roman, this.karaoke),
      this.searchToggle);

    const grip = el('div', 'ytlg-grip', { title: 'Drag to resize' });
    this.root = el('section', 'ytlg', { hidden: true }, head, this.search, this.body, tools, grip);
    this.root.setAttribute('aria-label', 'Lyrics');

    // Clicks and typing here must not play/pause the video or trigger YouTube shortcuts.
    for (const type of ['click', 'dblclick', 'mousedown', 'mouseup', 'pointerdown', 'pointerup', 'keydown',
      'keyup', 'keypress', 'wheel', 'touchstart', 'touchend', 'contextmenu']) {
      this.root.addEventListener(type, (e) => e.stopPropagation(), { passive: true });
    }
    for (const type of ['wheel', 'touchmove']) {
      this.body.addEventListener(type, () => { this.pauseUntil = Date.now() + SCROLL_PAUSE; }, { passive: true });
    }

    this.makeDraggable(head, (start, dx, dy) => {
      this.box.x = this.toFraction(start.left + dx, this.player.clientWidth - start.w - 24);
      this.box.y = this.toFraction(start.top + dy, this.player.clientHeight - CONTROL_BAR - start.h - 12);
    });
    this.makeDraggable(grip, (start, dx, dy) => {
      const w = clamp(start.w + dx, MIN_WIDTH, this.player.clientWidth - start.left - 12);
      const h = clamp(start.h + dy, MIN_HEIGHT, this.player.clientHeight - CONTROL_BAR - start.top);
      // Re-derive x and y so the top-left corner stays put while resizing.
      this.box = {
        x: this.toFraction(start.left, this.player.clientWidth - w - 24),
        y: this.toFraction(start.top, this.player.clientHeight - CONTROL_BAR - h - 12),
        w, h
      };
    });
  }

  toFraction(position, free) {
    return free > 0 ? clamp((position - 12) / free, 0, 1) : 0;
  }

  makeDraggable(handle, move) {
    handle.addEventListener('pointerdown', (e) => {
      if (e.button !== 0 || e.target.closest('button')) return;
      const { offsetLeft: left, offsetTop: top, offsetWidth: w, offsetHeight: h } = this.root;
      const start = { left, top, w, h };
      handle.setPointerCapture(e.pointerId);
      this.root.classList.add('ytlg-moving');
      const onMove = (ev) => {
        move(start, ev.clientX - e.clientX, ev.clientY - e.clientY);
        this.layout();
      };
      handle.addEventListener('pointermove', onMove);
      handle.addEventListener('lostpointercapture', () => {
        handle.removeEventListener('pointermove', onMove);
        this.root.classList.remove('ytlg-moving');
        this.on.onLayout({ ...this.box });
      }, { once: true });
    });
  }

  attach(player) {
    if (this.player === player && this.root.parentNode === player) return;
    this.sizeWatcher.disconnect();
    this.player = player;
    player.append(this.root);
    this.sizeWatcher.observe(player);
  }

  setVisible(visible) {
    if (this.root.hidden === !visible) return;
    this.root.hidden = !visible;
    this.layout();
  }

  setBox(box) {
    Object.assign(this.box, box);
    this.layout();
  }

  setFontSize(size) {
    this.root.style.setProperty('--ytlg-size', size + 'px');
    this.centre(false);
  }

  layout() {
    if (!this.player || this.root.hidden) return;
    const width = this.player.clientWidth;
    const height = this.player.clientHeight - CONTROL_BAR;
    const w = clamp(this.box.w, Math.min(MIN_WIDTH, width - 24), width - 24);
    const h = clamp(this.box.h, Math.min(MIN_HEIGHT, height - 12), height - 12);
    Object.assign(this.root.style, {
      width: w + 'px',
      height: h + 'px',
      left: 12 + this.box.x * Math.max(0, width - w - 24) + 'px',
      top: 12 + this.box.y * Math.max(0, height - h - 12) + 'px'
    });
    this.centre(false);
  }

  setHeading(song, artist = '') {
    this.song.textContent = song;
    this.song.title = song;
    this.artist.textContent = artist;
  }

  setOffset(seconds) {
    const sign = seconds > 0 ? '+' : seconds < 0 ? '−' : '';
    this.offset.textContent = `${sign}${Math.abs(seconds)}s`;
  }

  /** A status line, optionally with one button. */
  showMessage(text, action, onclick) {
    this.reset();
    const note = el('div', 'ytlg-note', {}, el('p', '', { textContent: text }));
    if (action) note.append(button(action, action, onclick, 'ytlg-solid'));
    this.body.replaceChildren(note);
  }

  showSynced(lines) {
    this.reset();
    this.synced = true;
    this.timing.hidden = this.karaoke.hidden = false;
    this.body.replaceChildren(...lines.map((line) => {
      const node = el('p', 'ytlg-line', {
        textContent: line.text || '♪',
        title: 'Click to jump here. Shift+click if this line is being sung now.',
        onclick: (e) => {
          this.pauseUntil = 0;
          if (e.shiftKey) this.on.onSyncHere(line);
          else this.on.onSeek(line);
        }
      });
      if (line.romanized) node.append(el('span', 'ytlg-roman', { textContent: line.romanized }));
      return node;
    }));
  }

  showPlain(lines) {
    this.reset();
    this.body.classList.add('ytlg-plain');
    this.body.replaceChildren(
      el('p', 'ytlg-hint', { textContent: 'No timing available for this song. Scroll to follow along.' }),
      ...lines.map((line) => {
        const node = el('p', 'ytlg-line', { textContent: line.text || ' ' });
        if (line.romanized) node.append(el('span', 'ytlg-roman', { textContent: line.romanized }));
        return node;
      }));
  }

  reset() {
    this.synced = false;
    this.active = -1;
    this.pauseUntil = 0;
    this.timing.hidden = this.karaoke.hidden = true;
    this.body.classList.remove('ytlg-plain');
    this.body.scrollTop = 0;
  }

  setActive(index) {
    if (!this.synced) return;
    if (index !== this.active) {
      this.body.children[this.active]?.classList.remove('ytlg-active');
      this.active = index;
      this.body.children[index]?.classList.add('ytlg-active');
      this.centre();
    } else if (this.pauseUntil && Date.now() > this.pauseUntil) {
      this.pauseUntil = 0;
      this.centre();
    }
  }

  centre(smooth = true) {
    const line = this.synced ? this.body.children[this.active] : null;
    if (!line || Date.now() < this.pauseUntil) return;
    this.body.scrollTo({
      top: line.offsetTop - this.body.clientHeight / 2 + line.offsetHeight / 2,
      behavior: smooth && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 'smooth' : 'auto'
    });
  }

  setRomanize({ available, on }) {
    this.roman.hidden = !available;
    this.roman.setAttribute('aria-pressed', String(on));
  }

  toggleSearch(open = this.search.hidden, text) {
    this.search.hidden = !open;
    this.body.hidden = open;
    this.searchToggle.textContent = open ? 'Back' : 'Search';
    this.results.replaceChildren();
    if (!open) return this.centre(false);
    if (text !== undefined) this.input.value = text;
    this.input.focus();
    this.input.select();
  }

  showSearchStatus(text) {
    this.results.replaceChildren(el('p', 'ytlg-hint', { textContent: text }));
  }

  showSearchResults(list) {
    const length = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
    this.results.replaceChildren(...list.map((result) =>
      el('button', 'ytlg-result', { type: 'button', onclick: () => this.on.onPick(result) },
        el('span', 'ytlg-result-title', { textContent: result.trackName }),
        el('span', 'ytlg-result-sub', {
          textContent: `${result.artistName} · ${length(result.duration || 0)} · ${result.syncedLyrics ? 'synced' : 'not synced'}`
        }))));
  }
}
