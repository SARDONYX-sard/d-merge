//! The events, variables and objects of other mods that an object uses, and that a merge would not find.
//!
//! ```text
//! <hkparam name="id">$eventID[SwimExit_Z]$</hkparam>     only `zcbe` adds it, which is off
//!                             ^^^^^^^^^^ Error
//! <hkparam name="enterNotifyEvents">#tudm$3</hkparam>    `tudm` is off
//!                                   ^^^^^^^ Error
//! <hkparam name="id">$variableID[iTypo]$</hkparam>       neither the behavior nor a referenced mod has it
//!                                ^^^^^ Warning
//! ```
//!
//! As the other problems, they are underlined and listed in the Problems panel, where a click goes to the line.

use core::cmp::Ordering;
use std::collections::BTreeSet;

use egui_code_editor::{Diagnostic, Severity};
use nemesis_diff::vars;

use super::{
    language::{Kind, PREFIXES},
    rename::columns_of,
};
use crate::workspace::{Behavior, STRING_DATA};

/// A name that can be used, and the code of the mod that adds it: `None` if the behavior has it.
type Row<'a> = (&'a str, Option<&'a str>);

/// Who has the events and the variables of a behavior. Read once, then asked for each use.
#[derive(Debug)]
pub struct UsedNames<'a> {
    /// The mod codes of the referenced mods that are off in the mod list. e.g. `zcbe`
    off_mods: &'a [String],
    /// `None`: the behavior has no names, e.g. a character. Sorted, see [`cmp_ignore_case`].
    events: Option<Vec<Row<'a>>>,
    variables: Option<Vec<Row<'a>>>,
}

impl<'a> UsedNames<'a> {
    #[must_use]
    pub fn new(behavior: &'a Behavior, off_mods: &'a [String]) -> Self {
        let own = behavior.object_of_class(STRING_DATA).and_then(|id| behavior.text(id));
        let rows = |kind: Kind| own.map(|own| rows(own, behavior, kind.names_field()));
        Self { off_mods, events: rows(Kind::Event), variables: rows(Kind::Variable) }
    }

    /// What `text`, an object of the behavior, uses and a merge would not find.
    #[must_use]
    pub fn diagnostics(&self, text: &str) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        for (line_no, line) in text.lines().enumerate() {
            let mut push = |part: &str, severity, message| {
                found.push(Diagnostic { line: line_no, columns: columns_of(line, part), severity, message });
            };
            for (kind, name) in names_in(line) {
                if let Some((severity, message)) = self.name_problem(kind, name) {
                    push(name, severity, message);
                }
            }
            for (pointer, code) in pointers_in(line) {
                if let Some(code) = self.off_mod(code) {
                    let message =
                        format!("`{pointer}` is an object of the mod `{code}`, which is off in the mod list.");
                    push(pointer, Severity::Error, message);
                }
            }
        }
        found
    }

    fn name_problem(&self, kind: Kind, name: &str) -> Option<(Severity, String)> {
        let what = match kind {
            Kind::Event => "event",
            Kind::Variable => "variable",
        };
        let same = self.rows_of(kind, name)?;
        if same.is_empty() {
            return Some((
                Severity::Warning,
                format!("The {what} `{name}` is not of this behavior, nor of a referenced mod."),
            ));
        }
        let mut code = None;
        for (_, of) in same {
            code = Some(self.off_mod((*of)?)?); // one that is on is enough
        }
        code.map(|code| {
            (Severity::Error, format!("The {what} `{name}` is of the mod `{code}`, which is off in the mod list."))
        })
    }

    /// Who has `name`. `None`: the behavior has no names. Empty: nobody has it.
    fn rows_of(&self, kind: Kind, name: &str) -> Option<&[Row<'a>]> {
        let rows = match kind {
            Kind::Event => &self.events,
            Kind::Variable => &self.variables,
        };
        Some(rows_of(rows.as_ref()?, name))
    }

    fn off_mod(&self, code: &str) -> Option<&'a str> {
        self.off_mods.iter().map(String::as_str).find(|off| off.eq_ignore_ascii_case(code))
    }
}

