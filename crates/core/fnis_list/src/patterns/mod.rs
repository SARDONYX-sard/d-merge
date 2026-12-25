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

    let mut animations = Vec::with_capacity(4);
    animations.push(first);
    while let Some(next) = read_animation(lines, |anim_type| anim_type == FNISAnimType::SequencedContinued)? {
        animations.push(next);
    }
    Ok(Some(animations))
}
