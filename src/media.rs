//! Follows whatever Windows says is playing and keeps its lyrics at hand.
//! Runs on its own thread, because the media calls and lookups block.

use crate::lrclib;
use crate::matching::{Line, Song};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;

const TICKS: f64 = 10_000_000.0; // Windows counts time in 100 ns steps
const SHORTEST_SONG: f64 = 45.0; // anything shorter is most likely an advert
const LONGEST_SONG: f64 = 20.0 * 60.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lyrics {
    Nothing,
    Searching,
    Found,
    Missing,
    Offline,
}

pub struct State {
    pub title: String,
    pub artist: String,
    pub lyrics: Lyrics,
    pub lines: Vec<Line>,
    pub playing: bool,
    position: f64,
    at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    title: String::new(),
    artist: String::new(),
    lyrics: Lyrics::Nothing,
    lines: Vec::new(),
    playing: false,
    position: 0.0,
    at: None,
});
/// Nothing is looked up while lyrics are switched off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl State {
    /// Where the song is right now, in seconds.
    pub fn now(&self) -> f64 {
        let since = self.at.filter(|_| self.playing).map_or(0.0, |at| at.elapsed().as_secs_f64());
        self.position + since
    }

    pub fn key(&self) -> String {
        format!("{}\n{}", self.title, self.artist)
    }
}

struct Playing {
    title: String,
    artist: String,
    duration: f64,
    position: f64,
    playing: bool,
}

fn is_playing(session: &Session) -> bool {
    session.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).is_ok_and(|s| s == PlaybackStatus::Playing)
}

fn read(manager: &Manager) -> Result<Option<Playing>> {
    // Windows' "current" session can be a paused one while another app plays.
    let mut session = manager.GetCurrentSession().ok();
    if !session.as_ref().is_some_and(is_playing) {
        if let Some(other) = manager.GetSessions()?.into_iter().find(is_playing) {
            session = Some(other);
        }
    }
    let Some(session) = session else { return Ok(None) };
    let properties = session.TryGetMediaPropertiesAsync()?.get()?;
    let timeline = session.GetTimelineProperties()?;
    let playing = is_playing(&session);
    let mut position = timeline.Position()?.Duration as f64 / TICKS;
    let updated = timeline.LastUpdatedTime()?.UniversalTime;
    if playing && updated > 0 {
        let rate = session.GetPlaybackInfo()?.PlaybackRate().and_then(|rate| rate.Value()).unwrap_or(1.0);
        let now = unsafe { GetSystemTimePreciseAsFileTime() };
        let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
        position += ((now - updated) as f64 / TICKS).max(0.0) * rate;
    }
    Ok(Some(Playing {
        title: properties.Title()?.to_string_lossy(),
        artist: properties.Artist()?.to_string_lossy(),
        duration: (timeline.EndTime()?.Duration - timeline.StartTime()?.Duration) as f64 / TICKS,
        position,
        playing,
    }))
}

struct Watcher {
    /// What the lyrics on hand belong to: title, artist, length.
    looked_up: Option<(String, String, f64)>,
    retry_at: Option<Instant>,
    /// Checks spent waiting for the length.
    waited: u32,
}

impl Watcher {
    fn step(&mut self, now: Option<Playing>, notify: &dyn Fn()) {
        let Some(now) = now.filter(|now| !now.title.is_empty()) else {
            let was_busy = {
                let mut state = state();
                let busy = state.lyrics != Lyrics::Nothing || state.playing;
                state.lyrics = Lyrics::Nothing;
                state.playing = false;
                state.lines = Vec::new();
                busy
            };
            self.looked_up = None;
            if was_busy {
                notify();
            }
            return;
        };

        let same = self.looked_up.as_ref().is_some_and(|(title, artist, length)| {
            *title == now.title && *artist == now.artist && (now.duration - length).abs() < 5.0
        });
        let changed = {
            let mut state = state();
            // With everything paused, Windows may report some other app: keep our own place then.
            let position = if same || now.playing { now.position } else { state.now() };
            let changed = (state.now() - position).abs() > 0.2 || state.playing != now.playing;
            if changed {
                state.position = position;
                state.at = Some(Instant::now());
                state.playing = now.playing;
            }
            changed
        };
        if changed {
            notify();
        }

        let retry = self.retry_at.is_some_and(|at| Instant::now() >= at);
        if (same && !retry) || !now.playing {
            return;
        }
        // Browsers often announce the title a moment before the length, which helps matching.
        if now.duration <= 0.0 && self.waited < 3 {
            self.waited += 1;
            return;
        }
        self.waited = 0;
        self.retry_at = None;
        self.looked_up = Some((now.title.clone(), now.artist.clone(), now.duration));
        let song = Song { title: now.title, artist: now.artist, duration: now.duration.max(0.0) };
        // Without an artist it is a notification sound or a home video, not a song.
        let is_song =
            !song.artist.is_empty() && (song.duration == 0.0 || (SHORTEST_SONG..LONGEST_SONG).contains(&song.duration));
        {
            let mut state = state();
            state.title = song.title.clone();
            state.artist = song.artist.clone();
            state.lines = Vec::new();
            state.lyrics = if is_song { Lyrics::Searching } else { Lyrics::Nothing };
        }
        notify();
        if !is_song {
            return;
        }
        let (lyrics, lines) = match lrclib::find(&song) {
            Ok(Some(lines)) => (Lyrics::Found, lines),
            Ok(None) => (Lyrics::Missing, Vec::new()),
            Err(_) => {
                // Common right after signing in, before the network is up.
                self.retry_at = Some(Instant::now() + Duration::from_secs(20));
                (Lyrics::Offline, Vec::new())
            }
        };
        {
            let mut state = state();
            state.lyrics = lyrics;
            state.lines = lines;
        }
        notify();
    }
}

pub fn start(notify: impl Fn() + Send + 'static) {
    let run = move || {
        let mut watcher = Watcher { looked_up: None, retry_at: None, waited: 0 };
        let mut manager: Option<Manager> = None;
        loop {
            let mut pause = Duration::from_secs(2);
            if ENABLED.load(Ordering::Relaxed) {
                if manager.is_none() {
                    manager = Manager::RequestAsync().and_then(|request| request.get()).ok();
                }
                match manager.as_ref().map(read) {
                    Some(Ok(now)) => {
                        if now.as_ref().is_some_and(|now| now.playing) {
                            pause = Duration::from_millis(750);
                        }
                        watcher.step(now, &notify);
                    }
                    // The player closed mid-read, or the service restarted: look again next time.
                    Some(Err(_)) => {
                        watcher.step(None, &notify);
                        manager = None;
                    }
                    None => {}
                }
            }
            std::thread::sleep(pause);
        }
    };
    std::thread::Builder::new().stack_size(256 * 1024).spawn(run).expect("starting the media thread");
}
