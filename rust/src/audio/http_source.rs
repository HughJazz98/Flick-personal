//! Seekable HTTP [`MediaSource`] for remote audio streaming.
//!
//! A background thread streams the file over one long-lived ranged GET
//! (`Range: bytes=N-`) and keeps a read-ahead window filled, so the decoder
//! never waits on a network round trip while it plays. (The previous design
//! fetched 1 MiB blocks synchronously on the decode thread only once the last
//! block ran out; on a remote server every fetch stalled decoding long enough
//! to starve the output, which played silence while the clock kept running.)
//!
//! `seek` only moves the read position. A read inside the downloaded window
//! (or a little past it) is served from memory; a read elsewhere restarts the
//! stream at that offset. Servers that ignore `Range` are still supported
//! from offset 0, as before.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use symphonia::core::io::MediaSource;

/// Keep this much downloaded ahead of the read position (~1–3 min of FLAC).
const READ_AHEAD: u64 = 16 * 1024 * 1024; // ~1 min of 24-bit FLAC
/// Keep this much behind the read position for short backward seeks.
const KEEP_BEHIND: u64 = 4 * 1024 * 1024;
/// A forward read this close to the download edge waits instead of restarting.
const SEEK_WAIT_GAP: u64 = 2 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
/// A read gives up (I/O error) after waiting this long for data.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// A paused connection is dropped (and reopened later) after this long, well
/// under the agent's read timeout and typical server idle timeouts.
const PAUSE_LIMIT: Duration = Duration::from_secs(15);
const MAX_RETRIES: u32 = 4;

// ponytail: global timeouts so a stalled network can't pin the command thread.
fn http_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .build()
    })
}

#[derive(Default)]
struct State {
    /// Absolute offset of `data[0]`.
    base: u64,
    data: Vec<u8>,
    /// Bumped whenever the window is reset; the worker restarts its request.
    generation: u64,
    /// Where the reader currently is (for read-ahead / trimming decisions).
    reader_pos: u64,
    len: Option<u64>,
    /// Response headers seen at least once (length known or knowably unknown).
    headers_seen: bool,
    eof: bool,
    /// Server ignored Range: only the stream from offset 0 is available.
    no_ranges: bool,
    error: Option<String>,
}

impl State {
    fn end(&self) -> u64 {
        self.base + self.data.len() as u64
    }
    fn reset_to(&mut self, pos: u64) {
        self.base = pos;
        self.data.clear();
        self.generation += 1;
        self.eof = false;
        self.error = None;
    }
}

struct Shared {
    state: Mutex<State>,
    cond: Condvar,
    stop: AtomicBool,
}

pub struct HttpMediaSource {
    shared: Arc<Shared>,
    pos: u64,
}

impl HttpMediaSource {
    pub fn new(url: String, headers: HashMap<String, String>) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            cond: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("flick-http-prefetch".into())
            .spawn(move || prefetch_loop(&worker, &url, &headers));
        if let Err(e) = spawned {
            let mut st = shared.state.lock().unwrap_or_else(|p| p.into_inner());
            st.error = Some(format!("could not start HTTP prefetch thread: {e}"));
            st.headers_seen = true;
        }
        Self { shared, pos: 0 }
    }
}

impl Drop for HttpMediaSource {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.cond.notify_all();
    }
}

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, State> {
    shared.state.lock().unwrap_or_else(|p| p.into_inner())
}

