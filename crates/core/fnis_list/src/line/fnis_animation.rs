//! - FNIS Animation: `<AnimType> [-<option,option,...>] <AnimEvent> <AnimFile> [<AnimObject> ...]`
//!
//! Below it, lines that belong to it:
//!
//! ```text
//! b -a MyTurn my_turn.hkx
//! MD 2.0 0 0 0               all `MD` first, one at least if there is an `RD`
//! RD 1.0 90                  times rise, for `MD` and `RD` each on its own
//! RD 2.0 0
//! ```

use skyrim_anim_data::anim_data::Key;

use crate::{
    error::{Problem, Wrong},
    line::{
        anim_object::read_objects,
        anim_types::FNISAnimType,
        flags::{FNISAnimFlagSet, FNISAnimFlags, read_flags},
        motion::{BEFORE_FIRST, read_motion},
        rotation::{RotationData, read_rotation},
    },
    reader::{Lines, Words},
};

#[derive(Debug, PartialEq)]
pub struct FNISAnimation<'a> {
    /// Animation kind
    pub anim_type: FNISAnimType,
    /// SimpleFlags + Flag with Values
    pub flag_set: FNISAnimFlagSet<'a>,
    /// event name. e.g. `HeadTrackingOff`
    pub anim_event: &'a str,
    pub anim_file: &'a str,
    pub anim_objects: Vec<&'a str>,
    /// For `animationdatasinglefile.txt`
    pub motions: Vec<Key<'a>>,
    /// For `animationdatasinglefile.txt`
    pub rotations: Vec<RotationData<'a>>,
}

/// The animation in the next line, and the lines that belong to it. `None` if no animation is there.
pub(crate) fn read_animation<'a>(
    lines: &mut Lines<'a>,
    is_wanted: impl FnOnce(FNISAnimType) -> bool,
) -> Result<Option<FNISAnimation<'a>>, Wrong<'a>> {
    let mut found = None;
    let line = lines.next_line_if(|word| {
        found = FNISAnimType::from_word(word);
        found.is_some_and(is_wanted)
    });
    let (Some(mut words), Some(anim_type)) = (line, found) else {
        return Ok(None);
    };
    words.next_word(); // the type

    let mut animation = read_line(anim_type, &mut words)?;
    (animation.motions, animation.rotations) = read_motions(lines, animation.flag_set.flags)?;
    Ok(Some(animation))
}

/// `[-<option,option,...>] <AnimEvent> <AnimFile> [<AnimObject> ...]`
fn read_line<'a>(anim_type: FNISAnimType, words: &mut Words<'a>) -> Result<FNISAnimation<'a>, Wrong<'a>> {
    let flag_set = read_flags(words)?;
    let (anim_event, anim_file) = read_event_and_file(words)?;

    let has_objects = anim_type == FNISAnimType::AnimObject || flag_set.flags.contains(FNISAnimFlags::AnimObjects);
    let anim_objects = read_objects(words, has_objects, |object| object.name)?;

    Ok(FNISAnimation { anim_type, flag_set, anim_event, anim_file, anim_objects, motions: vec![], rotations: vec![] })
}

/// e.g. `MyEvent my.hkx`
pub(crate) fn read_event_and_file<'a>(words: &mut Words<'a>) -> Result<(&'a str, &'a str), Wrong<'a>> {
    let is_option = |word: &str| word.starts_with('-');

    let event = words.expect(Problem::MissingEvent)?;
    if is_option(event) {
        return Err(Problem::OptionsApart.at(event));
    }
    if event.len() > 4 && has_hkx_extension(event) {
        return Err(Problem::MissingEvent.at(event));
    }

    let file = words.expect(Problem::MissingFile)?;
    if is_option(file) { Err(Problem::OptionsApart.at(file)) } else { Ok((event, file)) }
}

/// e.g. `my.hkx`
pub(crate) fn has_hkx_extension(word: &str) -> bool {
    word.get(word.len().saturating_sub(4)..).is_some_and(|end| end.eq_ignore_ascii_case(".hkx"))
}

/// All `MD` and `RD` after an animation.
pub(crate) fn read_motions<'a>(
    lines: &mut Lines<'a>,
    flags: FNISAnimFlags,
) -> Result<(Vec<Key<'a>>, Vec<RotationData<'a>>), Wrong<'a>> {
    let (mut motions, mut rotations) = (vec![], vec![]);
    let (mut motion_time, mut rotation_time) = (BEFORE_FIRST, BEFORE_FIRST);

    while let Some(first) = lines.first_word() {
        let is_motion = first.eq_ignore_ascii_case("MD");
        if !is_motion && !first.eq_ignore_ascii_case("RD") {
            break;
        }
        let Some(mut words) = lines.next_line() else { break };
        words.next_word();

        if flags.contains(FNISAnimFlags::MotionDriven) {
            return Err(Problem::MotionOfMotionDriven.at(first));
        }
        if is_motion {
            if !rotations.is_empty() {
                return Err(Problem::MotionAfterRotation.at(first));
            }
            motions.push(read_motion(&mut words, &mut motion_time)?);
        } else {
            if motions.is_empty() {
                return Err(Problem::RotationWithoutMotion.at(first));
            }
            rotations.push(read_rotation(&mut words, &mut rotation_time)?);
        }
    }
    Ok((motions, rotations))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: &str) -> Result<FNISAnimation<'_>, Wrong<'_>> {
        read_animation(&mut Lines::new(list), |_| true).map(Option::unwrap)
    }

    #[test]
    fn an_animation_with_an_object() {
        assert_eq!(
            read("+ -o,k MyCheerSA3 MyCheerAnim2.hkx AnimObjectIronSword\n"),
            Ok(FNISAnimation {
                anim_type: FNISAnimType::SequencedContinued,
                flag_set: FNISAnimFlagSet {
                    flags: FNISAnimFlags::AnimObjects | FNISAnimFlags::Known,
                    ..Default::default()
                },
                anim_event: "MyCheerSA3",
                anim_file: "MyCheerAnim2.hkx",
                anim_objects: vec!["AnimObjectIronSword"],
                motions: vec![],
                rotations: vec![],
            })
        );
    }

    #[test]
    fn the_lines_below_belong_to_it() {
        let animation =
            read("b A a.hkx\nMD 1 0 9 0\nVersion V1.0\nMD 2 0 0 0\n' turn\nRD 1 90\nRD 2 0\nb B b.hkx").unwrap();
        assert_eq!((animation.motions.len(), animation.rotations.len()), (2, 2));
    }
}
