pub mod hash;
pub mod hkanno;
mod par_walk_dir;
pub mod path;
pub mod status;

use std::{path::Path, sync::Arc};

use futures::{future::join_all, stream::FuturesUnordered};
use hkx_io::Format;
pub use par_walk_dir::{DirEntry, load_dir_node};
use rayon::iter::{IntoParallelIterator, ParallelIterator};

use self::status::{Payload, Status};
use crate::{hash::hash_djb2, path::infer::generate_output_path};

/// Converts between HKX and XML asynchronously.
///
/// # Returns
///
/// * `Ok(())` if all conversions succeeded.
/// * `Err(ConvertError)` if any conversion failed. Multiple errors are aggregated
///   in the `ConvertError::Multi` variant.
///
/// # Status Updates
///
/// The `status_sender` callback is called with a `Payload` object containing:
/// - `path_id` - A hash identifier of the input path.
/// - `status` - A `Status` enum indicating the current state (`Processing`, `Done`, `Error`).
///
/// # Errors
///
/// Errors are represented by the `ConvertError` enum:
/// - `Multi` - Aggregates multiple `ConvertOneError`s.
/// - `FormatParse` - The provided output format string could not be parsed.
///
/// Each `ConvertOneError` can be:
/// - `FailedToConvert` - The file could not be read, converted or written.
/// - `ThreadJoin` - A task panicked or failed to join in the async executor.
pub async fn convert(
    inputs: Vec<String>,
    output: Option<String>,
    format: Format,
    roots: Option<Vec<String>>,
    status_sender: Arc<dyn Fn(Payload) + Send + Sync>,
) -> Result<(), ConvertError> {
    let output = output.filter(|o| !o.is_empty());
    let strip_roots = roots.unwrap_or_default();

    let tasks = inputs
        .into_iter()
        .map(|input| {
            let path_id = hash_djb2(&input);
            let input = Path::new(&input).to_path_buf();
            let status_sender = Arc::clone(&status_sender);

            let output = output.as_ref().map(|output| {
                let mut output = generate_output_path(&input, output, &strip_roots);
                if input.is_file() {
                    output.set_extension(format.as_extension());
                }
                output
            });

            tokio::task::spawn_blocking(move || {
                status_sender(Payload { path_id, status: Status::Processing });

                hkx_io::convert(&input, output.as_deref(), format)
                    .map(|_| {
                        status_sender(Payload { path_id, status: Status::Done });
                    })
                    .map_err(|err| {
                        status_sender(Payload { path_id, status: Status::Error });

                        ConvertOneError::FailedToConvert { input, source: err }
                    })
            })
        })
        .collect::<FuturesUnordered<_>>();

    let results = join_all(tasks).await;

    let mut errors: Vec<ConvertOneError> = Vec::new();
    for result in results {
        match result {
            Ok(Ok(())) => (),
            Ok(Err(err)) => {
                errors.push(err);
            }
            Err(err) => {
                errors.push(ConvertOneError::ThreadJoin { id: err.id() });
            }
        }
    }

    if !errors.is_empty() { Err(ConvertError::Multi { errors }) } else { Ok(()) }
}

#[derive(Debug, snafu::Snafu)]
pub enum ConvertOneError {
    #[snafu(display("{}:\n    {source}", input.display()))]
    FailedToConvert { input: std::path::PathBuf, source: hkx_io::Error },

    #[snafu(display("Join error id: {id}"))]
    ThreadJoin { id: tokio::task::Id },
}

#[derive(Debug, snafu::Snafu)]
pub enum ConvertError {
    #[snafu(display("{}", errors.into_par_iter().map(|e| e.to_string()).collect::<Vec<String>>().join("\n")))]
    Multi { errors: Vec<ConvertOneError> },

    /// Output format parse error. Accepts 'amd64', 'win32', 'xml'. but got {invalid}
    FormatParse { invalid: String },
}
