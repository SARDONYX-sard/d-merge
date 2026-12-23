//! Why a patch could not be applied.
use array_patch::OutOfRange;

pub(crate) type Result<T, E = Reason> = core::result::Result<T, E>;

/// Why a patch could not be applied, and where.
#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
#[snafu(display("{reason}\n  in {place}"))]
pub struct PatchError {
    /// e.g. `#0010/hkbStateMachine/states/[3]`
    pub place: String,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
#[non_exhaustive]
pub enum Reason {
    #[snafu(display("the template has no such object"))]
    NoSuchObject,

    #[snafu(display(
        "the object is a `{actual}` in the template. Is the patch made for another version of this file?"
    ))]
    OtherClass { actual: &'static str },

    #[snafu(display("unknown class `{class}`"))]
    UnknownClass { class: String },

    #[snafu(display("`{class}` has no field `{field}`"))]
    NoSuchField { class: &'static str, field: String },

    #[snafu(display("element {index} is not there: the array has {len}. Did another version of this file have more?"))]
    NoSuchElement { index: usize, len: usize },

    #[snafu(display("this is not an array"))]
    NotAnArray,

    #[snafu(display("a value of another type is here"))]
    WrongType,

    #[snafu(display("expected {expected} elements, but got {actual}"))]
    WrongLength { expected: u32, actual: usize },

    #[snafu(display("{source}"), context(false))]
    OutOfRange { source: OutOfRange },
}
