//! Background conversion and the progress of each input.
//!
//! # Flow
//! 1. [`ConvertTask::start`] runs [`hkx_io::convert_all`] on a thread of the app's tokio runtime.
//! 2. The converter tells the [`Progress`] of each input: it is stored in `progress`, and a repaint is requested.
//! 3. [`ConvertTask::take_finished`] hands the final result to the UI thread exactly once.

use std::{path::Path, sync::Arc};

use fast_hash::HashMap;
use gui_shared::settings::pages::convert::OutputFormat;
use hkx_io::{Format, OutputDir, Progress};
use parking_lot::Mutex;

/// Final result: `Err` holds the message of every input that failed, separated by newlines.
type Outcome = Result<(), String>;

/// What to convert.
pub(crate) struct Job {
    /// Files or directories.
    pub(crate) inputs: Vec<String>,
    /// The output directory. Empty: next to each input.
    pub(crate) output: String,
    /// The roots of the tree, see [`OutputDir::roots`].
    pub(crate) roots: Vec<String>,
    pub(crate) format: OutputFormat,
}

impl Job {
    fn run(&self, on_progress: impl Fn(&String, Progress) + Sync) -> Outcome {
        let output = (!self.output.is_empty()).then(|| OutputDir { dir: Path::new(&self.output), roots: &self.roots });

        hkx_io::convert_all(&self.inputs, output, to_format(self.format), on_progress).map_err(|errors| {
            let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
            messages.join("\n")
        })
    }
}

/// Converter state shared with the worker.
#[derive(Default)]
pub(crate) struct ConvertTask {
    /// Input -> latest progress.
    progress: Arc<Mutex<HashMap<String, Progress>>>,

    /// `Some` while a conversion runs. The worker writes the outcome into it when done.
    running: Option<Arc<Mutex<Option<Outcome>>>>,
}

impl ConvertTask {
    pub(crate) const fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// `None`: not converted yet.
    pub(crate) fn progress_of(&self, input: &str) -> Option<Progress> {
        self.progress.lock().get(input).copied()
    }

    /// Forgets the progress of all inputs, e.g., when the selection changes.
    pub(crate) fn clear_progress(&self) {
        self.progress.lock().clear();
    }

    pub(crate) fn start(&mut self, rt: &tokio::runtime::Runtime, ctx: &egui::Context, job: Job) {
        self.clear_progress();

        let slot = Arc::new(Mutex::new(None));
        self.running = Some(Arc::clone(&slot));

        let progress = Arc::clone(&self.progress);
        let progress_ctx = ctx.clone();
        let worker = rt.spawn_blocking(move || {
            job.run(|input, step| {
                progress.lock().insert(input.clone(), step);
                progress_ctx.request_repaint();
            })
        });

        let ctx = ctx.clone();
        rt.spawn(async move {
            // A panic of the worker is an outcome too: without one, the page would wait forever.
            let outcome = worker.await.unwrap_or_else(|error| Err(error.to_string()));
            *slot.lock() = Some(outcome);
            ctx.request_repaint();
        });
    }

    /// Returns the outcome once the conversion has finished (then `is_running()` becomes `false`).
    pub(crate) fn take_finished(&mut self) -> Option<Outcome> {
        let outcome = self.running.as_ref()?.lock().take()?;
        self.running = None;
        Some(outcome)
    }
}

/// Settings enum -> converter enum.
const fn to_format(format: OutputFormat) -> Format {
    match format {
        OutputFormat::Amd64 => Format::Amd64,
        OutputFormat::Win32 => Format::Win32,
        OutputFormat::Xml => Format::Xml,
    }
}
