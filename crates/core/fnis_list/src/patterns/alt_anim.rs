//! FNIS Alternate Animation: replaces animations of the game while a variable has the number of a set.
//!
//! ```text
//! AAprefix fsm                                  3 letters: the files are `fsm<number of the set>_<file of the game>`
//! AAset _mtidle 2                               a group of animations, and how many sets of it the mod has
//! AAset _mt                                     without a number: 1
//! T fsm0_mt_idle.hkx MyEvent 1.5 MyOther -0.3   when one of the files sends which events
//! ```
//!
//! `T`: these events take the place of those that the animation of the game has. A negative time is from the end. Without
//! a `T`, the events are those of the game.
use crate::{
    error::{Problem, Wrong},
    line::{Trigger, fnis_animation::has_hkx_extension},
    reader::Words,
};

/// FNIS Alternate Animation
#[derive(Debug, PartialEq)]
pub struct AlternateAnimation<'a> {
    pub prefix: &'a str,
    pub set: Vec<AASet<'a>>,
    /// `fnis_patch_gen` does not use these yet: see its `alternate` module.
    pub trigger: Vec<AnimTrigger<'a>>,
}

/// AlternativeAnimation set
///
/// `AAset <animation_group> <number>`
#[derive(Debug, Clone, PartialEq)]
pub struct AASet<'a> {
    pub group: &'a str,
    /// 1 to 10
    pub slots: u64,
}

/// `T <alternate_animation> <trigger1> <time1> ...`
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTrigger<'a> {
    /// Always with `.hkx`. e.g. `fsm0_mt_idle.hkx`
    pub anim_name: &'a str,
    /// Trigger event, time
    pub triggers: Vec<Trigger<'a>>,
}

/// One line of `AAprefix`, `AAset` or `T`: into `all`, that has those of the lines before.
///
/// `AAset` and `T` belong to the last `AAprefix`. Other lines can be between them.
pub(crate) fn read_alternate_line<'a>(
    words: &mut Words<'a>,
    all: &mut Vec<AlternateAnimation<'a>>,
) -> Result<(), Wrong<'a>> {
    let first = words.expect(Problem::UnknownLine)?;
    if first.eq_ignore_ascii_case("AAprefix") {
        all.push(AlternateAnimation { prefix: read_prefix(words)?, set: vec![], trigger: vec![] });
        return Ok(());
    }

    let of_prefix = all.last_mut().ok_or_else(|| Problem::AlternateWithoutPrefix.at(first))?;
    if first.eq_ignore_ascii_case("AAset") {
        of_prefix.set.push(read_set(words)?);
    } else {
        of_prefix.trigger.push(read_trigger(words)?);
    }
    Ok(())
}

/// `<3 letters>`
fn read_prefix<'a>(words: &mut Words<'a>) -> Result<&'a str, Wrong<'a>> {
    let prefix = words.expect(Problem::AlternatePrefix)?;
    if prefix.chars().count() != 3 {
        return Err(Problem::AlternatePrefix.at(prefix));
    }
    words.expect_end(Problem::AlternatePrefix)?;
    Ok(prefix)
}

/// `<animation_group> [<number>]`
fn read_set<'a>(words: &mut Words<'a>) -> Result<AASet<'a>, Wrong<'a>> {
    let group = words.expect(Problem::AlternateSet)?;
    let slots = if words.is_at_end() {
        1
    } else {
        words.expect_value(Problem::AlternateSet, |slots| (1..=10).contains(slots))?
    };
    words.expect_end(Problem::AlternateSet)?;
    Ok(AASet { group, slots })
}

/// `<alternate_animation> <trigger1> <time1> ...`
fn read_trigger<'a>(words: &mut Words<'a>) -> Result<AnimTrigger<'a>, Wrong<'a>> {
    let anim_name = words.expect(Problem::AlternateTrigger)?;
    if !has_hkx_extension(anim_name) {
        return Err(Problem::AlternateTrigger.at(anim_name));
    }

    let mut triggers = vec![];
    while let Some(event) = words.next_word() {
        triggers.push(Trigger { event, time: words.expect_number(Problem::AlternateTrigger)? });
    }
    Ok(AnimTrigger { anim_name, triggers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &str) -> Result<Vec<AlternateAnimation<'_>>, Wrong<'_>> {
        let mut all = vec![];
        lines.lines().try_for_each(|line| read_alternate_line(&mut Words::new(line), &mut all))?;
        Ok(all)
    }

    #[test]
    fn a_prefix_has_sets_and_triggers() {
        let expected = AlternateAnimation {
            prefix: "fsm",
            set: vec![AASet { group: "_mt", slots: 9 }, AASet { group: "_mtidle", slots: 1 }],
            trigger: vec![AnimTrigger {
                anim_name: "fsm0_mt_idle.hkx",
                triggers: vec![Trigger { event: "start", time: 0.0 }, Trigger { event: "end", time: 1.5 }],
            }],
        };
        let list = "AAprefix fsm\nAAset _mt 9\nAAset _mtidle\nT fsm0_mt_idle.hkx start 0.0 end 1.5";
        assert_eq!(read(list), Ok(vec![expected]));
    }

    #[test]
    fn a_line_belongs_to_the_last_prefix() {
        let all = read("AAprefix abc\nAAset _mt\nAAprefix xyz\nAAset _mt\nAAset _mtidle").unwrap();
        let sets: Vec<_> = all.iter().map(|animation| (animation.prefix, animation.set.len())).collect();
        assert_eq!(sets, [("abc", 1), ("xyz", 2)]);
    }

    #[test]
    fn a_wrong_word_is_the_place_of_the_error() {
        for (list, problem, place) in [
            ("AAprefix", Problem::AlternatePrefix, ""),
            ("AAprefix fsmm\nAAset _mt 9", Problem::AlternatePrefix, "fsmm"),
            ("AAprefix fsm abc", Problem::AlternatePrefix, "abc"),
            ("T fsm0_mt_idle.hkx start 0.0", Problem::AlternateWithoutPrefix, "T"),
            ("AAprefix fsm\nAAset _mt x", Problem::AlternateSet, "x"),
            ("AAprefix fsm\nAAset _mt 11", Problem::AlternateSet, "11"),
            ("AAprefix fsm\nT fsm0_mt_idle.hkx start x", Problem::AlternateTrigger, "x"),
            ("AAprefix fsm\nT fsm0_mt_idle start 0.0", Problem::AlternateTrigger, "fsm0_mt_idle"),
        ] {
            assert_eq!(read(list), Err(problem.at(place)), "{list}");
        }
    }
}
