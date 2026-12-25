//! Furniture: `fu` or `fuo`, and two or more `+`.
//!
//! ```text
//! fu -a       Kneel_Enter Kneel_Enter.hkx                      sits down: plays once
//! +  -o,B1.2  Kneel_Loop  Kneel_Loop.hkx  AnimObjectTankard    repeats, until something sends `Kneel_Exit`
//! +  -a       Kneel_Exit  Kneel_Exit.hkx                       gets up: plays once
//! ```
//!
//! The first and the last must have `-a`. Those between them can have it or not, as in a
//! [sequence](super::sequenced).
//!
//! The AnimObjects of the second animation above, if the third has the same:
//!
//! | Animation | `fu`                 | `fuo` ("optimized")   |
//! |-----------|----------------------|-----------------------|
//! | second    | appears, disappears  | appears               |
//! | third     | appears, disappears  | disappears            |
use crate::{
    error::{Problem, Wrong},
    line::{anim_types::FNISAnimType, flags::FNISAnimFlags, fnis_animation::FNISAnimation},
    patterns::read_group,
    reader::Lines,
};

/// Furniture animation
#[derive(Debug, PartialEq)]
pub struct FurnitureAnimation<'a> {
    /// At least 3
    pub animations: Vec<FNISAnimation<'a>>,
}

/// `None` if the next line is no `fu` or `fuo`.
pub(crate) fn read_furniture<'a>(lines: &mut Lines<'a>) -> Result<Option<FurnitureAnimation<'a>>, Wrong<'a>> {
    let place = lines.first_word().unwrap_or_default();
    let Some(animations) = read_group(lines, [FNISAnimType::Furniture, FNISAnimType::FurnitureOptimized])? else {
        return Ok(None);
    };

    let [first, _middle, .., last] = animations.as_slice() else {
        return Err(Problem::ShortFurniture.at(place));
    };

    let repeats = |animation: &FNISAnimation<'_>| !animation.flag_set.flags.contains(FNISAnimFlags::Acyclic);
    if repeats(first) {
        return Err(Problem::FurnitureStartLoops.at(place));
    }
    if repeats(last) {
        return Err(Problem::FurnitureEndLoops.at(last.anim_event));
    }
    Ok(Some(FurnitureAnimation { animations }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::flags::FNISAnimFlagSet;

    #[test]
    fn a_furniture_has_all_plus_lines() {
        let list = r"fu -a Kneel_Enter Kneel_Enter.hkx
+ -o,B1.2 Kneel_Loop1 Kneel_Loop1.hkx myAnimObject1 myAnimObject2
+ -o Kneel_Loop2 Kneel_Loop2.hkx myAnimObject1 myAnimObject2
+ -a,o Kneel_Exit Kneel_Exit.hkx myAnimObject1 myAnimObject2";

        let expected = FurnitureAnimation {
            animations: vec![
                FNISAnimation {
                    anim_type: FNISAnimType::Furniture,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::Acyclic,
                        blend_time: None,
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "Kneel_Enter",
                    anim_file: "Kneel_Enter.hkx",
                    anim_objects: vec![],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
                FNISAnimation {
                    anim_type: FNISAnimType::SequencedContinued,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::AnimObjects,
                        blend_time: Some(1.2),
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "Kneel_Loop1",
                    anim_file: "Kneel_Loop1.hkx",
                    anim_objects: vec!["myAnimObject1", "myAnimObject2"],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
                FNISAnimation {
                    anim_type: FNISAnimType::SequencedContinued,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::AnimObjects,
                        blend_time: None,
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "Kneel_Loop2",
                    anim_file: "Kneel_Loop2.hkx",
                    anim_objects: vec!["myAnimObject1", "myAnimObject2"],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
                FNISAnimation {
                    anim_type: FNISAnimType::SequencedContinued,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::Acyclic | FNISAnimFlags::AnimObjects,
                        blend_time: None,
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "Kneel_Exit",
                    anim_file: "Kneel_Exit.hkx",
                    anim_objects: vec!["myAnimObject1", "myAnimObject2"],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
            ],
        };

        assert_eq!(read_furniture(&mut Lines::new(list)), Ok(Some(expected)));
    }

    #[test]
    fn those_in_the_middle_can_play_once() {
        let list = "fuo -a A a.hkx\n+ -a B b.hkx\n+ -a C c.hkx";
        assert_eq!(read_furniture(&mut Lines::new(list)).unwrap().unwrap().animations.len(), 3);
    }
}
