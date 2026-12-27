//! Animations that the behavior of the mod itself plays: `b`, and each animation of a sequence (`s`, `so`, `+`).
//!
//! So only what is outside of that behavior is made here.
use std::borrow::Cow;

use fnis_list::line::fnis_animation::FNISAnimation;

use crate::{
    collect::owned::OwnedFnisInjection,
    list::{OneListPatch, anim_data::new_anim_data_patch},
};

pub(super) fn add<'a>(out: &mut OneListPatch<'a>, owned_data: &'a OwnedFnisInjection, animation: FNISAnimation<'a>) {
    out.register_file(animation.flag_set.flags, animation.anim_file);

    // FNIS leaves these events, and those of `-T`, to the behavior of the mod: it adds only those of `pa` and `km` to
    // the master.
    out.events.insert(Cow::Borrowed(animation.anim_event));
    out.add_trigger_events(&animation.flag_set.triggers);

    out.anim_data_patches.extend(new_anim_data_patch(owned_data, animation));
}
