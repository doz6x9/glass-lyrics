//! A small text file in %LOCALAPPDATA%\GlassLyrics, plus the "start with Windows" entry.

use std::collections::BTreeMap;
use std::path::PathBuf;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("GlassLyrics");
/// Tells a start with Windows apart from the user opening the app.
pub const STARTUP_FLAG: &str = "--startup";
const MOST_OFFSETS: usize = 500;

#[derive(Debug, PartialEq, Clone)]
pub struct Settings {
    pub shown: bool,
    pub font: i32,
    /// Left, top, right, bottom on the desktop.
    pub place: Option<[i32; 4]>,
    /// Timing fixes in milliseconds, by a hash of title and artist.
    pub offsets: BTreeMap<u64, i32>,
    pub first_run: bool,
    /// The Start menu entry was added once. If the user deletes it, it stays deleted.
    pub in_menu: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { shown: true, font: 24, place: None, offsets: BTreeMap::new(), first_run: true, in_menu: false }
    }
}

impl Settings {
    fn file() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("GlassLyrics").join("settings.txt"))
    }

    pub fn load() -> Self {
        let text = Self::file().and_then(|file| std::fs::read_to_string(file).ok());
        text.map_or_else(Self::default, |text| Self::parse(&text))
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self { first_run: false, ..Self::default() };
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let key = words.next().unwrap_or("");
            let numbers: Vec<i64> = words.filter_map(|word| word.parse().ok()).collect();
            match (key, numbers.as_slice()) {
                ("shown", [value]) => settings.shown = *value != 0,
                ("menu", [value]) => settings.in_menu = *value != 0,
                ("font", [value]) => settings.font = (*value).clamp(12, 64) as i32,
                ("place", &[l, t, r, b]) if r > l && b > t => settings.place = Some([l, t, r, b].map(|v| v as i32)),
                ("offset", [song, ms]) => {
                    settings.offsets.insert(*song as u64, *ms as i32);
                }
                _ => {}
            }
        }
        settings
    }

    fn print(&self) -> String {
        let mut text = format!("shown {}\nfont {}\nmenu {}\n", self.shown as i32, self.font, self.in_menu as i32);
        if let Some([l, t, r, b]) = self.place {
            text += &format!("place {l} {t} {r} {b}\n");
        }
        for (song, ms) in self.offsets.iter().take(MOST_OFFSETS) {
            text += &format!("offset {} {ms}\n", *song as i64);
        }
        text
    }

    pub fn save(&self) {
        let Some(file) = Self::file() else { return };
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, self.print());
    }

    pub fn offset(&self, song: &str) -> i32 {
        self.offsets.get(&hash(song)).copied().unwrap_or(0)
    }

    pub fn set_offset(&mut self, song: &str, ms: i32) {
        if ms == 0 {
            self.offsets.remove(&hash(song));
        } else {
            self.offsets.insert(hash(song), ms);
        }
    }

    pub fn set_place(&mut self, rect: RECT) {
        self.place = Some([rect.left, rect.top, rect.right, rect.bottom]);
    }
}

/// FNV-1a: stable between versions, unlike the standard library's hasher.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Adds the app to the Start menu, or corrects the entry after the .exe is moved.
pub fn update_start_menu(settings: &mut Settings) -> Result<()> {
    let (Some(folder), Ok(exe)) = (std::env::var_os("APPDATA"), std::env::current_exe()) else { return Ok(()) };
    let link = PathBuf::from(folder).join("Microsoft\\Windows\\Start Menu\\Programs\\Glass Lyrics.lnk");
    if settings.in_menu && !link.exists() {
        return Ok(());
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(&HSTRING::from(exe.as_path()))?;
        shell.SetDescription(w!("Synced lyrics for whatever is playing"))?;
        shell.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_path()), true)?;
    }
    settings.in_menu = true;
    Ok(())
}

pub fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// Also used at every launch, to keep the path right after the .exe is moved.
pub fn set_start_with_windows(on: bool) -> bool {
    unsafe {
        if !on {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME) == ERROR_SUCCESS;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let command = HSTRING::from(format!("\"{}\" {STARTUP_FLAG}", exe.display()));
        let bytes = (command.len() as u32 + 1) * 2;
        let value = Some(command.as_ptr().cast());
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, value, bytes) == ERROR_SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip_and_nonsense() {
        let place = Some([-5, 10, 600, 200]);
        let mut settings = Settings { shown: false, font: 30, place, first_run: false, ..Default::default() };
        settings.set_offset("song", -1500);
        assert_eq!(Settings::parse(&settings.print()), settings);
        assert_eq!(settings.offset("song"), -1500);
        let odd = Settings::parse("font 9999\nplace 5 5 1 1\nfont\nshown x\n???");
        assert_eq!((odd.font, odd.place, odd.shown), (64, None, true));
    }
}
