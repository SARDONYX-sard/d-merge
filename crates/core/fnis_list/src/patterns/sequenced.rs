//! Sequence: `s` or `so`, and one or more `+`.
//!
//! ```text
//! s -a     MyCheer1 my_cheer1.hkx       plays once, then the next one starts
//! +        MyCheer2 my_cheer2.hkx       repeats, until something sends `MyCheer3`
//! + -a     MyCheer3 my_cheer3.hkx       plays once, then the actor leaves the sequence
//! ```
//!
//! | Animation             | At its end                                                                    |
//! |-----------------------|-------------------------------------------------------------------------------|
//! | The last one, `-a`    | The actor leaves the sequence. The event for this is sent                     |
//! | Another one with `-a` | The next one starts, 0.3 seconds before                                       |
//! | Without `-a`          | It repeats, until something sends the event of another one. Also the last one |
//!
//! So `-a` is a choice at each of them. FNIS only wants two or more animations.
//!
//! With `s`, each animation shows and takes away its own AnimObjects. With `so` ("optimized"), those that the next one
//! has too stay.
use crate::{
    error::{Problem, Wrong},
    line::{anim_types::FNISAnimType, fnis_animation::FNISAnimation},
    patterns::read_group,
    reader::Lines,
};

/// sequenced animations
#[derive(Debug, PartialEq)]
pub struct SequencedAnimation<'a> {
    /// At least 2
    pub animations: Vec<FNISAnimation<'a>>,
}

/// `None` if the next line is no `s` or `so`.
pub(crate) fn read_sequence<'a>(lines: &mut Lines<'a>) -> Result<Option<SequencedAnimation<'a>>, Wrong<'a>> {
    let place = lines.first_word().unwrap_or_default();
    let Some(animations) = read_group(lines, [FNISAnimType::Sequenced, FNISAnimType::SequencedOptimized])? else {
        return Ok(None);
    };

    if animations.len() < 2 {
        return Err(Problem::ShortSequence.at(place));
    }
    Ok(Some(SequencedAnimation { animations }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::flags::{FNISAnimFlagSet, FNISAnimFlags};

    #[test]
    fn a_sequence_has_all_plus_lines() {
        let list = r"s -a,k MyCheerSA1 ..\idlewave.hkx
+ -o MyCheerSA2 MyCheerAnim1.hkx AnimObjectIronSword
+ -o,k MyCheerSA3 MyCheerAnim2.hkx AnimObjectIronSword";

        let expected = SequencedAnimation {
            animations: vec![
                FNISAnimation {
                    anim_type: FNISAnimType::Sequenced,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::Acyclic | FNISAnimFlags::Known,
                        blend_time: None,
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "MyCheerSA1",
                    anim_file: "..\\idlewave.hkx",
                    anim_objects: vec![],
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
                    anim_event: "MyCheerSA2",
                    anim_file: "MyCheerAnim1.hkx",
                    anim_objects: vec!["AnimObjectIronSword"],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
                FNISAnimation {
                    anim_type: FNISAnimType::SequencedContinued,
                    flag_set: FNISAnimFlagSet {
                        flags: FNISAnimFlags::AnimObjects | FNISAnimFlags::Known,
                        blend_time: None,
                        triggers: vec![],
                        anim_vars: vec![],
                    },
                    anim_event: "MyCheerSA3",
                    anim_file: "MyCheerAnim2.hkx",
                    anim_objects: vec!["AnimObjectIronSword"],
                    anim_vars: vec![],
                    motions: vec![],
                    rotations: vec![],
                },
            ],
        };

        assert_eq!(read_sequence(&mut Lines::new(list)), Ok(Some(expected)));
    }

    /// The type does not matter, and neither does `-a`.
    #[test]
    fn any_of_them_can_repeat() {
        for list in ["s A a.hkx\n+ B b.hkx", "so -a A a.hkx\n+ -a B b.hkx", "s A a.hkx\n+ -a B b.hkx"] {
            let sequence = read_sequence(&mut Lines::new(list)).unwrap().unwrap();
            assert_eq!(sequence.animations.len(), 2);
        }
    }
}