fn prefetch_loop(shared: &Shared, url: &str, headers: &HashMap<String, String>) {
    let mut failures = 0u32;
    loop {
        // Wait until there is something to fetch.
        let (start, generation) = {
            let mut st = lock(shared);
            loop {
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
                let done = st.eof || st.error.is_some() || st.len.is_some_and(|l| st.end() >= l);
                let ahead = st.end().saturating_sub(st.reader_pos);
                if !done && ahead < READ_AHEAD {
                    break;
                }
                st = shared
                    .cond
                    .wait_timeout(st, Duration::from_millis(500))
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
            (st.end(), st.generation)
        };

        match stream_from(shared, url, headers, start, generation) {
            Ok(()) => failures = 0,
            Err(e) => {
                failures += 1;
                if failures > MAX_RETRIES {
                    let mut st = lock(shared);
                    if st.generation == generation {
                        st.error = Some(e);
                        st.headers_seen = true;
                    }
                    shared.cond.notify_all();
                    failures = 0;
                } else {
                    std::thread::sleep(Duration::from_millis(300 * failures as u64));
                }
            }
        }
    }
}

/// Stream `start..` into the shared window until EOF, a reset, a long pause,
/// or an error. `Ok` means "stopped cleanly; the loop decides what's next".
fn stream_from(
    shared: &Shared,
    url: &str,
    headers: &HashMap<String, String>,
    start: u64,
    generation: u64,
) -> Result<(), String> {
    let mut req = http_agent().get(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    req = req.set("Range", &format!("bytes={}-", start));
    let resp = req.call().map_err(|e| format!("HTTP GET failed: {e}"))?;

    let status = resp.status();
    let content_range = resp.header("Content-Range").map(|s| s.to_string());
    let content_length = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok());
    {
        let mut st = lock(shared);
        if st.generation != generation {
            return Ok(());
        }
        if status == 206 {
            if let Some(total) = content_range
                .as_deref()
                .and_then(|cr| cr.split('/').nth(1))
                .and_then(|s| s.parse::<u64>().ok())
            {
                st.len = Some(total);
            }
        } else {
            // ponytail: server ignored Range (200 OK full body). Only valid at pos 0.
            st.no_ranges = true;
            if start != 0 {
                st.error = Some(
                    "server does not support Range requests; cannot serve seeked offset".into(),
                );
                st.headers_seen = true;
                shared.cond.notify_all();
                return Ok(());
            }
            if let Some(cl) = content_length {
                st.len = Some(cl);
            }
        }
        st.headers_seen = true;
        shared.cond.notify_all();
    }

    let mut reader = resp.into_reader();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let n = reader
            .read(&mut chunk)
            .map_err(|e| format!("HTTP read failed: {e}"))?;
        let mut st = lock(shared);
        if st.generation != generation {
            return Ok(());
        }
        if n == 0 {
            st.eof = true;
            if st.len.is_none() {
                st.len = Some(st.end());
            }
            shared.cond.notify_all();
            return Ok(());
        }
        st.data.extend_from_slice(&chunk[..n]);
        // Trim what the reader has left well behind.
        let behind = st.reader_pos.saturating_sub(st.base);
        if behind > KEEP_BEHIND * 2 {
            let drop_n = (behind - KEEP_BEHIND) as usize;
            st.data.drain(..drop_n);
            st.base += drop_n as u64;
        }
        shared.cond.notify_all();
        // Far enough ahead: pause this connection, but not for too long.
        let paused_at = Instant::now();
        while st.end().saturating_sub(st.reader_pos) >= READ_AHEAD {
            if shared.stop.load(Ordering::Relaxed) || st.generation != generation {
                return Ok(());
            }
            if paused_at.elapsed() >= PAUSE_LIMIT {
                // Drop the idle connection; the loop reopens at the edge later.
                return Ok(());
            }
            st = shared
                .cond
                .wait_timeout(st, Duration::from_millis(250))
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}

impl Read for HttpMediaSource {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() {
            return Ok(0);
        }
        let shared = &*self.shared;
        let deadline = Instant::now() + READ_TIMEOUT;
        let mut st = lock(shared);
        st.reader_pos = self.pos;
        loop {
            if let Some(len) = st.len {
                if self.pos >= len {
                    return Ok(0);
                }
            }
            let (base, end) = (st.base, st.end());
            if self.pos >= base && self.pos < end {
                let off = (self.pos - base) as usize;
                let n = (st.data.len() - off).min(dst.len());
                dst[..n].copy_from_slice(&st.data[off..off + n]);
                self.pos += n as u64;
                st.reader_pos = self.pos;
                shared.cond.notify_all();
                return Ok(n);
            }
            if let Some(e) = st.error.clone() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, e));
            }
            if st.eof && self.pos >= end {
                return Ok(0);
            }
            let outside = self.pos < base || self.pos > end + SEEK_WAIT_GAP;
            if outside {
                if st.no_ranges && self.pos != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "server does not support Range requests; cannot serve seeked offset",
                    ));
                }
                st.reset_to(self.pos);
                shared.cond.notify_all();
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out waiting for HTTP audio data",
                ));
            }
            st = shared
                .cond
                .wait_timeout(st, deadline - now)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}

impl Seek for HttpMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new_pos = match pos {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => self
                .byte_len()
                .map(|l| l as i64 + n)
                .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "length unknown"))?,
            SeekFrom::Current(n) => self.pos as i64 + n,
        };
        if new_pos < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.pos = new_pos as u64;
        Ok(self.pos)
    }
}