/// The codes of the mods without which the patches of `behavior` would fail: those of the objects, clips,
/// events and variables that its edits and new objects use. Other codes may be among them, e.g. its own.
///
/// A name that several mods add needs one of them only: one that is needed anyway, else the first.
///
/// e.g. `#0106 #tudm$3` and `$eventID[SwimExit_Z]$`, which `zcbe` adds -> `tudm`, `zcbe`
pub(crate) fn mods_used(behavior: &Behavior) -> BTreeSet<&str> {
    let names = UsedNames::new(behavior, &[]);
    let mut used = BTreeSet::new();
    let mut added_by_several = Vec::new();

    for (id, text) in behavior.edits.iter().chain(&behavior.added) {
        used.extend(codes_in(id).chain(codes_in(text)));
        for (kind, name) in names_in(text) {
            match names.rows_of(kind, name).unwrap_or_default() {
                [] => {}
                [(_, of)] => used.extend(*of),
                several => added_by_several.push(several),
            }
        }
    }

    for rows in added_by_several {
        let is_there = |(_, of): &Row<'_>| of.is_none_or(|code| used.contains(code));
        if !rows.iter().any(is_there) {
            used.extend(rows[0].1);
        }
    }
    used
}

/// The names in the array `field` of `own` (the names object) and of the referenced mods.
fn rows<'a>(own: &'a str, behavior: &'a Behavior, field: &str) -> Vec<Row<'a>> {
    let mut rows: Vec<Row<'a>> = vars::names(own, field).into_iter().map(|name| (name, None)).collect();
    for (id, text) in behavior.ref_names_objects() {
        // e.g. `#0083@amco`
        let code = id.rsplit_once('@').map(|(_, code)| code);
        rows.extend(vars::names(text, field).into_iter().map(|name| (name, code)));
    }
    rows.sort_unstable_by(|(a, _), (b, _)| cmp_ignore_case(a, b));
    rows
}

/// The rows of `name`, in any case: Nemesis ignores it.
fn rows_of<'r, 'a>(rows: &'r [Row<'a>], name: &str) -> &'r [Row<'a>] {
    let start = rows.partition_point(|(row, _)| cmp_ignore_case(row, name).is_lt());
    let len = rows[start..].partition_point(|(row, _)| cmp_ignore_case(row, name).is_eq());
    &rows[start..start.saturating_add(len)]
}

fn cmp_ignore_case(a: &str, b: &str) -> Ordering {
    a.bytes().map(|byte| byte.to_ascii_lowercase()).cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
}

/// e.g. `<hkparam name="id">$eventID[moveStart]$</hkparam>` -> `(Event, "moveStart")`
fn names_in(line: &str) -> impl Iterator<Item = (Kind, &str)> {
    line.match_indices('$').filter_map(|(start, _)| {
        let rest = &line[start..];
        PREFIXES.iter().find_map(|(prefix, kind)| {
            let is_prefix = rest.get(..prefix.len())?.eq_ignore_ascii_case(prefix);
            let (name, _) = rest.get(prefix.len()..)?.split_once("]$")?;
            is_prefix.then_some((*kind, name))
        })
    })
}

/// The codes in the ids of the new objects and clips of mods.
///
/// e.g. `#0106 #tudm$3` -> `tudm`; the clip `DefaultMale~1/Idle~amco$17.txt` -> `amco`
fn codes_in(text: &str) -> impl Iterator<Item = &str> {
    let before_numbers = text.match_indices('$').filter(|(at, _)| {
        let number = text.as_bytes().get(at.saturating_add(1));
        number.is_some_and(u8::is_ascii_digit)
    });
    before_numbers.filter_map(|(at, _)| {
        let is_code = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let code = &text[text[..at].trim_end_matches(is_code).len()..at];
        (!code.is_empty()).then_some(code)
    })
}

