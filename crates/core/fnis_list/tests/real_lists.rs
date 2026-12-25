//! Lists of real mods must be read without an error.
//!
//! [`the_forms_of_real_lists_are_read`] has the forms that were found in about 200 lists. The names are replaced, as the
//! lists belong to their authors. If a list of a mod has an error that FNIS does not have, add its line there.
//!
//! To read the lists of the mods that you have:
//! ```text
//! $env:FNIS_LISTS = "D:/mods"; cargo test -p fnis_list --test real_lists -- --ignored --nocapture
//! ```
#![expect(clippy::unwrap_used, clippy::print_stdout, reason = "a test")]
use std::{
    fs,
    path::{Path, PathBuf},
};

use fnis_list::{SyntaxPattern, parse_fnis_list};
// Dependencies of the library, that a test has too.
use {bitflags as _, skyrim_anim_data as _};

/// (what is special, the kinds that it is read as: animations, then `AnimVar`, then `AA`, the list)
const FORMS: &[(&str, &[&str], &str)] = &[
    ("only a version", &[], "Version V1.0"),
    ("a version without `V`", &[], "Version 7.0"),
    ("a version with three numbers", &[], "Version V1.0.0"),
    ("no version, and only comments", &[], "' My mod\n\n'\n"),
    // --- One animation ---
    ("two spaces after the type", &["b"], "b  Event file.hkx"),
    ("a space at the end", &["b"], "b Event file.hkx "),
    ("a tab at the end", &["b"], "b -a,Tn Event file.hkx\t"),
    ("a comment at the end", &["b"], "b -md Event file.hkx         ' comment"),
    ("options in any order", &["b"], "b -ac,a,h Event file.hkx"),
    ("a blend time", &["b"], "b -B1.3 Event file.hkx"),
    ("a trigger with a sound", &["b"], "b -a,TSoundPlay.MySound/2.6,TSoundPlay.MySound/3.1 Event file.hkx"),
    ("a time from the end", &["b"], "b -a,TEvent/-0.0 Event file.hkx"),
    ("an animation of the game", &["b"], "b -a,k Event ..\\file.hkx "),
    ("an AnimObject", &["o"], "o Event file.hkx AnimObject"),
    ("two AnimObjects", &["o"], "o -h Event file.hkx AnimObject AnimObject"),
    ("`-o` for `b`", &["b"], "b -a,o,TEvent/8.3,TSoundPlay.MySound/4.7 Event file.hkx AnimObject"),
    ("offset arms", &["ofa", "ofa"], "ofa -a,k Event ..\\file.hkx \nofa -a,k,o Event ..\\file.hkx AnimObject"),
    // --- Motion ---
    (
        "times with more or less digits",
        &["b"],
        "b -a Event file.hkx\nMD 0.866667 0 0 2\nMD 3 0 60.5 -150\nRD 0.866667 0",
    ),
    ("the first time is 0", &["b"], "b -a Event file.hkx\nMD 0.0 0 0 0\nMD 1.5 0 -150 0\nRD 0.0 0\nRD 1.5 -30"),
    ("a quaternion", &["b"], "b -a Event file.hkx\nMD 3.00 0 0 0\nRD 1.25 0 0 0.70710677 0.70710677\nRD 3.00 0 0 0 1"),
    // --- More lines ---
    ("a sequence that repeats at the start", &["s"], "s Event file.hkx\n+ -a Event file.hkx"),
    ("a sequence that repeats at the end", &["s"], "s -a Event file.hkx\n+ -ac1 Event file.hkx\n+ Event file.hkx"),
    ("a capital `S`", &["s"], "S -a Event file.hkx \n+ -o Event file.hkx AnimObject\n+ -a,o Event file.hkx AnimObject"),
    (
        "each of a sequence has motions",
        &["s"],
        "s Event file.hkx\nMD 2.9333 0 0 30\nRD 2.9333 0\n+ Event file.hkx\nMD 2.9333 0 0 30\nRD 2.9333 0\n+ Event file.hkx",
    ),
    (
        "all options in a sequence",
        &["s"],
        "so -a,o,B0.5,st,TSoundPlay.MySound/0.0 Event ..\\file.hkx AnimObject AnimObject\n\
         + -o,B0.5,st,TSoundPlay.MySound/0.0 Event ..\\file.hkx AnimObject AnimObject\n\
         + -a,k,o,bsa Event ..\\file.hkx AnimObject",
    ),
    (
        "blank lines and comments in a group",
        &["s", "b"],
        "s -a Event file.hkx\n\n' next\n+ -a Event file.hkx\n\nb Event file.hkx",
    ),
    (
        "furniture, with two spaces before a file",
        &["fu", "fu"],
        "fu -a Event file.hkx \n+ -o Event  file.hkx AnimObject\n+ -a Event file.hkx\n\
         fuo -a Event file.hkx\n+ Event file.hkx\n+ -a,TEvent/2.7 Event file.hkx",
    ),
    (
        "a chair with a trigger",
        &["ch"],
        "ch -o,TSoundPlay.MySound/2.4 Event file.hkx AnimObject\n+ Event file.hkx\n+ Event file.hkx\n+ Event file.hkx",
    ),
    // --- Two actors ---
    ("a pair with a camera", &["pa"], "pa -ac,h,D25.055555 Event file.hkx"),
    (
        "a kill move with triggers of both actors",
        &["pa"],
        "km -o,D3.0,TSoundPlay.MySound/0.4,TEvent/0.4,T2_event/2.0,T2_killactor/3.0 Event file.hkx AnimObject/1",
    ),
    (
        "a `/` in the line after a pair (Enderal)",
        &["pa", "pa"],
        "pa -D14.8,ac Event file.hkx\n\nkm -D32.03,T2_killactor/28.13 Event file.hkx ",
    ),
    // --- The others ---
    ("a variable", &["b", "AnimVar"], "AnimVar MyVariable INT32 7\nb -AVMyVariable Event file.hkx"),
    (
        "alternate animations, with triggers before and after the end",
        &["b", "AA"],
        "AAprefix abc\nAAset _mt 9\nAAset _1hmeqp 5\nT abc0_mt_idle.hkx Event -0.355 Event 0.05\nb Event file.hkx",
    ),
];

