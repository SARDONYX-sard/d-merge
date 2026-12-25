//! Furniture: `fu` and `fuo` of a list, into `mt_behavior.xml`.
//!
//! # A group
//! One `fu` and the `+` after it, at least 3 animations: the actor sits down, does something, and gets up. Each is a
//! state of the state machine of the group, and starts on its own event.
//!
//! ```text
//! fu -a     Kneel_Enter Kneel_Enter.hkx              first (`F`)
//! +  -o     Kneel_Loop  Kneel_Loop.hkx  AnimObjectMug
//! +  -a     Kneel_Exit  Kneel_Exit.hkx               last (`L`)
//! ```
//!
//! The first and the last play once (`-a`). Those between them repeat, unless they have `-a` too.
//!
//! What goes on when an animation ends:
//!
//! | Animation                  | At its end                                                                       |
//! |----------------------------|----------------------------------------------------------------------------------|
//! | The last one               | The actor leaves the furniture, and `<event>_DONE` is sent: `Kneel_Exit_DONE`    |
//! | Another with `-a`          | The next one starts, 0.3 seconds before                                          |
//! | Another without `-a`       | It repeats, until something sends the event of another one                       |
//!
//! # Marks
//! A list only has `-o`, `-h` and `-st`. From these, FNIS works out for each animation of a group the marks that its
//! template asks for. (`Finish_Multiline` of `GenerateFNISforUsers.exe` 7.6, here `options`)
//!
//! | Mark       | Meaning                                                                                          |
//! |------------|--------------------------------------------------------------------------------------------------|
//! | `F`, `L`   | The first and the last animation of the group                                                    |
//! | `h-`, `h+` | Head tracking stops at the start, and is back at the end                                         |
//! | `o+`, `o-` | Animation objects appear at the start, and disappear at the end                                  |
//!
//! - Head tracking: off from the start of the group to its end. With `-h` at some of the animations, each of the
//!   others switches it off and on again for itself.
//! - The same objects at all animations: they appear once, and disappear after the last one.
//! - Else `fu`: each animation has its own objects. `fuo`: those that the next animation has too stay.
//! - `-st` of the last animation: the objects stay after it.
//!
//! # Foot IK
//! If an animation of the group lifts the actor (`MD` with `z` more than 1), the group switches off the foot IK.
//!
//! # Classes
//! `$RI+n$` of the template. (How to read it: see [`crate::list`].)
//!
//! | n   | One animation (`$fu$`)                            | n   | The group (`$fug$`)                          |
//! |-----|---------------------------------------------------|-----|----------------------------------------------|
//! | 0   | Its state                                         | 0   | Its state, in the root of all furniture      |
//! | 1   | Events when it starts                             | 1-3 | Only with `-AV`: as 4 to 6 of an animation   |
//! | 2   | Events when it ends                               | 4   | The state machine of the animations          |
//! | 3   | To the last animation, on `IdleChairExitStart`    | 5   | To each animation, on its event              |
//! | 4-6 | Only with `-AV`: the variables that are on in it  |     |                                              |
//! | 7   | Its clip                                          |     |                                              |
//! | 8   | What the clip sends: `-T`, and the end (above)    |     |                                              |
mod one_anim;
mod one_group;
mod options;

use fnis_list::patterns::furniture::FurnitureAnimation;

use self::one_group::new_furniture_one_group_patches;
use crate::{collect::owned::OwnedFnisInjection, errors::FnisPatchGenerationError, list::OneListPatch};

pub(super) fn add<'a>(
    out: &mut OneListPatch<'a>,
    owned_data: &'a OwnedFnisInjection,
    furniture: &FurnitureAnimation<'a>,
) -> Result<(), FnisPatchGenerationError> {
    if !owned_data.behavior_entry.is_3rd_person_character() {
        return Err(FnisPatchGenerationError::UnsupportedFurnitureAnimationToCreature {
            path: owned_data.to_list_path(),
        });
    }

    for animation in &furniture.animations {
        out.register_file(animation.flag_set.flags, animation.anim_file);
    }

    let (one, seq, group_root_index) = new_furniture_one_group_patches(furniture, owned_data);
    out.add_to_mt_behavior((one, seq));
    out.furniture_group_root_indexes.push(group_root_index);
    Ok(())
}
