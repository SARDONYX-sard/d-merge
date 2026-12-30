//! AnimVar Parser
//!
//! This module parses lines of the form:
//!
//! ```text
//! AnimVar <Name> [ BOOL | INT32 | REAL ] <numeric_value>
//! ```
//!
//! # What becomes of it
//!
//! | Who                | What it does with the line                                                              |
//! |--------------------|-----------------------------------------------------------------------------------------|
//! | FNIS for modders   | Writes the variable into the behavior of the mod itself, `FNIS_<mod>_Behavior.hkx`       |
//! | FNIS for users 7.6 | Skips the line, without a check. Neither `0_master` nor `mt_behavior` gets the variable |
//! | d-merge            | Reads it to find errors, but makes no patch of it                                       |
//!
//! `-AVMyVar` of furniture is something else: see [`flags::AnimVar`](super::flags::AnimVar).
//!
//! # Values
//! The value is checked here only: FNIS for modders writes any text into the behavior of the mod.
//!
//! - **Name**: Identifier of the variable.
//! - **BOOL**: Must be `0` or `1`. Parsed into `Value::Bool(false|true)`.
//! - **INT32**: Parsed as `i32`, stored as `Value::Int32`.
//! - **REAL**: Parsed as `f32`, stored as `Value::Real`.
//!
//! Example:
//!
//! ```text
//! AnimVar Enabled BOOL 1
//! AnimVar Counter INT32 42
//! AnimVar Speed REAL 2.5
//! ```
use crate::{
    error::{Problem, Wrong},
    reader::Words,
};

/// Value stored in AnimVar
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Bool(bool),
    Int32(i32),
    Real(f32),
}

/// Parsed AnimVar definition
#[derive(Debug, Clone, PartialEq)]
pub struct AnimVar<'a> {
    /// Variable name
    pub name: &'a str,
    /// Typed value
    pub value: Value,
}

/// `AnimVar <Name> [ BOOL | INT32 | REAL ] <numeric_value>`, after the first word.
pub(crate) fn read_anim_var<'a>(words: &mut Words<'a>) -> Result<AnimVar<'a>, Wrong<'a>> {
    let name = words.expect(Problem::AnimVar)?;
    let value = read_value(words)?;
    words.expect_end(Problem::AnimVar)?;
    Ok(AnimVar { name, value })
}

fn read_value<'a>(words: &mut Words<'a>) -> Result<Value, Wrong<'a>> {
    let kind = words.expect(Problem::AnimVar)?;
    let is = |name: &str| kind.eq_ignore_ascii_case(name);

    if is("BOOL") {
        words.expect_value(Problem::AnimVar, |bit: &u8| matches!(bit, 0 | 1)).map(|bit| Value::Bool(bit == 1))
    } else if is("INT32") {
        words.expect_value(Problem::AnimVar, |_| true).map(Value::Int32)
    } else if is("REAL") {
        words.expect_number(Problem::AnimVar).map(Value::Real)
    } else {
        Err(Problem::AnimVar.at(kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<AnimVar<'_>, &str> {
        read_anim_var(&mut Words::new(line)).map_err(|wrong| wrong.place)
    }

    #[test]
    fn each_type_has_its_values() {
        assert_eq!(read("MyFlag BOOL 0"), Ok(AnimVar { name: "MyFlag", value: Value::Bool(false) }));
        assert_eq!(read("Enabled BOOL 1"), Ok(AnimVar { name: "Enabled", value: Value::Bool(true) }));
        assert_eq!(read("Counter INT32 -42"), Ok(AnimVar { name: "Counter", value: Value::Int32(-42) }));
        assert_eq!(read("Accel   REAL   0.123   "), Ok(AnimVar { name: "Accel", value: Value::Real(0.123) }));
    }

    #[test]
    fn the_error_is_at_the_wrong_word() {
        assert_eq!(read("Something BOOL 2"), Err("2"));
        assert_eq!(read("Something BOOL 0.5"), Err("0.5"));
        assert_eq!(read("Something INT32 1.5"), Err("1.5"));
        assert_eq!(read("Foo STRING 1"), Err("STRING"));
        assert_eq!(read("Foo REAL 1 2"), Err("2"));
        assert_eq!(read("Foo REAL"), Err(""));
    }
}
