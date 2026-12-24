//! Floating windows: log viewer, settings, confirmation dialog.

mod settings;

mod log;

pub(crate) use self::{log::LogEditor, settings::SettingsTab};
