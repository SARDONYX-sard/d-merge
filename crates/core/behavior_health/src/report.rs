//! What the check found.
use std::fmt;

use crate::{
    objects::{Level, ObjectProblem, ProblemKind},
    patch_mod::Place,
    used_hkx::{HkxProblem, UsedHkx},
};

/// From this share of a limit on, a check is a danger: the next mod can be the one too much.
const DANGER_PERCENT: usize = 90;

/// The most used first.
#[derive(Debug, Default)]
pub struct Report {
    /// For each graph of behaviors, by the path of its root. e.g. `actors/character/behaviors/0_master.hkx`
    pub nodes: Vec<Check>,
    /// For each character. e.g. `actors/character/characters/defaultmale.hkx`
    pub animations: Vec<Check>,
    /// For each file the merge wrote, those with problems first.
    pub objects: Vec<FileCheck>,
    /// For each project, the format of the files it uses, those with problems first.
    pub used_hkx: Vec<UsedHkx>,
    /// The files of Open Animation Replacer are in [`Self::animations`] and [`Self::used_hkx`].
    ///
    /// Not if `Data` is a glob as `MO2/mods/*`: nobody knows then which of these mods are on.
    pub has_oar: bool,
}

/// The objects of one file.
#[derive(Debug)]
pub struct FileCheck {
    /// The path under `meshes`.
    pub name: String,
    pub problems: Vec<ObjectProblem>,
}

impl FileCheck {
    /// Of its worst problem.
    #[inline]
    #[must_use]
    pub fn level(&self) -> Level {
        self.problems.iter().map(|problem| problem.kind.level()).max().unwrap_or_default()
    }
}

/// One count against its limit.
#[derive(Debug)]
pub struct Check {
    /// The path under `meshes`.
    pub name: String,
    pub count: usize,
    pub limit: usize,
    /// Behaviors that were not found, so there are more nodes than [`Self::count`].
    pub missing: Vec<Missing>,
}

/// A behavior that others refer to, but that is nowhere.
#[derive(Debug)]
pub struct Missing {
    /// The path under `meshes`, in lower case.
    pub name: String,
    /// The mods whose patches refer to it, by their labels. Empty: none was found.
    pub mods: Vec<String>,
    /// The keys of the behaviors that refer to it.
    referrers: Vec<String>,
}

impl Missing {
    pub(crate) const fn new(name: String, referrers: Vec<String>) -> Self {
        Self { name, mods: Vec::new(), referrers }
    }

    /// e.g. `jumpbehavior.hkx`
    pub(crate) fn file_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }

    pub(crate) fn referrers(&self) -> impl Iterator<Item = Place> {
        self.referrers.iter().map(|key| Place::of_key(key))
    }
}

/// e.g. `actors/character/behaviors/jumpbehavior.hkx <- Character Behaviors Enhanced (zcbe)`
impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)?;
        if !self.mods.is_empty() {
            write!(f, " <- {}", self.mods.join(", "))?;
        }
        Ok(())
    }
}

impl Check {
    #[inline]
    #[must_use]
    pub fn percent(&self) -> usize {
        self.count.saturating_mul(100).checked_div(self.limit).unwrap_or_default()
    }

    /// Is it at the limit, or close to it?
    #[inline]
    #[must_use]
    pub fn is_danger(&self) -> bool {
        self.percent() >= DANGER_PERCENT
    }
}

impl Report {
    fn checks(&self) -> impl Iterator<Item = &Check> {
        self.nodes.iter().chain(&self.animations)
    }

    #[inline]
    #[must_use]
    pub const fn total(&self) -> usize {
        let counts = self.nodes.len().saturating_add(self.animations.len());
        counts.saturating_add(self.objects.len()).saturating_add(self.used_hkx.len())
    }

    #[inline]
    #[must_use]
    pub fn dangers(&self) -> usize {
        let files = self.files_of(Level::Danger);
        let projects = self.used_hkx.iter().filter(|project| !project.problems.is_empty()).count();
        self.checks().filter(|check| check.is_danger()).count().saturating_add(files).saturating_add(projects)
    }

