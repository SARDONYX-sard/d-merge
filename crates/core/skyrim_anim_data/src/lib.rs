//! The two files that tell the game about animations, and the Nemesis patches of them.
//!
//! | Module        | File                             | What is in it                                             |
//! | ------------- | -------------------------------- | --------------------------------------------------------- |
//! | [`anim_data`] | `animationdatasinglefile.txt`    | per project: the clips, their triggers and their movement |
//! | [`anim_set`]  | `animationsetdatasinglefile.txt` | per project: which attacks and hkx go with which weapons  |
//!
//! Both are plain lines without any keys: what a line means depends on the lines before it. So
//!
//! - `lines` reads line by line, and every error says at which line it is.
//! - [`patch`] finds the marked changes of a patch, and what of the file they change.
//!
//! The template of a merge is a [`packed`] file: only the projects that a mod changes are read from it.
//!
//! A file and its patches borrow from their text: nothing is copied but what a merge makes up.
#![deny(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::unwrap_used))]

pub mod anim_data;
pub mod anim_set;
pub(crate) mod lines;
mod opened;
pub mod packed;
pub mod patch;
pub mod projects;

use std::borrow::Cow;

pub use self::{
    lines::Counts,
    opened::{Project, Projects, find},
};

/// Text of a file or a patch, or made up by a merge.
pub type Str<'a> = Cow<'a, str>;

/// Reads or changes failed, with the place in the text.
pub type Error = winnow_ext::ReadableError;

pub type Result<T, E = Error> = std::result::Result<T, E>;