const fn kind(pattern: &SyntaxPattern<'_>) -> &'static str {
    match pattern {
        SyntaxPattern::AnimObject(_) => "o",
        SyntaxPattern::Basic(_) => "b",
        SyntaxPattern::Chair(_) => "ch",
        SyntaxPattern::Furniture(_) => "fu",
        SyntaxPattern::OffsetArm(_) => "ofa",
        SyntaxPattern::PairAndKillMove(_) => "pa",
        SyntaxPattern::Sequenced(_) => "s",
    }
}

#[track_caller]
fn assert_kinds(what: &str, list: &str, expected: &[&str]) {
    let list =
        parse_fnis_list(list).unwrap_or_else(|error| panic!("{what}: {error}\nat {:?} of:\n{list}", error.range));
    let mut kinds: Vec<_> = list.patterns.iter().map(kind).collect();
    kinds.extend(list.anim_vars.iter().map(|_| "AnimVar"));
    kinds.extend(list.alternate_animations.iter().map(|_| "AA"));
    assert_eq!(kinds, expected, "{what}");
}

#[test]
fn the_forms_of_real_lists_are_read() {
    for (what, kinds, list) in FORMS {
        // Most lists are from Windows, and some have no line break at the end.
        for list in [(*list).to_owned(), format!("{list}\n"), format!("{}\r\n", list.replace('\n', "\r\n"))] {
            assert_kinds(what, &list, kinds);
        }
    }
}

/// No form takes a line of the next one.
#[test]
fn all_forms_are_read_from_one_list() {
    let forms = || FORMS.iter().filter(|(_, kinds, _)| !kinds.is_empty());
    let list: String = forms().map(|(_, _, list)| format!("{list}\r\n")).collect();
    let mut kinds: Vec<_> = forms().flat_map(|(_, kinds, _)| *kinds).copied().collect();
    kinds.sort_by_key(|kind| ["AnimVar", "AA"].iter().position(|of_list| of_list == kind)); // stable: those after the others
    assert_kinds("all", &list, &kinds);
}

/// The files `FNIS_<mod>_List.txt` in `dir`.
fn lists(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if entry.file_type().unwrap().is_dir() {
            lists(&entry.path(), found);
        } else if name.starts_with("fnis_") && name.ends_with("_list.txt") {
            found.push(entry.path());
        }
    }
}

#[test]
#[ignore = "needs mods: see the module docs"]
fn every_list_can_be_read() {
    let mut found = Vec::new();
    lists(Path::new(&std::env::var("FNIS_LISTS").unwrap()), &mut found);

    let mut errors = 0_usize;
    for path in &found {
        let text = auto_charset::decode_to_utf8(fs::read(path).unwrap()).unwrap();
        if let Err(error) = parse_fnis_list(&text) {
            errors += 1;
            let before = text.get(..error.position()).unwrap();
            let line = before.matches('\n').count();
            println!("{}:{}\n  {}\n  {error}\n", path.display(), line + 1, text.lines().nth(line).unwrap());
        }
    }
    println!("{} lists, {errors} errors", found.len());
    assert!(!found.is_empty());
    assert_eq!(errors, 0);
}
