//! `animationdatasinglefile.txt` patch types (shared by Nemesis and FNIS patch generation).

use skyrim_anim_data::{
    Str,
    anim_data::{Clip, ClipPatch, FileOrder, Header, HeaderPatch, Motion, MotionPatch},
    patch::ListPatch,
};

/// One file of a mod.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct AnimDataPatch<'a> {
    /// The folder of the project. e.g. `FirstPerson~1`. In Pandora syntax also `FirstPerson`, which is the same.
    pub target: &'a str,
    /// The Nemesis mod ID.
    pub id: &'a str,
    /// Of the mod in the mod list. The higher wins.
    pub priority: usize,
    pub patch: PatchKind<'a>,
}

#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub enum PatchKind<'a> {
    /// Changes the list of projects.
    ProjectNames(ListPatch<Str<'a>>),

    /// The header of a project that the template does not have.
    AddHeader(Header<'a>),
    EditHeader(HeaderPatch<'a>),

    /// `$order$.txt`, the order of the files of a new project. Pandora syntax, not in Nemesis.
    Order(FileOrder<'a>),

    /// A new clip, which gets its id when it is written.
    AddClip(Clip<'a>),
    /// A whole clip with an id of its own: takes the place of the one with that id, if there is one.
    PutClip {
        /// `<name>~<clip_id>`. e.g. `Jump~42`. In Pandora syntax only `<name>`: the id is that of `clip`.
        name_clip: &'a str,
        clip: Clip<'a>,
    },
    EditClip {
        /// `<name>~<clip_id>`. e.g. `Jump~42`
        name_clip: &'a str,
        patch: ClipPatch<'a>,
    },

    /// The movement of a new clip, whose id it gets when it is written.
    AddMotion(Motion<'a>),
    /// As [`Self::PutClip`].
    PutMotion {
        clip_id: &'a str,
        motion: Motion<'a>,
    },
    EditMotion {
        clip_id: &'a str,
        patch: MotionPatch<'a>,
    },
}

impl PatchKind<'_> {
    /// The name of the file, if it is about one thing of the template.
    #[must_use]
    pub const fn file_stem(&self) -> Option<&str> {
        match self {
            Self::PutClip { name_clip, .. } | Self::EditClip { name_clip, .. } => Some(name_clip),
            Self::PutMotion { clip_id, .. } | Self::EditMotion { clip_id, .. } => Some(clip_id),
            _ => None,
        }
    }
}
