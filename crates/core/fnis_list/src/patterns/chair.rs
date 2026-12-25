//! Chair: `ch`, and three `+`.
//!
//! ```text
//! ch -o PlayFlute   flute_start.hkx AnimObjectFlute     its event starts the group
//! +     PlayFlute_2 flute_base.hkx                      the events of these are never used
//! +     PlayFlute_3 flute_variant1.hkx
//! +     PlayFlute_4 flute_variant2.hkx
//! ```
//!
//! The document has only `-o`. FNIS also reads the other options, but its templates of `ch` have no place for them. Of
//! the `+` lines, only the files are used: the AnimObjects are those of the first line.
use crate::{
    error::{Problem, Wrong},
    line::{anim_types::FNISAnimType, fnis_animation::FNISAnimation},
    patterns::read_group,
    reader::Lines,
};

#[derive(Debug, PartialEq)]
pub struct FNISChairAnimation<'a> {
    /// start chair animation
    pub start: FNISAnimation<'a>,
    /// The files after it: base, variant 1, variant 2
    pub sequenced: [&'a str; 3],
}

/// `None` if the next line is no `ch`.
pub(crate) fn read_chair<'a>(lines: &mut Lines<'a>) -> Result<Option<FNISChairAnimation<'a>>, Wrong<'a>> {
    let place = lines.first_word().unwrap_or_default();
    let Some(animations) = read_group(lines, [FNISAnimType::Chair; 2])? else {
        return Ok(None);
    };

    let animations: [_; 4] = animations.try_into().map_err(|_| Problem::ChairLines.at(place))?;
    let [start, others @ ..] = animations;
    Ok(Some(FNISChairAnimation { start, sequenced: others.map(|other| other.anim_file) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::flags::{FNISAnimFlagSet, FNISAnimFlags};

    #[test]
    fn a_chair_has_a_start_and_three_files() {
        let list = r"ch -o PlayFluteSitting PlayFluteSittingStart.hkx AnimObjectFlute
+ PlayFluteSitting_2 PlayFluteSittingIdlebase.hkx
' comment
+ PlayFluteSitting_3 PlayFluteSittingIdlevar1.hkx ' comment
+ -o PlayFluteSitting_4 PlayFluteSittingIdlevar2.hkx AnimObjectFlute";

        let expected = FNISChairAnimation {
            start: FNISAnimation {
                anim_type: FNISAnimType::Chair,
                anim_event: "PlayFluteSitting",
                anim_file: "PlayFluteSittingStart.hkx",
                anim_objects: vec!["AnimObjectFlute"],
                flag_set: FNISAnimFlagSet { flags: FNISAnimFlags::AnimObjects, ..Default::default() },
                anim_vars: vec![],
                motions: vec![],
                rotations: vec![],
            },
            sequenced: ["PlayFluteSittingIdlebase.hkx", "PlayFluteSittingIdlevar1.hkx", "PlayFluteSittingIdlevar2.hkx"],
        };
        assert_eq!(read_chair(&mut Lines::new(list)), Ok(Some(expected)));
    }
}
