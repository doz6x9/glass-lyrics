//! Lyrics from lrclib.net, over the HTTPS stack built into Windows.

use crate::matching::{build_queries, parse_lrc, score, Line, Record, Song, CONFIDENT};
use std::ffi::c_void;
use windows::core::{w, Error, Result, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const MAX_REPLY: usize = 4 * 1024 * 1024;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() { Err(Error::from_win32()) } else { Ok(Self(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { let _ = WinHttpCloseHandle(self.0); }
    }
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") }
        out
    })
}

fn get(connection: &Handle, path: &str) -> Result<(u32, Vec<u8>)> {
    unsafe {
        let request = Handle::new(WinHttpOpenRequest(
            connection.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(),
            Some((&raw mut status).cast()), &mut size, std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read)?;
            if read == 0 || body.len() > MAX_REPLY {
                return Ok((status, body));
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
    }
}

/// Ok(None) means the service answered but has no synced lyrics for this song.
pub fn find(song: &Song) -> Result<Option<Vec<Line>>> {
    let session = Handle::new(unsafe {
        WinHttpOpen(w!("GlassLyrics/1.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0)
    })?;
    unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000)? };
    let connection = Handle::new(unsafe { WinHttpConnect(session.0, w!("lrclib.net"), 443, 0) })?;

    let mut best: Option<(f64, Record)> = None;
    for query in build_queries(song) {
        let params: Vec<String> = query.iter().map(|(key, value)| format!("{key}={}", encode(value))).collect();
        let path = format!("/api/search?{}", params.join("&"));
        let mut reply = get(&connection, &path);
        if matches!(reply, Ok((status, _)) if status == 429 || status >= 500) {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            reply = get(&connection, &path);
        }
        match reply {
            Ok((200, body)) => {
                for record in serde_json::from_slice::<Vec<Record>>(&body).unwrap_or_default() {
                    let points = score(&record, song);
                    if points > best.as_ref().map_or(0.0, |(top, _)| *top) {
                        best = Some((points, record));
                    }
                }
            }
            // The service is struggling: use what we have, or report it.
            Ok(_) if best.is_none() => return Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL)),
            Err(error) if best.is_none() => return Err(error),
            _ => break,
        }
        if best.as_ref().is_some_and(|(top, _)| *top >= CONFIDENT) {
            break;
        }
    }
    let lines = best.map(|(_, record)| parse_lrc(&record.synced_lyrics.unwrap_or_default()));
    Ok(lines.filter(|lines| !lines.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the internet"]
    fn finds_a_real_song() {
        let song = Song { title: "The Weeknd - Blinding Lights (Official Video)".into(), artist: "TheWeekndVEVO".into(), duration: 262.0 };
        assert!(find(&song).unwrap().unwrap().len() > 20);
        let mixed = Song {
            title: "Gulbahar | গুলবাহার | Ishaan এর Gaan | Shuvendu Das Shuvo | Official Music Video".into(),
            artist: "Ishaan এর Gaan".into(),
            duration: 263.0,
        };
        assert!(find(&mixed).unwrap().unwrap().len() > 10);
        let nonsense = Song { title: "zzqx not a song 91823".into(), artist: "nobody".into(), duration: 200.0 };
        assert!(find(&nonsense).unwrap().is_none());
    }
}
