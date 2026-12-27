//! Motion Data parsing: `MD <time> <dx> <dy> <dz>`
use std::borrow::Cow;

use skyrim_anim_data::anim_data::Key;

use crate::{
    error::{Problem, Wrong},
    reader::Words,
};

/// The time that FNIS has before the first `MD` or `RD`. So the first can be at 0.
pub(crate) const BEFORE_FIRST: f32 = -0.01;

/// `<time> <dx> <dy> <dz>`, after the first word. e.g. `1.5 0 60 0`
///
/// Words after it are ignored, as in FNIS.
///
/// `last_time`: that of the `MD` above, or [`BEFORE_FIRST`].
pub(crate) fn read_motion<'a>(words: &mut Words<'a>, last_time: &mut f32) -> Result<Key<'a>, Wrong<'a>> {
    let time = read_later_time(words, last_time, Problem::Motion)?;

    let translation = words.text_of(|words| {
        for _axis in ["x", "y", "z"] {
            words.expect_number(Problem::Motion)?;
        }
        Ok(())
    })?;

    Ok(Key { time: Cow::Borrowed(time), text: Cow::Borrowed(translation) })
}

/// The time of an `MD` or `RD`, as text. It must be later than `last_time`, and takes its place.
pub(crate) fn read_later_time<'a>(
    words: &mut Words<'a>,
    last_time: &mut f32,
    problem: Problem,
) -> Result<&'a str, Wrong<'a>> {
    let text = words.first().unwrap_or_else(|| words.rest());
    let time = words.expect_number(problem)?;
    if time <= *last_time {
        return Err(Problem::TimeNotLater.at(text));
    }
    *last_time = time;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Key<'_>, Wrong<'_>> {
        read_motion(&mut Words::new(line), &mut BEFORE_FIRST.clone())
    }

    #[test]
    fn a_motion_has_a_time_and_three_numbers() {
        assert_eq!(read("2.5 0 0 30 "), Ok(Key { time: Cow::Borrowed("2.5"), text: Cow::Borrowed("0 0 30") }));
        assert_eq!(read("abc 0 0 30"), Err(Problem::Motion.at("abc")));
        assert_eq!(read("1 0 30"), Err(Problem::Motion.at("")));
        assert_eq!(read("1 0 0 30 more"), Ok(Key { time: Cow::Borrowed("1"), text: Cow::Borrowed("0 0 30") }));
    }

    #[test]
    fn times_rise() {
        let mut last_time = BEFORE_FIRST;
        assert!(read_motion(&mut Words::new("0 0 0 0"), &mut last_time).is_ok());
        assert!(read_motion(&mut Words::new("1.5 0 0 0"), &mut last_time).is_ok());
        let again = read_motion(&mut Words::new("1.5 0 0 0"), &mut last_time);
        assert_eq!(again, Err(Problem::TimeNotLater.at("1.5")));
    }
}
