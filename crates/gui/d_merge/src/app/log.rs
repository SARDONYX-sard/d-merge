//! Logging ui
use std::{
    fs::OpenOptions,
    io::{BufRead as _, BufReader, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use gui_shared::log::LOG_FILENAME;
use parking_lot::Mutex;
use snafu::prelude::*;

static LOG_DIR_CHANGED: AtomicBool = AtomicBool::new(false);

/// How often the log file is looked at for new lines, and the log window drawn with them.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Written by the thread that follows the log file, shown by the log window.
pub(crate) type SharedLog = Arc<Mutex<LogText>>;

impl super::App {
    pub(crate) fn start_log_watcher(&mut self) {
        if self.log_watcher_started {
            return;
        }

        let log_path = Path::new(self.settings.log.dir_path.as_str()).join(LOG_FILENAME);
        self.current_log_dir = Some(Path::new(&self.settings.log.dir_path).to_path_buf());

        let log_text = Arc::clone(&self.log_text);

        LOG_DIR_CHANGED.store(true, Ordering::Release);
        if let Err(e) = start_log_tail(log_path, log_text) {
            tracing::error!("log watcher start failed: {e}");
        }

        self.log_watcher_started = true;
    }

    pub(crate) fn update_log_dir(&mut self) {
        let current = Some(PathBuf::from(self.settings.log.dir_path.clone()));

        if current != self.current_log_dir {
            self.current_log_dir = current;
        }
        LOG_DIR_CHANGED.store(true, Ordering::Release);
    }
}

fn start_log_tail(log_path: PathBuf, log_text: SharedLog) -> std::result::Result<(), LogError> {
    thread::spawn(move || {
        if let Err(e) = tail_loop(log_path, log_text) {
            tracing::error!("tail thread error: {e}");
        }
    });

    Ok(())
}

fn tail_loop(log_path: PathBuf, log_text: SharedLog) -> std::result::Result<(), LogError> {
    let mut reader = BufReader::new(open_file(&log_path)?);
    let mut pos: u64 = 0;

    loop {
        if LOG_DIR_CHANGED.load(Ordering::Acquire) {
            reader = BufReader::new(open_file(&log_path)?);
            pos = 0;
            reader.seek(SeekFrom::End(0)).context(IoSnafu)?;
            LOG_DIR_CHANGED.store(false, Ordering::Release);
        }

        reader.seek(SeekFrom::Start(pos)).context(IoSnafu)?;

        let mut buf = String::new();

        loop {
            buf.clear();

            if reader.read_line(&mut buf).context(IoSnafu)? == 0 {
                break;
            }

            if buf.ends_with('\n') {
                buf.pop();

                if buf.ends_with('\r') {
                    buf.pop();
                }
            }

            log_text.lock().push_line(&buf);
        }
        thread::sleep(POLL_INTERVAL);

        pos = reader.stream_position().context(IoSnafu)?;
    }
}

fn open_file(path: &Path) -> std::result::Result<std::fs::File, LogError> {
    OpenOptions::new().read(true).open(path).context(OpenSnafu { path: path.to_path_buf() })
}

/// The log as the log window shows it: all of it as one text, so that any part can be selected, searched and
/// copied. Only a log of more than [`Self::MAX_BYTES`] loses its oldest lines, to not fill the memory.
#[derive(Debug)]
pub(crate) struct LogText {
    /// The lines, without a line break after the last one.
    text: String,
    max_bytes: usize,
    /// Goes up when the text did more than grow: the editor reads all of it again then.
    version: u64,
    /// How many chars were dropped from the start since [`Self::take_dropped`].
    dropped: usize,
}

impl Default for LogText {
    fn default() -> Self {
        Self::with_max_bytes(Self::MAX_BYTES)
    }
}

impl LogText {
    /// The most text kept. A line has some 120 bytes: 800,000 lines or more.
    const MAX_BYTES: usize = 100 << 20;

    const fn with_max_bytes(max_bytes: usize) -> Self {
        Self { text: String::new(), max_bytes, version: 0, dropped: 0 }
    }

    /// Adds `line` (without its line break), and drops the oldest lines once the text is too long.
    pub(crate) fn push_line(&mut self, line: &str) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(line);

        if self.text.len() > self.max_bytes {
            self.drop_oldest();
        }
    }

    /// Drops a fifth of the text, up to a line break: dropping moves the whole text, so not at every line.
    fn drop_oldest(&mut self) {
        let at_least = self.max_bytes / 5;
        let line_break = self.text.as_bytes().iter().skip(at_least).position(|byte| *byte == b'\n');
        let Some(at) = line_break.map(|after| at_least.saturating_add(after)) else { return };

        self.dropped = self.dropped.saturating_add(self.text.drain(..=at).count());
        self.version = self.version.saturating_add(1);
    }

    pub(crate) fn clear(&mut self) {
        self.text = String::new(); // (Gives the memory back too.)
        (self.version, self.dropped) = (self.version.saturating_add(1), 0);
    }

    /// See [`egui_code_editor::CodeEditor::text_version`].
    #[inline]
    pub(crate) const fn version(&self) -> u64 {
        self.version
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// For the read-only editor, which gives it back as it was.
    #[inline]
    pub(crate) const fn as_buffer(&mut self) -> &mut String {
        &mut self.text
    }

    /// How many chars went from the start since the last call: a selection moves back by as many.
    #[inline]
    pub(crate) const fn take_dropped(&mut self) -> usize {
        std::mem::replace(&mut self.dropped, 0)
    }
}

#[derive(Debug, Snafu)]
pub(crate) enum LogError {
    #[snafu(display("open failed: {source}"))]
    Open { path: PathBuf, source: std::io::Error },

    #[snafu(display("io error: {source}"))]
    Io { source: std::io::Error },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_lines_are_dropped() {
        let mut log = LogText::with_max_bytes(50);
        for line in ["あ1", "あ2", "あ3", "あ4", "あ5", "あ6", "あ7", "あ8", "あ9", "日"] {
            log.push_line(line);
        }
        assert!(log.as_str().starts_with("あ1\nあ2\n"));
        assert_eq!((log.as_str().len(), log.version(), log.take_dropped()), (48, 0, 0));

        log.push_line("last");
        assert!(log.as_str().starts_with("あ4\n") && log.as_str().ends_with("\n日\nlast"), "{}", log.as_str());
        assert_eq!((log.version(), log.take_dropped()), (1, "あ1\nあ2\nあ3\n".chars().count()));
        assert_eq!(log.take_dropped(), 0);

        log.clear();
        assert_eq!((log.as_str(), log.version()), ("", 2));
    }
}
