//! Counts what a merge made, against the limits of the game, and checks its objects.
//!
//! ```text
//! merge ── each file it wrote ──> Collector ─┐
//! templates: what no mod changed ────────────┼─ finish ─> Report ─ nodes:      0_master     11,896 / 65,535
//! `Data`: behaviors and OAR files of mods ───┘                   └ animations: defaultmale   3,468 / 32,767
//! ```
//!
//! # The limits
//! - **Nodes** ([`NODE_LIMIT`]): the game numbers the nodes of a behavior and all behaviors it refers to with 16 bits
//!   (`hkbNode::id`). Past it two state machines get one number, and the game crashes when it looks for one of them.
//!   See `CountNodes` in `src/core/GraphInjector.cpp` of <https://github.com/skypia0147-dev/Animation-Injector>.
//! - **Animations** ([`ANIMATION_LIMIT`]): a clip has the index of its animation as a signed 16-bit number
//!   (`hkbClipGenerator::animationBindingIndex`). Open Animation Replacer adds its files to the same list, see
//!   `TryAddAnimationToAnimationBundleNames` in <https://github.com/ersh1/OpenAnimationReplacer>.
//!
//! # The objects
//! What is wrong between the objects of a file it wrote, e.g. two states with one `stateId`: see [`ObjectProblem`].
//!
//! # The files it uses
//! Whether the animations, skeletons and behaviors that are named are of LE or SE, as the merge is: see [`UsedHkx`].
//!
//! # What can differ from the game
//! - OAR takes files with equal content as one, so it can have less than what is counted here.
//! - A behavior that others refer to more than once is counted once.
#![deny(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::indexing_slicing))]

mod collector;
mod game_path;
mod hkx_file;
mod oar;
mod objects;
mod patch_mod;
mod report;
mod used_hkx;

pub use self::{
    collector::{Collector, Sources},
    objects::{Level, ObjectProblem, ProblemKind},
    patch_mod::{PatchMod, PatchSource},
    report::{Check, FileCheck, Missing, Report},
    used_hkx::{HkxProblem, UsedHkx},
};

/// Ids are from 0 to 0xFFFE: 0xFFFF is "no id".
pub const NODE_LIMIT: usize = 0xFFFF;

/// The highest index an `i16` has. With `bIncreaseAnimationLimit` of OAR (off by default) it is 65,534.
pub const ANIMATION_LIMIT: usize = 0x7FFF;
