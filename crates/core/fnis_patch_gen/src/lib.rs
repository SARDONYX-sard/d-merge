// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2023-2025 Pandora Behaviour Engine Contributors
//
// This is based on the logic of Pandora-Behaviour-Engine-Plus.
//! This module defines FNIS animation types and flags.
//!
//! All animation type (`<AnimType>`) and option (`<option>`) definitions
//! are **based on and quoted from** _Fore's_ **"FNIS for Modders_V6.2.pdf"(© Fore)**,
//! which is part of the FNIS (Fores New Idles in Skyrim) modding documentation.
//!
//! # Usage (from `behavior_merge`)
//! 1. [`collect::collect_all_fnis_injections`]: find each FNIS mod's list file, behavior and animations
//! 2. [`collect_borrowed_patches`]: turn them into behavior / anim data / anim set patches + hkx conversion jobs
mod aggregate;
mod alternate;
pub mod collect;
pub mod errors;
mod generate;
mod generated_behaviors;
mod global;
mod havok;
mod list;
mod output;
#[cfg(test)]
mod snapshot_tests;

// The shared modules are imported at the root, so paths read the same as in `behavior_merge`.
// e.g., `crate::config::Config`, `crate::patches::BehaviorPatchesMap`
use behavior_merge_types::{
    Config, OutPutTarget, ParserMode, PriorityMap, anim_data, anim_set, config, patches, template_key,
};

pub use self::{errors::Error, generate::collect_borrowed_patches, output::FNISIoJobRunner};