/// The new objects of mods, with the mod's code. e.g. `#0106 #tudm$3` -> `("#tudm$3", "tudm")`
fn pointers_in(line: &str) -> impl Iterator<Item = (&str, &str)> {
    line.match_indices('#').filter_map(|(start, _)| {
        let rest = &line[start..];
        let end = rest[1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$')
            .map_or(rest.len(), |at| at.saturating_add(1));
        let pointer = &rest[..end];
        let (code, _) = pointer[1..].split_once('$')?;
        Some((pointer, code))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn names_object(events: &[&str]) -> String {
        let names: String = events.iter().map(|name| format!("\t\t\t\t<hkcstring>{name}</hkcstring>\n")).collect();
        format!(
            "\t\t<hkobject name=\"#0083\" class=\"hkbBehaviorGraphStringData\" signature=\"0xc713064e\">\n\t\t\t<hkparam name=\"eventNames\" numelements=\"{}\">\n{names}\t\t\t</hkparam>\n\t\t</hkobject>\n",
            events.len()
        )
    }

    /// A behavior with the event `jump`, which references `zcbe` and `amco`: both add `Shared`, and each its own.
    fn behavior(test: &str) -> Behavior {
        let dir = std::env::temp_dir().join(format!("d_merge_used_names_{test}_{}", std::process::id()));
        let template = dir.join("x.xml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&template, format!("<hkpackfile>\n{}</hkpackfile>\n", names_object(&["jump"]))).unwrap();
        let mut behavior = Behavior::open(&template).unwrap();
        for (code, event) in [("zcbe", "SwimExit_Z"), ("amco", "Amco_Attack")] {
            let mod_dir = dir.join(code);
            let patch = behavior.patch_folders_in(&mod_dir)[0].join("#0083.txt");
            std::fs::create_dir_all(patch.parent().unwrap()).unwrap();
            std::fs::write(patch, names_object(&["jump", "Shared", event])).unwrap();
            behavior.read_ref(&mod_dir, &AtomicUsize::new(0));
        }
        std::fs::remove_dir_all(&dir).unwrap();
        behavior
    }

    fn problems(behavior: &Behavior, off_mods: &[&str], line: &str) -> Vec<(core::ops::Range<usize>, Severity)> {
        let off_mods: Vec<String> = off_mods.iter().map(|code| (*code).to_owned()).collect();
        let found = UsedNames::new(behavior, &off_mods).diagnostics(line);
        found.into_iter().map(|problem| (problem.columns, problem.severity)).collect()
    }

    #[test]
    fn an_event_of_a_mod_that_is_off_is_told_at_its_name() {
        let behavior = behavior("off");
        let line = "$eventID[swimexit_z]$";
        assert_eq!(problems(&behavior, &[], line), []);
        assert_eq!(problems(&behavior, &["amco"], line), []);
        assert_eq!(problems(&behavior, &["zcbe"], line), [(9..19, Severity::Error)]);

        let shared = "$eventID[Shared]$ $eventID[jump]$";
        assert_eq!(problems(&behavior, &["zcbe"], shared), [], "`amco` adds it too");
        assert_eq!(problems(&behavior, &["zcbe", "amco"], shared), [(9..15, Severity::Error)]);
    }

    #[test]
    fn a_name_that_nothing_has_is_warned_of() {
        let behavior = behavior("unknown");
        let line = "$eventID[jumpp]$ $variableID[iTypo]$";
        assert_eq!(problems(&behavior, &[], line), [(9..14, Severity::Warning), (29..34, Severity::Warning)]);
    }

    #[test]
    fn the_mods_used_are_those_a_merge_needs() {
        let mut behavior = behavior("needed");
        let mut used = |text: &str| -> Vec<String> {
            behavior.added.insert("#m$0".to_owned(), text.to_owned());
            mods_used(&behavior).into_iter().filter(|code| *code != "m").map(str::to_owned).collect()
        };
        assert!(used("$eventID[jump]$ 1.5 #0106 $eventID[unknown]$").is_empty());
        assert_eq!(used("$eventID[swimexit_z]$ #0106 #tudm$3"), ["tudm", "zcbe"]);
        assert_eq!(used("Idle\ntkuc$12\n1.0\n"), ["tkuc"], "a clip");

        assert_eq!(used("$eventID[Shared]$ $eventID[SwimExit_Z]$"), ["zcbe"], "has it too");
        assert_eq!(used("$eventID[Shared]$").len(), 1, "one of the two is enough");
    }

    #[test]
    fn an_object_of_a_mod_that_is_off_is_told() {
        let line = "<hkparam name=\"x\">#0106 #tudm$3 #amco$1</hkparam>";
        let expected = [(24..31, Severity::Error)];
        assert_eq!(problems(&behavior("pointer"), &["tudm"], line), expected);
    }
}
