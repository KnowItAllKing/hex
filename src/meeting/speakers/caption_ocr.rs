//! The text in a call app's caption window, read as an image (macOS; Labs ›
//! Zoom speaker names). The Swift bridge finds the window by its title,
//! captures it alone, and reads it with Vision. It never prompts for screen
//! recording: without the grant there is no text.
//!
//! With `HEX_ZOOM_CAPTION_LOG=1`, each new read is also saved to
//! `zoom-captions.ndjson` in the meeting's folder (owner-only), for
//! `scripts/zoom-eval.py` to check the names against.

use std::ffi::{CStr, CString, c_char};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::zoom;
use crate::accessibility::tree::Snapshot;

unsafe extern "C" {
    fn hex_caption_ocr_lines(
        bundle_id: *const c_char,
        label: *const c_char,
        out: *mut *mut c_char,
    ) -> i32;
    fn hex_caption_ocr_free(string: *mut c_char);
}

/// Why no text came back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Unread {
    NoPermission,
    NoApp,
    NoWindow,
    Failed,
}

#[derive(Deserialize)]
struct Line {
    text: String,
}

/// The window's lines, top to bottom.
pub(super) fn lines(bundle_id: &str, label: &str) -> Result<Vec<String>, Unread> {
    let (Ok(bundle_id), Ok(label)) = (CString::new(bundle_id), CString::new(label)) else {
        return Err(Unread::Failed);
    };
    let mut out: *mut c_char = std::ptr::null_mut();
    // SAFETY: Both strings outlive the call, which writes `out` only with a
    // string it allocated or null.
    let status = unsafe { hex_caption_ocr_lines(bundle_id.as_ptr(), label.as_ptr(), &mut out) };
    let json = (!out.is_null()).then(|| {
        // SAFETY: The bridge returned a valid C string it allocated.
        let json = unsafe { CStr::from_ptr(out) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: Freed once, by the allocator that made it.
        unsafe { hex_caption_ocr_free(out) };
        json
    });
    match (status, json) {
        (0, Some(json)) => serde_json::from_str::<Vec<Line>>(&json)
            .map(|lines| lines.into_iter().map(|line| line.text).collect())
            .map_err(|_| Unread::Failed),
        (1, _) => Err(Unread::NoPermission),
        (2, _) => Err(Unread::NoApp),
        (3, _) => Err(Unread::NoWindow),
        _ => Err(Unread::Failed),
    }
}

/// How old a read may be and still stand for the window now.
const FRESH: Duration = Duration::from_millis(1_500);

type Read = Option<(Instant, Result<Vec<String>, Unread>)>;

/// Fills Zoom's caption window from an image of it when Accessibility left
/// it empty. Reads run on a thread of their own, so a slow one (Vision's
/// first takes many seconds) never holds up a look: each look takes the
/// newest read and asks for another.
#[derive(Default)]
pub(super) struct ZoomCaptions {
    ask: Option<SyncSender<()>>,
    latest: Arc<Mutex<Read>>,
    logged: Option<Result<(), Unread>>,
    log: Option<CaptionLog>,
}

struct CaptionLog {
    path: PathBuf,
    last: Vec<String>,
}

impl ZoomCaptions {
    pub(super) fn for_meeting(directory: &Path) -> Self {
        let log =
            (std::env::var("HEX_ZOOM_CAPTION_LOG").as_deref() == Ok("1")).then(|| CaptionLog {
                path: directory.join("zoom-captions.ndjson"),
                last: Vec::new(),
            });
        Self {
            log,
            ..Self::default()
        }
    }

    pub(super) fn fill(&mut self, snapshot: &mut Snapshot) {
        if !snapshot.cut_short.is_empty() || !zoom::caption_window_is_empty(snapshot) {
            return;
        }
        self.ask_for_a_read();
        let latest = self
            .latest
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let Some((at, read)) = latest.filter(|(at, _)| at.elapsed() <= FRESH) else {
            return;
        };
        let outcome = read.as_ref().map(|_| ()).map_err(|unread| *unread);
        if self.logged != Some(outcome) {
            tracing::info!(
                ?outcome,
                age_ms = at.elapsed().as_millis() as u64,
                "read Zoom's caption window"
            );
            self.logged = Some(outcome);
        }
        if let Ok(lines) = read {
            if let Some(log) = self.log.as_mut() {
                log.save(&lines);
            }
            zoom::with_caption_text(snapshot, lines);
        }
    }

    fn ask_for_a_read(&mut self) {
        if self.ask.is_none() {
            let (ask, asked) = mpsc::sync_channel::<()>(1);
            let latest = Arc::clone(&self.latest);
            let reader = thread::Builder::new()
                .name("zoom-captions".into())
                .spawn(move || {
                    while asked.recv().is_ok() {
                        let read = lines(zoom::BUNDLE_ID, zoom::CAPTION_LABEL);
                        *latest.lock().unwrap_or_else(|error| error.into_inner()) =
                            Some((Instant::now(), read));
                    }
                });
            match reader {
                Ok(_) => self.ask = Some(ask),
                Err(error) => {
                    tracing::warn!(%error, "could not start reading Zoom's caption window");
                    return;
                }
            }
        }
        if let Some(ask) = &self.ask {
            let _ = ask.try_send(());
        }
    }
}

impl CaptionLog {
    fn save(&mut self, lines: &[String]) {
        if lines.is_empty() || self.last == lines {
            return;
        }
        let at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        let line = serde_json::json!({ "at_ms": at_ms, "lines": lines });
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let saved = options
            .open(&self.path)
            .and_then(|mut file| writeln!(file, "{line}"));
        if saved.is_ok() {
            self.last = lines.to_vec();
        }
    }
}