    #[inline]
    #[must_use]
    pub fn warnings(&self) -> usize {
        self.files_of(Level::Warning)
    }

    #[inline]
    #[must_use]
    pub fn passed(&self) -> usize {
        self.total().saturating_sub(self.dangers()).saturating_sub(self.warnings())
    }

    fn files_of(&self, level: Level) -> usize {
        self.objects.iter().filter(|file| file.level() == level).count()
    }
}

/// For the log.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (passed, warnings, dangers) = (self.passed(), self.warnings(), self.dangers());
        write!(f, "Health check: {} total, {passed} passed, {warnings} warning, {dangers} danger", self.total())?;

        let oar = if self.has_oar { "with OAR" } else { "without OAR: `Data` is a glob" };
        for (title, checks) in [("Nodes", &self.nodes), ("Animations", &self.animations)] {
            write!(f, "\n{title}")?;
            if title == "Animations" {
                write!(f, " ({oar})")?;
            }
            for check in checks {
                let state = if check.is_danger() { "DANGER" } else { "ok" };
                write!(f, "\n  {state:<6} {} / {} ({}%) {}", check.count, check.limit, check.percent(), check.name)?;
                for missing in &check.missing {
                    write!(f, "\n         not found: {missing}")?;
                }
            }
        }

        f.write_str("\nObjects")?;
        for file in &self.objects {
            let state = match file.level() {
                Level::Passed => "ok",
                Level::Warning => "WARN",
                Level::Danger => "DANGER",
            };
            write!(f, "\n  {state:<6} {}", file.name)?;
            for ObjectProblem { kind, message, mods, .. } in &file.problems {
                let effect = match kind {
                    ProblemKind::Broken => "",
                    ProblemKind::SameContent => " (harmless: they play the same)",
                    ProblemKind::OneUnused => " (a variable chooses the state: only one of them is used)",
                    ProblemKind::Mixed => " (one motion can be replaced by the other)",
                };
                write!(f, "\n         {message}{effect}")?;
                if !mods.is_empty() {
                    write!(f, " <- {}", mods.join(", "))?;
                }
            }
        }

        f.write_str("\nFormat of the hkx files")?;
        for UsedHkx { name, files, problems } in &self.used_hkx {
            write!(f, "\n  {:<6} {files} files of {name}", if problems.is_empty() { "ok" } else { "DANGER" })?;
            for HkxProblem { dir, message, files } in problems {
                write!(f, "\n         {}: {message}: {}", dir.display(), files.join(", "))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(count: usize) -> Check {
        Check { name: "a.hkx".to_owned(), count, limit: 1000, missing: Vec::new() }
    }

    fn file(problems: usize) -> FileCheck {
        FileCheck { name: "a.hkx".to_owned(), problems: (0..problems).map(|_| ObjectProblem::default()).collect() }
    }

    #[test]
    fn a_file_is_as_bad_as_its_worst_problem() {
        let file = |kinds: &[ProblemKind]| FileCheck {
            name: "a.hkx".to_owned(),
            problems: kinds.iter().map(|&kind| ObjectProblem { kind, ..Default::default() }).collect(),
        };
        let report = Report {
            objects: vec![
                file(&[ProblemKind::SameContent]),
                file(&[ProblemKind::OneUnused, ProblemKind::SameContent]),
                file(&[ProblemKind::Mixed]),
                file(&[ProblemKind::Mixed, ProblemKind::Broken]),
            ],
            ..Default::default()
        };
        assert_eq!((report.passed(), report.warnings(), report.dangers()), (1, 2, 1));
    }

    #[test]
    fn close_to_the_limit_is_a_danger() {
        let report = Report {
            nodes: vec![check(899), check(900)],
            animations: vec![check(2000)],
            objects: vec![file(0), file(2)],
            used_hkx: vec![UsedHkx::default()],
            has_oar: false,
        };
        assert_eq!((report.total(), report.passed(), report.dangers()), (6, 3, 3));
    }
}
