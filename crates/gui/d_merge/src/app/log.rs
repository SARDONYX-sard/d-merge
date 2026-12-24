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
        // NOTE: Pausing for 1 second prevents the process from freezing due to an excessively high refresh rate
        thread::sleep(Duration::from_secs(1));

        pos = reader.stream_position().context(IoSnafu)?;
    }
}

fn open_file(path: &Path) -> std::result::Result<std::fs::File, LogError> {
    OpenOptions::new().read(true).open(path).context(OpenSnafu { path: path.to_path_buf() })
}

/// The log as the log window shows it: one text, so that any part of it can be selected and copied.
#[derive(Debug, Default)]
pub(crate) struct LogText {
    /// The lines, without a line break after the last one.
    text: String,
    lines: usize,
    /// How many chars were dropped from the start since [`Self::take_dropped`].
    dropped: usize,
}

impl LogText {
    /// How many lines are kept when old ones are dropped.
    const KEPT_LINES: usize = 600;
    /// How many more there may be before that: dropping moves the whole text, so not at every line.
    const SLACK_LINES: usize = 100;

    /// Adds `line` (without its line break), and drops the oldest lines once there are too many.
    pub(crate) fn push_line(&mut self, line: &str) {
        if self.lines > 0 {
            self.text.push('\n');
        }
        self.text.push_str(line);
        self.lines += 1;

        if self.lines > Self::KEPT_LINES + Self::SLACK_LINES {
            self.drop_lines(self.lines - Self::KEPT_LINES);
        }
    }

    /// Drops the `count` oldest lines.
    fn drop_lines(&mut self, count: usize) {
        let last_break = count.checked_sub(1).and_then(|nth| self.text.match_indices('\n').nth(nth));
        let Some((at, _)) = last_break else { return };
        self.dropped += self.text.drain(..=at).count();
        self.lines -= count;
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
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
        const MAX: usize = LogText::KEPT_LINES + LogText::SLACK_LINES;
        let mut log = LogText::default();
        (0..MAX).for_each(|at| log.push_line(&format!("あ{at}")));
        assert!(log.as_str().starts_with("あ0\nあ1\n"));
        assert_eq!(log.take_dropped(), 0);

        let before = log.as_str().chars().count();
        log.push_line("last");
        assert_eq!(log.as_str().lines().count(), LogText::KEPT_LINES);
        assert!(log.as_str().starts_with("あ101\n") && log.as_str().ends_with("\nlast"));
        let after = log.as_str().chars().count();
        assert_eq!(log.take_dropped(), before + "\nlast".len() - after);
        assert_eq!(log.take_dropped(), 0);
    }
}
