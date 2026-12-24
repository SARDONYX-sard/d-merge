//! `$order$.txt`: in which order the clips and movements of a new project are written.
//!
//! **Pandora syntax**: Nemesis has no such file, and stops at one.
//!
//! ```text
//! TurnRightClip.txt                   a clip, by the name of its file
//! LookLeftClip.txt
//! 0.txt                               a movement
//! 1.txt
//! ```
//! Without it they would be in the order of their file names.

use std::borrow::Cow;

use fast_hash::{HashMap, HashSet};
use serde::Serialize;
use stdx::text::{ends_with_ignore_case, lowercase};

use super::{Clip, Motion, Project};

/// The files of a project, in their order. See the module docs.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct FileOrder<'a> {
    /// Without `.txt`. e.g. `TurnRightClip`
    stems: Vec<&'a str>,
}

/// How [`FileOrder`] and the files that are there differ.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OrderDifference<'a> {
    /// In the order, but there is no such file.
    pub missing: Vec<&'a str>,
    /// A file that is not in the order.
    pub unlisted: Vec<&'a str>,
}

impl<'a> FileOrder<'a> {
    /// Reads `$order$.txt`: a file name in each line. Blank lines mean nothing.
    #[must_use]
    pub fn parse(text: &'a str) -> Self {
        Self { stems: text.lines().map(str::trim).filter(|line| !line.is_empty()).map(stem).collect() }
    }

    /// `files`: the names without `.txt`. Windows does not tell the case of these apart.
    #[must_use]
    pub fn difference(&self, files: &[&'a str]) -> OrderDifference<'a> {
        OrderDifference { missing: not_in(&self.stems, files), unlisted: not_in(files, &self.stems) }
    }

    /// Sorts what `project` has. What is not in the order stays behind the rest, as it was.
    ///
    /// The file of a clip has its name, and that of a movement its id.
    pub fn sort(&self, project: &mut Project<'_>) {
        let names = self.stems.iter().map(|stem| lowercase(stem));
        let positions: HashMap<Cow<'_, str>, usize> = names.zip(0..).collect();
        let position = |stem: &str| positions.get(&*lowercase(stem)).copied().unwrap_or(usize::MAX);

        project.clips.sort_by_cached_key(|Clip { name, .. }| position(name));
        project.motions.sort_by_cached_key(|Motion { clip_id, .. }| position(clip_id));
    }
}

/// e.g. `TurnRightClip.txt` -> `TurnRightClip`. The `.` of `ARGDance01.hkx.txt` is a part of the name.
fn stem(file: &str) -> &str {
    const EXTENSION: &str = ".txt";
    match ends_with_ignore_case(file, EXTENSION) {
        true => file.get(..file.len().saturating_sub(EXTENSION.len())).unwrap_or(file),
        false => file,
    }
}

/// Those of `names` that `others` does not have.
fn not_in<'a>(names: &[&'a str], others: &[&str]) -> Vec<&'a str> {
    let others: HashSet<Cow<'_, str>> = others.iter().map(|name| lowercase(name)).collect();
    names.iter().copied().filter(|name| !others.contains(&*lowercase(name))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_sorted_by_its_files() {
        let clip = |name: &'static str| Clip { name: name.into(), ..Clip::default() };
        let motion = |id: &'static str| Motion { clip_id: id.into(), ..Motion::default() };
        let mut project = Project {
            clips: ["A", "New", "Dance.hkx", "Walk"].map(clip).to_vec(),
            motions: ["0", "1", "10"].map(motion).to_vec(),
            ..Project::default()
        };

        FileOrder::parse("walk.txt\r\nDance.hkx.TXT\r\nA.txt\r\n\r\n10.txt\r\n1.txt\r\n0.txt\r\n").sort(&mut project);
        assert!(project.clips.iter().map(|clip| &*clip.name).eq(["Walk", "Dance.hkx", "A", "New"]));
        assert!(project.motions.iter().map(|motion| &*motion.clip_id).eq(["10", "1", "0"]));
    }

    #[test]
    fn files_and_order_can_differ() {
        let order = FileOrder::parse("Walk.txt\nRun.txt\n0.txt");
        assert_eq!(order.difference(&["0", "run", "Walk"]), OrderDifference::default());
        assert_eq!(
            order.difference(&["0", "Jump", "Walk"]),
            OrderDifference { missing: vec!["Run"], unlisted: vec!["Jump"] }
        );
    }
}
