//! `FNIS_<mod name>_List.txt` parser
//!
//! ```text
//! Version V1.0
//!
//! ' a comment
//! b -a MyWave my_wave.hkx
//! s -a MyBow1 my_bow1.hkx
//! + -a MyBow2 my_bow2.hkx
//! ```
//!
//! # How it is read
//! A list is lines, and a line is words. So each function reads the next word of a line, and says what is wrong if it is
//! missing or not as it should be. The first word of a line says what it is.
//!
//! ```text
//! lib.rs         by the first word: which of `patterns` or `line` reads on
//! ├ patterns/    more than one line, or two actors: s, fu, ch, pa, AAprefix
//! ├ line/        one line: an animation and its options, MD, RD, AnimVar, Version
//! ├ reader.rs    the lines without comments, and their words
//! └ error.rs     everything that can be wrong, and what is said then
//! ```
//!
//! A list that FNIS stops at is an error here too, but for some differences that do no harm:
//! - Types, `MD`, `RD` and `T` can be in any case. e.g. `B` for `b`
//! - Spaces can be around the commas of options, and none has to be after `Version`.
//! - There is no limit of 5 `AV`, of 2000 animations in a list, and of 10000 in all.
//! - A time of `T` needs no `.`, and its file is not compared with the `AAset` lines. e.g. `abc5_mt_idle.hkx` with only 2
//!   sets of `_mtidle`
//!
//! # Sources
//! - The syntax, and texts that say so: "FNIS for Modders_V6.2.pdf" (© Fore), of FNIS (Fores New Idles in Skyrim).
//! - What the document does not say: what `GenerateFNISforUsers.exe` and `GenerateFNISforModders.exe` of FNIS Behavior
//!   SE 7.6 (© Fore) do, and their templates.
//! - The types of [`line::anim_types`]: Pandora Behaviour Engine+ (GPL-3.0-or-later), as that file says.
pub mod error;
pub mod line;
pub mod patterns;
mod reader;

use self::{
    error::{ListError, Problem, Wrong},
    line::{
        anim_types::FNISAnimType,
        anim_var::{AnimVar, read_anim_var},
        fnis_animation::{FNISAnimation, read_animation, read_motions},
        version::{is_version, read_version},
    },
    patterns::{
        alt_anim::{AlternateAnimation, read_alternate_line},
        chair::{FNISChairAnimation, read_chair},
        furniture::{FurnitureAnimation, read_furniture},
        pair_and_kill::{FNISPairedAndKillAnimation, FNISPairedType, read_paired},
        sequenced::{SequencedAnimation, read_sequence},
    },
    reader::{Lines, Words},
};

