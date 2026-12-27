//! `animationsetdatasinglefile.txt` split into its anim sets, the unit of a Nemesis anim set patch.
//!
//! A Nemesis mod patches one anim set per file,
//! `animationsetdatasinglefile/DefaultMaleData~DefaultMale/_MTSolo.txt`, with the same
//! `MOD_CODE` blocks as a behavior object (so [`crate::object_patch`] works on [`AnimSet::text`]).
//!
//! # File layout
//! ```text
//! 49                                  project count
//! DefaultMaleData\DefaultMale.txt     project names (-> folder `DefaultMaleData~DefaultMale`)
//! ...
//! (per project, in order)
//! 3                                   anim set file count (absent: no sets)
//! _MTSolo.txt                         file names
//! ...
//! V3                                  an anim set, per file:
//! 0  <triggers>  0  <conditions: 3 lines each>  4  <attacks>  106  <anim infos: 3 lines each>
//! ```
//! An attack is `trigger`, `0|1`, `clip count`, clip names.

use std::{borrow::Cow, rc::Rc};

/// One anim set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimSet<'a> {
    /// Patch folder, e.g. `DefaultMaleData~DefaultMale`
    pub project: Rc<str>,
    /// e.g. `_MTSolo.txt`
    pub file: &'a str,
    /// From `V3` to its last anim info, each line ending with `\n`.
    pub text: Cow<'a, str>,
}

impl AnimSet<'_> {
    /// `project/file`, e.g. `DefaultMaleData~DefaultMale/_MTSolo.txt` (its patch path).
    pub fn id(&self) -> String {
        format!("{}/{}", self.project, self.file)
    }
}

/// Splits an `animationsetdatasinglefile.txt` (`\n` or `\r\n`).
///
/// # Errors
/// The text does not have the layout above (the line number is in the message).
pub fn anim_sets(text: &str) -> Result<Vec<AnimSet<'_>>, String> {
    let mut lines = Lines::new(text);
    let projects = lines.counted()?;

    let mut sets = Vec::new();
    for project in projects {
        // Like d-merge's anim set parser: no count line (the next line is `V3`) = no files.
        match lines.peek() {
            None => break,
            Some("V3") => continue,
            Some(_) => {}
        }
        let files = lines.counted()?;

        // `DefaultMaleData\DefaultMale.txt` -> `DefaultMaleData~DefaultMale`
        let project: Rc<str> = project.trim_end_matches(".txt").replace(['\\', '/'], "~").into();
        for file in files {
            let (start, line) = (lines.start, lines.line);
            if lines.next()? != "V3" {
                return Err(format!("{project}/{file}: line {}: expected `V3`", line.saturating_add(1)));
            }
            lines.skip_to_anim_infos()?;
            let anim_infos = lines.number()?;
            lines.skip(anim_infos.saturating_mul(3))?;

            let text = with_line_ends(&text[start..lines.start]);
            sets.push(AnimSet { project: Rc::clone(&project), file, text });
        }
    }
    Ok(sets)
}

/// `text` with every line ending with `\n`: borrowed if they do.
fn with_line_ends(text: &str) -> Cow<'_, str> {
    if text.ends_with('\n') && !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len().saturating_add(1));
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
    }
    Cow::Owned(out)
}

