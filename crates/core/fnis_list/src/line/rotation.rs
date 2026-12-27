//! Rotation Data parsing: `RD ...`
//!
//! FNIS rotation data can be in two formats. This module parses the line into a structured format.
//!
//! Format:
//! - `RD <time: f32> <quat_1: f32> <quat_2: f32> <quat_3: f32> <quat_4: f32>`
//! - `RD <time: f32> <delta_z_angle: f32>`

use skyrim_anim_data::anim_data::Key;

use crate::{
    error::{Problem, Wrong},
    line::motion::read_later_time,
    reader::Words,
};

/// Rotation data for an animation with a common `time` and specific format data.
#[derive(Debug, PartialEq)]
pub struct RotationData<'a> {
    /// Time at which this rotation occurs
    pub time: &'a str,
    /// Rotation format (quaternion or delta z)
    pub format: RotationFormat<'a>,
}

impl<'a> RotationData<'a> {
    pub fn into_key(self) -> Key<'a> {
        use std::borrow::Cow;

        let Self { time, format } = self;
        let time = Cow::Borrowed(time);

        match format {
            RotationFormat::Quaternion { text } => Key { time, text: Cow::Borrowed(text) },
            RotationFormat::DeltaZAngle { delta_z_angle } => {
                // Heap alloc optimization
                if delta_z_angle == 0.0 {
                    return Key {
                        time,
                        // NOTE: This is a quaternion. For zero rotation, the identity quaternion is (0, 0, 0, 1), so w must be 1.0.
                        text: Cow::Borrowed("0 0 0.000000 1.000000"),
                    };
                }

                let (x, y, z, w) = quat_from_z(delta_z_angle);
                let text = Cow::Owned(format!("{x} {y} {z} {w}"));
                Key { time, text }
            }
        }
    }
}

/// Convert Z-axis rotation in degrees to a quaternion.
/// Returns (x, y, z, w).
fn quat_from_z(deg: f32) -> (f32, f32, f32, f32) {
    let theta = deg.to_radians();
    let half = theta * 0.5;
    (0.0, 0.0, half.sin(), half.cos())
}

/// The type of rotation following the common `time`
#[derive(Debug, PartialEq)]
pub enum RotationFormat<'a> {
    /// Quaternion-based rotation
    Quaternion { text: &'a str },
    /// Single-axis Z rotation
    DeltaZAngle { delta_z_angle: f32 },
}

/// `<time> <angle>` or `<time> <x> <y> <z> <w>`, after the first word.
///
/// `last_time`: that of the `RD` above, or [`BEFORE_FIRST`](super::motion::BEFORE_FIRST).
pub(crate) fn read_rotation<'a>(words: &mut Words<'a>, last_time: &mut f32) -> Result<RotationData<'a>, Wrong<'a>> {
    let time = read_later_time(words, last_time, Problem::Rotation)?;

    let text = words.rest();
    let first = read_up_to(words, 180.0)?;
    if words.is_at_end() {
        return Ok(RotationData { time, format: RotationFormat::DeltaZAngle { delta_z_angle: first } });
    }

    let mut quaternion = Words::new(text);
    for _part in ["x", "y", "z", "w"] {
        read_up_to(&mut quaternion, 1.0)?;
    }
    quaternion.expect_end(Problem::Rotation)?;
    Ok(RotationData { time, format: RotationFormat::Quaternion { text } })
}

/// A number from `-max` to `max`.
fn read_up_to<'a>(words: &mut Words<'a>, max: f32) -> Result<f32, Wrong<'a>> {
    words.expect_value(Problem::Rotation, |number: &f32| number.abs() <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<RotationData<'_>, Wrong<'_>> {
        read_rotation(&mut Words::new(line), &mut -0.01)
    }

    #[test]
    fn four_numbers_are_a_quaternion() {
        let format = RotationFormat::Quaternion { text: "0.0 0.0 0.0 1.0" };
        assert_eq!(read("1.5 0.0 0.0 0.0 1.0"), Ok(RotationData { time: "1.5", format }));
        assert_eq!(read("1.5 0 0 90 1"), Err(Problem::Rotation.at("90")));
        assert_eq!(read("1.5 0 0 1"), Err(Problem::Rotation.at("")));
    }

    #[test]
    fn one_number_is_an_angle() {
        let format = RotationFormat::DeltaZAngle { delta_z_angle: 90.0 };
        assert_eq!(read("2.0 90"), Ok(RotationData { time: "2.0", format }));
        assert_eq!(read("2.0 270"), Err(Problem::Rotation.at("270")));
        assert_eq!(read("3.0"), Err(Problem::Rotation.at("")));
    }
}
