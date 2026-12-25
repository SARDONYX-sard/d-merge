//! What can be wrong in a list.
use core::{fmt, ops::Range};

/// An error in a list, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListError {
    pub problem: Problem,
    /// The word that is wrong, in bytes of the list. Empty at the end of a line, if a word is missing.
    pub range: Range<usize>,
}

impl ListError {
    /// The char to mark for the user: the first of the wrong word, or the last before a missing one.
    #[must_use]
    pub const fn position(&self) -> usize {
        if self.range.start == self.range.end { self.range.start.saturating_sub(1) } else { self.range.start }
    }
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.problem.fmt(f)
    }
}

impl core::error::Error for ListError {}

/// An error while the list is read: `place` is the part of the list that is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wrong<'a> {
    pub(crate) problem: Problem,
    pub(crate) place: &'a str,
}

impl Wrong<'_> {
    /// `list`: the whole text, that the place is a part of.
    pub(crate) fn in_list(self, list: &str) -> ListError {
        let start = self.place.as_ptr().addr().saturating_sub(list.as_ptr().addr());
        ListError { problem: self.problem, range: start..start.saturating_add(self.place.len()) }
    }
}

/// Makes [`Problem`]. The text of each is written once: it is what the user reads, and the doc of the variant.
macro_rules! problems {
    ($($(#[$example:meta])* $name:ident => $message:literal,)*) => {
        /// What is wrong in a list, said to its author: what the line must have, with an example.
        ///
        /// All of these stop FNIS 7.6 too, but for a wrong value of an [`AnimVar`](Self::AnimVar).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum Problem {
            $(
                #[doc = $message]
                #[doc = ""]
                $(#[$example])*
                $name,
            )*
        }

        impl Problem {
            const fn message(self) -> &'static str {
                match self {
                    $(Self::$name => $message,)*
                }
            }
        }
    };
}

// The docs here come after the text: a line that has the error, or more about it.
problems! {
    /// Wrong: `foo MyEvent my.hkx`
    UnknownLine =>
        "FNIS knows no line that begins with this. Expected one of: b, o, s, so, fu, fuo, ch, +, ofa, pa, km, \
        MD, RD, AnimVar, AAprefix, AAset, T. A comment begins with `'`",

    // --- A line of an animation ---
    /// Wrong: `b -a,x MyEvent my.hkx`
    UnknownOption =>
        "unknown option. Expected, with a comma between them and in this case: a, h, k, o, st, md, Tn, bsa, ac, \
        ac0, ac1, `B<seconds>` (B0.5), `T<event>/<seconds>` (TJump/1.5), `AV<variable>`, `AVI<variable>`, and for pa \
        and km `D<seconds>` (D3.0)",
    /// Wrong: `b -a -k MyEvent my.hkx`
    OptionsApart =>
        "an event or a file cannot begin with `-`. All options are one word, with a comma between them. \
        e.g. `b -a,k MyEvent my.hkx`",
    /// Wrong: `b -TJump MyEvent my.hkx`
    Trigger =>
        "expected `T<event>/<seconds>`: an event to send at a time. e.g. `TJump/1.5`",
    /// Wrong: `b -AV MyEvent my.hkx`
    VariableOption =>
        "expected the name of a variable: `AV<name>` is true during the animation, `AVI<name>` is false. \
        e.g. `AVbMyVariable`",
    /// Wrong: `b -D1.0 MyEvent my.hkx`
    DurationOfOneActor =>
        "`D<seconds>` is only for `pa` and `km`: remove it",
    /// Wrong: `b my.hkx`
    MissingEvent =>
        "the event is missing. Expected `<type> [-<options>] <event> <file>`. e.g. `b -a MyEvent my.hkx`",
    /// Wrong: `b MyEvent`
    MissingFile =>
        "the animation file is missing. Expected `<type> [-<options>] <event> <file>`. e.g. `b -a MyEvent my.hkx`",
    /// Wrong: `o MyEvent my.hkx`
    MissingObject =>
        "the AnimObject is missing: type `o` and option `-o` need at least one after the file. \
        e.g. `b -o MyEvent my.hkx AnimObjectBread`",
    /// Wrong: `b MyEvent my.hkx AnimObjectSword`
    ObjectWithoutOption =>
        "only an AnimObject can follow the file, and that needs the option `-o`. \
        e.g. `b -o MyEvent my.hkx AnimObjectBread`. A name with a space cannot be used",

    // --- More than one line ---
    /// Wrong: `b MyEvent my.hkx`, `+ Next next.hkx`
    PlusWithoutStart =>
        "`+` continues a group, but none is open: it must come after a line of s, so, fu, fuo or ch, or after \
        another `+` of it",
    ShortSequence =>
        "`s` and `so` need at least 2 animations: this line, and one or more that begin with `+`",
    ShortFurniture =>
        "`fu` and `fuo` need at least 3 animations: this line, and two or more that begin with `+` (sit down, \
        do something, get up)",
    FurnitureStartLoops =>
        "the first animation of `fu` and `fuo` must have the option `-a`: it plays once. e.g. `fu -a MyEnter enter.hkx`",
    FurnitureEndLoops =>
        "the last animation of `fu` and `fuo` must have the option `-a`: it plays once. e.g. `+ -a MyExit exit.hkx`",
    ChairLines =>
        "`ch` needs exactly 4 animations: this line, and three that begin with `+` (base, variant 1, variant 2)",

    // --- `pa`, `km` ---
    MissingDuration =>
        "`pa` and `km` need the option `D<seconds>`, the length of the animation. e.g. `pa -D3.5 MyHug hug.hkx`",
    /// Wrong: `AnimObjectSword/3`
    ObjectActor =>
        "expected `<AnimObject>/1` for the first actor, or `/2` for the second. e.g. `AnimObjectSword/2`",

    // --- `MD`, `RD` ---
    /// Wrong: `MD 1.0 0 60`
    Motion =>
        "expected `MD <seconds> <x> <y> <z>`: 4 numbers, with `.` for decimals. e.g. `MD 1.5 0 60 0`",
    /// Wrong: `RD 1.0`
    Rotation =>
        "expected `RD <seconds> <degrees>` (-180 to 180), or `RD <seconds> <x> <y> <z> <w>` (a quaternion: \
        each -1 to 1). e.g. `RD 1.5 90`",
    MotionWithoutAnimation =>
        "`MD` and `RD` belong to the animation above them, but there is none",
    MotionOfMotionDriven =>
        "the animation above has the option `-md`, so it does not move the actor: remove `md`, or its `MD` and `RD`",
    MotionAfterRotation =>
        "all `MD` of an animation must come before its first `RD`",
    RotationWithoutMotion =>
        "`RD` needs an `MD` before it, also if the actor only turns. e.g. `MD 2.0 0 0 0`, with the length of \
        the animation",
    TimeNotLater =>
        "each time must be later than that of the line above. The first may be 0",

    // --- `AnimVar`, `AA..` ---
    /// Wrong: `AnimVar MyVar STRING 1`
    AnimVar =>
        "expected `AnimVar <name> BOOL <0 or 1>`, `AnimVar <name> INT32 <integer>` or `AnimVar <name> REAL <number>`",
    AlternateWithoutPrefix =>
        "`AAset` and `T` need an `AAprefix <3 letters>` before them. e.g. `AAprefix abc`",
    AlternatePrefix =>
        "expected `AAprefix` with exactly 3 letters. e.g. `AAprefix abc`",
    /// Wrong: `AAset _mtidle 11`
    AlternateSet =>
        "expected `AAset <group> <number of sets, 1 to 10>`. Without the number it is 1. e.g. `AAset _mtidle 2`",
    AlternateTrigger =>
        "expected `T <file of an alternate animation> <event> <seconds> ...`. \
        e.g. `T abc0_mt_idle.hkx MyEvent 1.5`",
}

impl Problem {
    /// It is wrong here. `place` must be a part of the list.
    pub(crate) const fn at(self, place: &str) -> Wrong<'_> {
        Wrong { problem: self, place }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}