/// The animations of FNIS list files.
/// Each variant corresponds to a specific type of animation.
#[derive(Debug, PartialEq)]
pub enum SyntaxPattern<'a> {
    /// Represents an animation object pattern.
    AnimObject(FNISAnimation<'a>),
    /// Represents a basic animation pattern.
    Basic(FNISAnimation<'a>),
    /// Represents a chair animation pattern.
    Chair(FNISChairAnimation<'a>),
    /// Represents a furniture animation pattern.
    Furniture(FurnitureAnimation<'a>),
    /// Represents an offset arm animation pattern.
    OffsetArm(FNISAnimation<'a>),
    /// Represents a paired and kill move animation pattern.
    PairAndKillMove(FNISPairedAndKillAnimation<'a>),
    /// Represents a sequenced animation pattern.
    Sequenced(SequencedAnimation<'a>),
}

/// One mod `FNIS_<mod namespace>_List.txt`
#[derive(Debug, Default, PartialEq)]
pub struct FNISList<'a> {
    /// Mod version, without the `V`. Of more than one, the last. e.g. `1.0`
    pub version: Option<&'a str>,
    /// All `AnimVar`, wherever they are. Not the variables of `-AV`: these are in the flags of each animation.
    ///
    /// Read to find errors: no patch is made of them. See [`line::anim_var`].
    pub anim_vars: Vec<AnimVar<'a>>,
    /// All `AAprefix`, each with its `AAset` and `T`
    pub alternate_animations: Vec<AlternateAnimation<'a>>,

    /// All animations, in the order of the list
    pub patterns: Vec<SyntaxPattern<'a>>,
}

/// Parse one `FNIS_*_List.txt` file.
///
/// # Errors
/// A line that is not as FNIS wants it: what is wrong, and where.
pub fn parse_fnis_list(list: &str) -> Result<FNISList<'_>, ListError> {
    read_list(Lines::new(list)).map_err(|wrong| wrong.in_list(list))
}

fn read_list<'a>(mut lines: Lines<'a>) -> Result<FNISList<'a>, Wrong<'a>> {
    let mut list = FNISList::default();

    while let Some(first_word) = lines.first_word() {
        list.patterns.push(read_pattern(first_word, &mut lines)?);
    }
    for mut line in lines.into_apart() {
        read_apart(&mut line, &mut list)?;
    }
    Ok(list)
}

/// A line about the whole list.
fn read_apart<'a>(line: &mut Words<'a>, list: &mut FNISList<'a>) -> Result<(), Wrong<'a>> {
    let first_word = line.first().unwrap_or_default();
    if is_version(first_word) {
        list.version = read_version(line);
    } else if first_word.eq_ignore_ascii_case("AnimVar") {
        line.next_word();
        list.anim_vars.push(read_anim_var(line)?);
    } else {
        read_alternate_line(line, &mut list.alternate_animations)?;
    }
    Ok(())
}

fn read_pattern<'a>(first_word: &'a str, lines: &mut Lines<'a>) -> Result<SyntaxPattern<'a>, Wrong<'a>> {
    let unknown = || Problem::UnknownLine.at(first_word);
    let Some(anim_type) = FNISAnimType::from_word(first_word) else {
        let is = |name: &str| first_word.eq_ignore_ascii_case(name);
        return Err(if is("MD") || is("RD") { Problem::MotionWithoutAnimation.at(first_word) } else { unknown() });
    };

    let pattern = match anim_type {
        FNISAnimType::Basic => read_animation(lines, |_| true)?.map(SyntaxPattern::Basic),
        FNISAnimType::AnimObject => read_animation(lines, |_| true)?.map(SyntaxPattern::AnimObject),
        // FNIS has no rule of its own for these.
        FNISAnimType::OffsetArm => read_animation(lines, |_| true)?.map(SyntaxPattern::OffsetArm),

        FNISAnimType::Sequenced | FNISAnimType::SequencedOptimized => {
            read_sequence(lines)?.map(SyntaxPattern::Sequenced)
        }
        FNISAnimType::Furniture | FNISAnimType::FurnitureOptimized => {
            read_furniture(lines)?.map(SyntaxPattern::Furniture)
        }
        FNISAnimType::Chair => read_chair(lines)?.map(SyntaxPattern::Chair),
        FNISAnimType::SequencedContinued => return Err(Problem::PlusWithoutStart.at(first_word)),

        FNISAnimType::Paired | FNISAnimType::KillMove => {
            let is_kill_move = anim_type == FNISAnimType::KillMove;
            let kind = if is_kill_move { FNISPairedType::KilMove } else { FNISPairedType::Paired };
            let mut words = lines.next_line().ok_or_else(unknown)?;
            words.next_word();
            let animation = read_paired(kind, &mut words)?;
            read_motions(lines, animation.flag_set.flags)?;
            Some(SyntaxPattern::PairAndKillMove(animation))
        }
    };
    pattern.ok_or_else(unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_has_all_kinds_of_lines() {
        let list = "' My mod\r\nVersion V1.2\r\n\r\nAnimVar MyVar BOOL 0\r\nAAprefix abc\r\nAAset _mt 1\r\n\
            b A a.hkx\r\nMD 1 0 0 0\r\no B b.hkx Obj\r\nofa C c.hkx\r\ns D d.hkx\r\n+ E e.hkx\r\n\
            fu -a F f.hkx\r\n+ G g.hkx\r\n+ -a H h.hkx\r\nch I i.hkx\r\n+ J j.hkx\r\n+ K k.hkx\r\n+ L l.hkx\r\n\
            pa -D1.0 M m.hkx\r\nkm -D1.0 N n.hkx";
        let FNISList { version, anim_vars, alternate_animations, patterns } = parse_fnis_list(list).unwrap();

        assert_eq!((version, anim_vars.len(), alternate_animations.len()), (Some("1.2"), 1, 1));
        assert!(matches!(
            patterns.as_slice(),
            [
                SyntaxPattern::Basic(_),
                SyntaxPattern::AnimObject(_),
                SyntaxPattern::OffsetArm(_),
                SyntaxPattern::Sequenced(_),
                SyntaxPattern::Furniture(_),
                SyntaxPattern::Chair(_),
                SyntaxPattern::PairAndKillMove(_),
                SyntaxPattern::PairAndKillMove(_),
            ]
        ));
        assert_eq!(parse_fnis_list("' only a comment"), Ok(FNISList::default()));
    }

    /// As in FNIS, lines about the whole list do not end a group, and motions belong to the animation before them.
    #[test]
    fn lines_about_the_list_can_be_anywhere() {
        let list = parse_fnis_list(
            "AAprefix abc\ns A a.hkx\nAnimVar X BOOL 0\nMD 1 0 0 9\nAAset _mt\n+ B b.hkx\nVersion V1.0\nT abc0_mt.hkx E 1\n\
            pa -D1.0 C c.hkx\nMD 1 0 0 0\nVersion V2.0",
        )
        .unwrap();

        let [SyntaxPattern::Sequenced(sequence), SyntaxPattern::PairAndKillMove(_)] = list.patterns.as_slice() else {
            panic!("{:?}", list.patterns);
        };
        let motions: Vec<_> = sequence.animations.iter().map(|animation| animation.motions.len()).collect();
        assert_eq!(motions, [1, 0]);
        assert_eq!((list.version, list.anim_vars.len()), (Some("2.0"), 1));
        assert!(matches!(
            list.alternate_animations.as_slice(),
            [AlternateAnimation { prefix: "abc", set, trigger }] if set.len() == 1 && trigger.len() == 1
        ));
    }

    #[test]
    fn a_missing_word_is_marked_at_the_word_before() {
        let error = parse_fnis_list("b -a MyEvent\nb B b.hkx").unwrap_err();
        assert_eq!((error.problem, error.position()), (Problem::MissingFile, "b -a MyEven".len()));
        assert_eq!(parse_fnis_list("foo").unwrap_err().position(), 0);
    }

    /// The word in `[ ]` is the place of the error: empty if a word is missing.
    #[test]
    fn an_error_says_what_is_wrong_and_where() {
        for (marked, problem) in [
            ("[foo] A a.hkx", Problem::UnknownLine),
            ("b -a [-k] A a.hkx", Problem::OptionsApart),
            ("b A [-k] a.hkx", Problem::OptionsApart),
            ("b -a,[x] A a.hkx", Problem::UnknownOption),
            ("b -[D1.0] A a.hkx", Problem::DurationOfOneActor),
            ("b [a.hkx]", Problem::MissingEvent),
            ("b A[]\nb B b.hkx", Problem::MissingFile),
            ("o A a.hkx[]\nb B b.hkx", Problem::MissingObject),
            ("b A a.hkx [Obj]", Problem::ObjectWithoutOption),
            ("b A a.hkx\n[+] B b.hkx", Problem::PlusWithoutStart),
            ("[s] A a.hkx\nb B b.hkx", Problem::ShortSequence),
            ("[fu] -a A a.hkx\n+ -a B b.hkx", Problem::ShortFurniture),
            ("[fu] A a.hkx\n+ B b.hkx\n+ -a C c.hkx", Problem::FurnitureStartLoops),
            ("fu -a A a.hkx\n+ B b.hkx\n+ [C] c.hkx", Problem::FurnitureEndLoops),
            ("[ch] A a.hkx\n+ B b.hkx\n+ C c.hkx", Problem::ChairLines),
            ("[ch] A a.hkx\n+ B b.hkx\n+ C c.hkx\n+ D d.hkx\n+ E e.hkx", Problem::ChairLines),
            ("pa [-a] A a.hkx", Problem::MissingDuration),
            ("pa -D1.0 A a.hkx [Obj]", Problem::ObjectWithoutOption),
            ("[MD] 1 0 0 0", Problem::MotionWithoutAnimation),
            ("pa -D1.0 A a.hkx\n[RD] 1 90", Problem::RotationWithoutMotion),
            ("b -md A a.hkx\n[MD] 1 0 0 0", Problem::MotionOfMotionDriven),
            ("b A a.hkx\n[RD] 1 90", Problem::RotationWithoutMotion),
            ("b A a.hkx\nMD 1 0 0 0\nRD 1 90\n[MD] 2 0 0 0", Problem::MotionAfterRotation),
            ("b A a.hkx\nMD 2 0 0 0\nMD [1] 0 0 0", Problem::TimeNotLater),
            ("[AAset] _mt 1\nAAprefix abc", Problem::AlternateWithoutPrefix),
            ("b A a.hkx\nAnimVar X BOOL [2]\nMD 1 0 0 0", Problem::AnimVar),
        ] {
            let start = marked.find('[').unwrap();
            let end = marked.find(']').unwrap() - 1;
            let list = marked.replace(['[', ']'], "");
            assert_eq!(parse_fnis_list(&list), Err(ListError { problem, range: start..end }), "{marked}");
        }
    }
}