/// `set` (an [`AnimSet::text`]) with more animations at the end of its anim infos, which come last in
/// it: a count line, then 3 lines each. Those already there are not added twice.
///
/// The count line stays as it is, on purpose. That makes the patch one `MOD_CODE` block at the end,
/// the push real mods write; mergers count the elements themselves, and a second block on the
/// count line would be one more place for two mods to conflict.
///
/// `infos`: `[crc of the directory, crc of the file name, crc of the extension]`.
/// e.g., count `1` + `1 2 3`, adding `4 5 6`: count `1` + `1 2 3` + `4 5 6`.
///
/// # Errors
/// The set does not have the layout in the module docs.
pub fn add_anim_infos(set: &str, infos: &[[String; 3]]) -> Result<String, String> {
    let mut lines = Lines::new(set);
    lines.skip(1)?; // `V3`
    lines.skip_to_anim_infos()?;
    lines.number()?; // the count: not trusted, as earlier pushes did not change it either
    let old: Vec<&str> = set[lines.start..].lines().collect();
    let is_there = |info: &[String; 3]| old.chunks(3).any(|existing| existing.iter().eq(info));

    let mut out = with_line_ends(set).into_owned();
    for line in infos.iter().filter(|info| !is_there(info)).flatten() {
        out.push_str(line);
        out.push('\n');
    }
    Ok(out)
}

/// Line cursor with errors that tell the line number.
struct Lines<'a> {
    text: &'a str,
    /// The byte the next line starts at.
    start: usize,
    /// The 0-based number of the next line.
    line: usize,
}

impl<'a> Lines<'a> {
    const fn new(text: &'a str) -> Self {
        Self { text, start: 0, line: 0 }
    }

    fn peek(&self) -> Option<&'a str> {
        self.text[self.start..].lines().next()
    }

    fn next(&mut self) -> Result<&'a str, String> {
        let end = || format!("line {}: unexpected end", self.line.saturating_add(1));
        let whole = self.text[self.start..].split_inclusive('\n').next().ok_or_else(end)?;
        self.start = self.start.saturating_add(whole.len());
        self.line = self.line.saturating_add(1);
        Ok(whole.lines().next().unwrap_or_default())
    }

    /// The lines after a line that tells how many they are. e.g. `2`, `a.txt`, `b.txt` -> `a.txt`, `b.txt`
    fn counted(&mut self) -> Result<Vec<&'a str>, String> {
        let count = self.number()?;
        (0..count).map(|_| self.next()).collect()
    }

    /// From after the `V3` of a set to the count of its anim infos.
    fn skip_to_anim_infos(&mut self) -> Result<(), String> {
        let triggers = self.number()?;
        self.skip(triggers)?;
        let conditions = self.number()?;
        self.skip(conditions.saturating_mul(3))?;
        for _ in 0..self.number()? {
            self.skip(2)?; // trigger, 0|1
            let clips = self.number()?;
            self.skip(clips)?;
        }
        Ok(())
    }

    fn number(&mut self) -> Result<usize, String> {
        let line = self.next()?;
        line.trim().parse().map_err(|_| format!("line {}: expected a number, got `{line}`", self.line))
    }

    fn skip(&mut self, n: usize) -> Result<(), String> {
        for _ in 0..n {
            self.next()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_anim_infos_once() {
        let set = "V3\n1\ntrig\n1\nvar\n0\n1\n1\natk\n0\n1\nclip\n1\n1\n2\n3\n";
        let infos = [["4", "5", "6"].map(str::to_owned), ["1", "2", "3"].map(str::to_owned)];
        let added = add_anim_infos(set, &infos).unwrap();
        assert_eq!(added, "V3\n1\ntrig\n1\nvar\n0\n1\n1\natk\n0\n1\nclip\n1\n1\n2\n3\n4\n5\n6\n");
        // Again: what the earlier push added is seen though the count did not change.
        assert_eq!(add_anim_infos(&added, &infos).unwrap(), added);
        assert!(add_anim_infos("V3\nx\n", &infos).is_err());
    }

    #[test]
    fn splits_sets() {
        let txt =
            "2\nAData\\A.txt\nBData\\B.txt\n1\nx.txt\nV3\n1\ntrig\n1\nvar\n0\n1\n1\natk\n0\n1\nclip\n1\n1\n2\n3\n0\n";
        // the trailing `0`: project B has no sets.
        let sets = anim_sets(txt).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].id(), "AData~A/x.txt");
        assert!(sets[0].text.starts_with("V3\n1\ntrig\n") && sets[0].text.ends_with("1\n2\n3\n"));
    }
}
