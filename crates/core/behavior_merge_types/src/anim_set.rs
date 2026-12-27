//! `animationsetdatasinglefile.txt` patch types (shared by Nemesis and FNIS patch generation).

use skyrim_anim_data::{
    Str,
    anim_set::{AnimSet, SetPatch},
    patch::ListPatch,
};

/// One file of a mod.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct AnimSetPatch<'a> {
    /// The folder of the project. e.g. `DefaultMaleData~DefaultMale`
    pub target: &'a str,
    /// e.g. `/some/Nemesis_Engine/mod/slide`
    pub id: &'a str,
    /// Of the mod in the mod list. The higher wins.
    pub priority: usize,
    pub patch: PatchKind<'a>,
}

#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub enum PatchKind<'a> {
    /// `$header$/$header$.txt`: changes the list of projects.
    ProjectNames(ListPatch<Str<'a>>),

    /// `<target>/$header$.txt`: changes the list of the sets of a project.
    SetNames(ListPatch<Str<'a>>),

    /// A whole set.
    AddSet {
        /// e.g. `_MTSolo.txt`
        file_name: Str<'a>,
        set: AnimSet<'a>,
        /// Does it take the place of a set of this name? One without a mod code in its file name is a copy
        /// of the template's, if that has it.
        replaces: bool,
    },
    EditSet {
        /// e.g. `_MTSolo.txt`
        file_name: &'a str,
        patch: SetPatch<'a>,
    },
}

impl PatchKind<'_> {
    /// The name of the file, if it is about one set.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        match self {
            Self::AddSet { file_name, .. } => Some(file_name),
            Self::EditSet { file_name, .. } => Some(file_name),
            Self::ProjectNames(_) | Self::SetNames(_) => None,
        }
    }
}