impl MediaSource for HttpMediaSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        // The length arrives with the first response; wait briefly for it.
        let shared = &*self.shared;
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut st = lock(shared);
        while !st.headers_seen && st.len.is_none() {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            st = shared
                .cond
                .wait_timeout(st, deadline - now)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        st.len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    // ponytail: in-process HTTP/1.1 server honoring Range; no ureq mock needed.
    fn spawn_server(data: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{}/track", addr);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                serve_one(&mut stream, data);
            }
        });
        url
    }

    fn serve_one(stream: &mut TcpStream, data: &[u8]) {
        let mut buf = [0u8; 1024];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let range = req
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("range:"))
            .and_then(|l| l.split(':').nth(1))
            .map(|s| s.trim().to_string());

        let (status, headers, body_range) = match range.as_deref() {
            Some(r) if r.starts_with("bytes=") => {
                let spec = &r[6..];
                let (lo_s, hi_s) = spec.split_once('-').unwrap_or((spec, ""));
                let lo: usize = lo_s.parse().unwrap_or(0);
                let hi: usize = if hi_s.is_empty() {
                    data.len().saturating_sub(1)
                } else {
                    hi_s.parse().unwrap_or(data.len() - 1)
                };
                let hi = hi.min(data.len() - 1);
                (
                    "206 Partial Content",
                    format!(
                        "Content-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\n",
                        lo,
                        hi,
                        data.len(),
                        hi - lo + 1
                    ),
                    lo..=hi,
                )
            }
            _ => (
                "200 OK",
                format!("Content-Length: {}\r\n", data.len()),
                0..=data.len() - 1,
            ),
        };
        let resp = format!(
            "HTTP/1.1 {}\r\n{}Accept-Ranges: bytes\r\nConnection: close\r\n\r\n",
            status, headers
        );
        stream.write_all(resp.as_bytes()).unwrap();
        stream.write_all(&data[body_range]).unwrap();
        stream.flush().unwrap();
    }

    #[test]
    fn sequential_read_and_len() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let data_box: &'static [u8] = Box::leak(data.into_boxed_slice());
        let url = spawn_server(data_box);
        let mut src = HttpMediaSource::new(url, HashMap::new());

        let mut got = [0u8; 4096];
        let mut total = 0usize;
        loop {
            let n = src.read(&mut got).unwrap();
            if n == 0 {
                break;
            }
            assert_eq!(&got[..n], &data_box[total..total + n]);
            total += n;
        }
        assert_eq!(total, data_box.len());
        assert_eq!(src.byte_len(), Some(data_box.len() as u64));
        assert!(src.is_seekable());
    }

    #[test]
    fn seek_then_read() {
        let data: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
        let data_box: &'static [u8] = Box::leak(data.into_boxed_slice());
        let url = spawn_server(data_box);
        let mut src = HttpMediaSource::new(url, HashMap::new());

        src.seek(SeekFrom::Start(70_000)).unwrap();
        let mut got = [0u8; 1024];
        let n = src.read(&mut got).unwrap();
        assert_eq!(n, 1024);
        assert_eq!(&got[..n], &data_box[70_000..71_024]);

        // Seek back to start.
        src.seek(SeekFrom::Start(0)).unwrap();
        let n = src.read(&mut got).unwrap();
        assert_eq!(&got[..n], &data_box[0..1024]);
    }
    // Server with a slow first byte per request and limited bandwidth, like a
    // remote Navidrome behind a tunnel. Optionally ignores Range or cuts the
    // connection after `cut_after` bytes.
    fn spawn_slow_server(
        data: &'static [u8],
        ttfb_ms: u64,
        bytes_per_sec: usize,
        honor_range: bool,
        cut_after: Option<usize>,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let counter = counter.clone();
                thread::spawn(move || {
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let spec = req
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range: bytes="))
                        .map(|l| l[13..].trim().to_string())
                        .unwrap_or_default();
                    let (lo_s, hi_s) = spec.split_once('-').unwrap_or(("0", ""));
                    let lo = lo_s.parse::<usize>().unwrap_or(0);
                    let hi = hi_s.parse::<usize>().unwrap_or(data.len() - 1).min(data.len() - 1);
                    thread::sleep(std::time::Duration::from_millis(ttfb_ms));
                    let (head, body) = if honor_range {
                        (
                            format!(
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                lo, hi, data.len(), hi - lo + 1
                            ),
                            &data[lo..=hi],
                        )
                    } else {
                        (
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()),
                            &data[..],
                        )
                    };
                    if stream.write_all(head.as_bytes()).is_err() {
                        return;
                    }
                    let body = match cut_after {
                        Some(c) if lo == 0 => &body[..c.min(body.len())],
                        _ => body,
                    };
                    let slice = (bytes_per_sec / 20).max(1);
                    for part in body.chunks(slice) {
                        if stream.write_all(part).is_err() {
                            return;
                        }
                        thread::sleep(std::time::Duration::from_millis(50));
                    }
                });
            }
        });
        (format!("http://{}/track.flac", addr), requests)
    }

    #[test]
    fn real_time_reader_never_stalls_after_startup_on_a_slow_server() {
        // 900 ms to first byte, 1.5 MB/s link; the "song" plays at 400 KB/s.
        let data: Vec<u8> = (0..4_000_000u32).map(|i| (i % 253) as u8).collect();
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        let (url, _) = spawn_slow_server(data, 900, 1_500_000, true, None);
        let mut src = HttpMediaSource::new(url, HashMap::new());
        assert_eq!(src.byte_len(), Some(data.len() as u64));

        let rate = 400_000usize; // bytes per second of playback
        let mut buf = vec![0u8; rate / 20];
        let started = std::time::Instant::now();
        let mut played = 0usize;
        let mut worst_after_startup = std::time::Duration::ZERO;
        while played < rate * 5 {
            let due = std::time::Duration::from_secs_f64(played as f64 / rate as f64);
            if let Some(wait) = due.checked_sub(started.elapsed()) {
                thread::sleep(wait);
            }
            let t = std::time::Instant::now();
            let mut got = 0;
            while got < buf.len() {
                let n = src.read(&mut buf[got..]).unwrap();
                assert!(n > 0);
                got += n;
            }
            assert_eq!(&buf[..], &data[played..played + got]);
            if played > rate {
                worst_after_startup = worst_after_startup.max(t.elapsed());
            }
            played += got;
        }
        assert!(
            worst_after_startup < std::time::Duration::from_millis(30),
            "reader stalled {:?} mid-playback",
            worst_after_startup
        );
    }

    #[test]
    fn far_seek_restarts_the_stream_at_the_new_offset() {
        let data: Vec<u8> = (0..6_000_000u32).map(|i| (i % 241) as u8).collect();
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        let (url, requests) = spawn_slow_server(data, 50, 20_000_000, true, None);
        let mut src = HttpMediaSource::new(url, HashMap::new());
        let mut got = [0u8; 4096];
        src.read(&mut got).unwrap();
        src.seek(SeekFrom::Start(5_000_000)).unwrap();
        let n = src.read(&mut got).unwrap();
        assert_eq!(&got[..n], &data[5_000_000..5_000_000 + n]);
        assert!(requests.load(std::sync::atomic::Ordering::SeqCst) >= 2);
        // Short backward seek is served from what is already downloaded.
        src.seek(SeekFrom::Start(5_000_000 - 1000)).unwrap();
        let n = src.read(&mut got).unwrap();
        assert_eq!(&got[..n], &data[5_000_000 - 1000..5_000_000 - 1000 + n]);
    }

    #[test]
    fn server_without_ranges_plays_from_the_start() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 239) as u8).collect();
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        let (url, _) = spawn_slow_server(data, 20, 20_000_000, false, None);
        let mut src = HttpMediaSource::new(url, HashMap::new());
        let mut all = Vec::new();
        let mut got = [0u8; 8192];
        loop {
            let n = src.read(&mut got).unwrap();
            if n == 0 {
                break;
            }
            all.extend_from_slice(&got[..n]);
        }
        assert_eq!(all, data);
    }

    #[test]
    fn dropped_connection_resumes_where_it_stopped() {
        let data: Vec<u8> = (0..900_000u32).map(|i| (i % 233) as u8).collect();
        let data: &'static [u8] = Box::leak(data.into_boxed_slice());
        // First request (from 0) is cut after 300 KB; the retry asks for the rest.
        let (url, _) = spawn_slow_server(data, 20, 20_000_000, true, Some(300_000));
        let mut src = HttpMediaSource::new(url, HashMap::new());
        let mut all = Vec::new();
        let mut got = [0u8; 8192];
        loop {
            let n = src.read(&mut got).unwrap();
            if n == 0 {
                break;
            }
            all.extend_from_slice(&got[..n]);
        }
        assert_eq!(all.len(), data.len());
        assert_eq!(all, data);
    }
}
