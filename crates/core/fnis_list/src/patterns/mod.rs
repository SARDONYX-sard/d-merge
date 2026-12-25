//! What more than one line can be together, and lines of two actors.
pub mod alt_anim;
pub mod chair;
pub mod furniture;
pub mod pair_and_kill;
pub mod sequenced;

use crate::{
    error::Wrong,
    line::{
        anim_types::FNISAnimType,
        fnis_animation::{FNISAnimation, read_animation},
    },
    reader::Lines,
};

/// The next animation, and all `+` after it. `None` if it is not one of the `types`.
///
/// ```text
/// s -a MyWave1 wave1.hkx
/// + -a MyWave2 wave2.hkx
/// b MyOther other.hkx         no longer of it
/// ```
fn read_group<'a>(
    lines: &mut Lines<'a>,
    types: [FNISAnimType; 2],
) -> Result<Option<Vec<FNISAnimation<'a>>>, Wrong<'a>> {
    let Some(first) = read_animation(lines, |anim_type| types.contains(&anim_type))? else {
        return Ok(None);
    };

    // Room for 4, as measured in 206 lists of real mods: all groups of `ch` have 4 animations, all of `fu` have 3, and of
    // 231 groups of `s` 129 have 2 or 3 (most others have 7). It is also what `Vec` takes at the first `push` anyway, for
    // elements of this size. So it changes no speed: it only says what is usual, and a longer group grows as always.
    let mut animations = Vec::with_capacity(4);
    animations.push(first);
    while let Some(next) = read_animation(lines, |anim_type| anim_type == FNISAnimType::SequencedContinued)? {
        animations.push(next);
    }
    Ok(Some(animations))
}
