//! FNIS Alternate Animation: replaces animations of the game while a variable has the number of a set.
//!
//! ```text
//! AAprefix fsm                              3 letters: the files are `fsm<number of the set>_<file of the game>`
//! AAset _mtidle 2                           a group of animations, and how many sets of it the mod has
//! AAset _mt                                 without a number: 1
//! T fsm0_mt_idle MyEvent 1.5 MyOther 2.0    events that one of the files sends
//! ```
use crate::{
    error::{Problem, Wrong},
    line::Trigger,
    reader::{Lines, Words},
};

/// FNIS Alternate Animation
#[derive(Debug, PartialEq)]
pub struct AlternateAnimation<'a> {
    pub prefix: &'a str,
    pub set: Vec<AASet<'a>>,
    pub trigger: Vec<AnimTrigger<'a>>,
}

/// AlterativeAnimation set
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
    /// animation name
    pub anim_name: &'a str,
    /// Trigger event, time
    pub triggers: Vec<Trigger<'a>>,
}

/// An `AAprefix`, after the first word, and all `AAset` and `T` below it.
pub(crate) fn read_alternate<'a>(
    words: &mut Words<'a>,
    lines: &mut Lines<'a>,
) -> Result<AlternateAnimation<'a>, Wrong<'a>> {
    let prefix = words.expect(Problem::AlternatePrefix)?;
    if prefix.chars().count() != 3 {
        return Err(Problem::AlternatePrefix.at(prefix));
    }
    words.expect_end(Problem::AlternatePrefix)?;

    let (mut set, mut trigger) = (vec![], vec![]);
    loop {
        if let Some(mut words) = lines.next_line_if(|word| word.eq_ignore_ascii_case("AAset")) {
            words.next_word();
            set.push(read_set(&mut words)?);
        } else if let Some(mut words) = lines.next_line_if(|word| word.eq_ignore_ascii_case("T")) {
            words.next_word();
            trigger.push(read_trigger(&mut words)?);
        } else {
            break;
        }
    }

    if set.is_empty() {
        return Err(Problem::AlternatePrefix.at(prefix));
    }
    Ok(AlternateAnimation { prefix, set, trigger })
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

    let mut triggers = vec![];
    while let Some(event) = words.next_word() {
        triggers.push(Trigger { event, time: words.expect_number(Problem::AlternateTrigger)? });
    }
    Ok(AnimTrigger { anim_name, triggers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: &str) -> Result<AlternateAnimation<'_>, Wrong<'_>> {
        let mut lines = Lines::new(list);
        let mut words = lines.next_line().unwrap();
        words.next_word();
        read_alternate(&mut words, &mut lines)
    }

    #[test]
    fn a_prefix_has_sets_and_triggers() {
        let expected = AlternateAnimation {
            prefix: "fsm",
            set: vec![AASet { group: "_mt", slots: 9 }, AASet { group: "_mtidle", slots: 1 }],
            trigger: vec![AnimTrigger {
                anim_name: "fsm0_mt_idle",
                triggers: vec![Trigger { event: "start", time: 0.0 }, Trigger { event: "end", time: 1.5 }],
            }],
        };
        let list = "  AAprefix fsm\nAAset _mt 9 ' all\n\n AAset _mtidle\nT fsm0_mt_idle start 0.0 end 1.5\nb A a.hkx";
        assert_eq!(read(list), Ok(expected));
    }

    #[test]
    fn a_wrong_word_is_the_place_of_the_error() {
        for (list, problem, place) in [
            ("AAprefix", Problem::AlternatePrefix, ""),
            ("AAprefix fsmm\nAAset _mt 9", Problem::AlternatePrefix, "fsmm"),
            ("AAprefix fsm", Problem::AlternatePrefix, "fsm"),
            ("AAprefix fsm\nAAset _mt x", Problem::AlternateSet, "x"),
            ("AAprefix fsm\nAAset _mt 11", Problem::AlternateSet, "11"),
            ("AAprefix fsm\nAAset _mt 1\nT _mt trig x", Problem::AlternateTrigger, "x"),
        ] {
            assert_eq!(read(list), Err(problem.at(place)), "{list}");
        }
    }
}
