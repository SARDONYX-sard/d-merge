//! Two actors: `pa` and `km`.
//!
//! ```text
//! pa -o,D3.5,TMyHit/2.5 MyHug my_hug.hkx AnimObjectSword AnimObjectAxe/2
//! ```
//!
//! - `D<time>`: the length of the animation, which FNIS cannot see in the file here. It must be there.
//! - `/1`, `/2`: which actor has the [AnimObject](crate::line::anim_object). Without it, the first.
//! - `MD` and `RD` can be below it, but do nothing: the animations of `animationdatasinglefile.txt` are of one actor.
use crate::{
    error::Wrong,
    line::{
        anim_object::{AnimObject, read_objects},
        flags::{FNISAnimFlags, FNISPairAndKillMoveAnimFlagSet, read_paired_flags},
        fnis_animation::read_event_and_file,
    },
    reader::Words,
};

#[derive(Debug, PartialEq)]
pub struct FNISPairedAndKillAnimation<'a> {
    pub kind: FNISPairedType,
    pub flag_set: FNISPairAndKillMoveAnimFlagSet<'a>,
    pub anim_event: &'a str,
    pub anim_file: &'a str,
    /// Animation objects
    pub anim_objects: Vec<AnimObject<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FNISPairedType {
    /// paired animation
    Paired,
    /// kill move
    KilMove,
}

/// `-<option,option ...> <AnimEvent> <AnimFile> [<AnimObject>/<1 or 2> ...]`, after the type.
pub(crate) fn read_paired<'a>(
    kind: FNISPairedType,
    words: &mut Words<'a>,
) -> Result<FNISPairedAndKillAnimation<'a>, Wrong<'a>> {
    let flag_set = read_paired_flags(words)?;
    let (anim_event, anim_file) = read_event_and_file(words)?;
    let anim_objects = read_objects(words, flag_set.flags.contains(FNISAnimFlags::AnimObjects), |object| object)?;

    Ok(FNISPairedAndKillAnimation { kind, flag_set, anim_event, anim_file, anim_objects })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::{Trigger, anim_object::ActorRole};

    #[test]
    fn each_actor_has_objects() {
        let line = "-o,D3.466667,Tnpcsoundplay.npckillchop/2.555,T2_killactor/3.333 HugB paired_hugb.hkx AnimObjectSword/1 AnimObjectAxe/2";

        let expected = FNISPairedAndKillAnimation {
            kind: FNISPairedType::Paired,
            flag_set: FNISPairAndKillMoveAnimFlagSet {
                flags: FNISAnimFlags::AnimObjects,
                duration: 3.466667,
                triggers: vec![Trigger { event: "npcsoundplay.npckillchop", time: 2.555 }],
                triggers2: vec![Trigger { event: "2_killactor", time: 3.333 }],
            },
            anim_event: "HugB",
            anim_file: "paired_hugb.hkx",
            anim_objects: vec![
                AnimObject { name: "AnimObjectSword", role: ActorRole::Active },
                AnimObject { name: "AnimObjectAxe", role: ActorRole::Passive },
            ],
        };

        assert_eq!(read_paired(FNISPairedType::Paired, &mut Words::new(line)), Ok(expected));
    }
}
