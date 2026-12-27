//! What a patch file of the two animation data templates is, told by its path, and its parser check.
//!
//! The path decides how d-merge reads the file, so the rules must stay the same as
//! `behavior_merge`'s `tasks/anim_data` and `tasks/anim_set`. An id here is the path below the template's folder:
//!
//! `animationdatasinglefile/`
//! | Id                               | Kind                 | Contents                              |
//! | -------------------------------- | -------------------- | ------------------------------------- |
//! | `$header$/$header$.txt`          | `ProjectNamesHeader` | the project list, with `MOD_CODE`     |
//! | `DefaultMale~1/$header$.txt`     | `AnimHeader`         | a project's header, with `MOD_CODE`   |
//! | `DefaultMale~1/Slide~slide$0.txt`| `AddAnim`            | a new clip; the id is assigned later  |
//! | `FirstPerson~1/Dodge~348.txt`    | `IndexedAnim`        | `MOD_CODE`: an edit; else that clip   |
//! | `pigproject/Turn.txt`            | `IndexedAnim`        | that clip. Pandora syntax: no id      |
//! | `pigproject/$order$.txt`         | `Order`              | Pandora syntax: the order of files    |
//! | `DefaultMale~1/slide$0.txt`      | `AddMotion`          | a new motion; the id is assigned later|
//! | `DefaultMale~1/50.txt`           | `IndexedMotion`      | `MOD_CODE`: an edit; else that motion |
//!
//! `animationsetdatasinglefile/`
//! | Id                                               | Kind             | Contents                  |
//! | ------------------------------------------------ | ---------------- | ------------------------- |
//! | `$header$/$header$.txt`                          | `ProjectsHeader` | the project list          |
//! | `DefaultMaleData~DefaultMale/$header$.txt`       | `SetsHeader`     | a project's set file list |
//! | `DefaultMaleData~DefaultMale/tkuc$Start.txt`     | `AddSet`         | a whole new set `Start.txt`|
//! | `DefaultMaleData~DefaultMale/_MTSolo.txt`        | `EditSet`        | a set, with `MOD_CODE`    |

use std::borrow::Cow;

use gui_shared::settings::pages::patch::behavior::ParserMode;
use skyrim_anim_data::{
    Counts,
    anim_data::{Clip, ClipPatch, Header, HeaderPatch, Motion, MotionPatch, is_clip_id},
    anim_set::{AnimSet, SetPatch},
    patch::{has_changes, parse_names},
};

use crate::editor::parser_error::ParserError;

/// The file name of the header patches, without `.txt`.
const HEADER: &str = "$header$";
/// The file name of the order of a new project, without `.txt`. Pandora syntax, not in Nemesis.
const ORDER: &str = "$order$";

/// `DefaultMale~1/Slide~slide$0.txt` -> `DefaultMale~1`, `Slide~slide$0.txt`
fn split_id(id: &str) -> (&str, &str) {
    id.rsplit_once('/').unwrap_or(("", id))
}

/// A file of `animationdatasinglefile`, see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimDataPatchFile {
    ProjectNamesHeader,
    AnimHeader,
    Order,
    AddAnim,
    IndexedAnim,
    AddMotion,
    IndexedMotion,
}

impl AnimDataPatchFile {
    /// Only the file's own name counts: the folder of nearly all of them has a `~` too.
    pub fn of(id: &str) -> Self {
        let (folder, file) = split_id(id);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        if stem.eq_ignore_ascii_case(HEADER) {
            return if folder.eq_ignore_ascii_case(HEADER) { Self::ProjectNamesHeader } else { Self::AnimHeader };
        }
        if stem.eq_ignore_ascii_case(ORDER) {
            return Self::Order;
        }
        match stem.rsplit_once('~') {
            Some((_, clip_id)) if clip_id.contains('$') => Self::AddAnim,
            None if stem.contains('$') => Self::AddMotion,
            None if is_clip_id(stem) => Self::IndexedMotion,
            _ => Self::IndexedAnim,
        }
    }

    /// Does it hold a whole clip, as opposed to its motion, a header or an edit?
    pub(super) fn is_whole_clip(self, patch: &str) -> bool {
        match self {
            Self::AddAnim => true,
            Self::IndexedAnim => !has_changes(patch),
            Self::ProjectNamesHeader | Self::AnimHeader | Self::Order | Self::AddMotion | Self::IndexedMotion => false,
        }
    }
}

/// A file `id` of `animationdatasinglefile` as Nemesis knows it: its id and its text. Only Pandora leaves
/// numbers out, or has more files: Nemesis stops at those (its error 2004). `None`: Nemesis has no such file.
///
/// | of Pandora                      | of Nemesis                             |
/// |---------------------------------|----------------------------------------|
/// | `pigproject/TurnRight.txt`      | `pigproject~1/TurnRight~56.txt`        |
/// | `pigproject/0.txt`              | `pigproject~1/0.txt`                   |
/// | `pigproject/$header$.txt`       | `pigproject~1/$header$.txt`, no number of lines |
/// | `pigproject/$order$.txt`        | none                                   |
pub(crate) fn as_nemesis<'a>(id: &'a str, patch: &'a str) -> Option<(Cow<'a, str>, &'a str)> {
    let kind = AnimDataPatchFile::of(id);
    let (folder, file) = split_id(id);

    let patch = match kind {
        AnimDataPatchFile::Order => return None,
        AnimDataPatchFile::AnimHeader => Header::without_line_count(patch),
        _ => patch,
    };
    let clip_id = match kind {
        AnimDataPatchFile::IndexedAnim if !file.contains('~') => patch.lines().nth(1).map(str::trim), // After the name.
        _ => None,
    };
    let needs_number = kind != AnimDataPatchFile::ProjectNamesHeader && !folder.contains('~');
    if clip_id.is_none() && !needs_number {
        return Some((Cow::Borrowed(id), patch));
    }

    let number = if needs_number { "~1" } else { "" };
    let id = match (clip_id, file.rsplit_once('.')) {
        (Some(clip_id), Some((stem, extension))) => format!("{folder}{number}/{stem}~{clip_id}.{extension}"),
        _ => format!("{folder}{number}/{file}"),
    };
    Some((Cow::Owned(id), patch))
}

/// A file of `animationsetdatasinglefile`, see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimSetPatchFile {
    ProjectsHeader,
    SetsHeader,
    AddSet,
    EditSet,
}

impl AnimSetPatchFile {
    pub fn of(id: &str) -> Self {
        let (folder, file) = split_id(id);
        if file.rsplit_once('.').is_some_and(|(stem, _)| stem.eq_ignore_ascii_case(HEADER)) {
            if folder.eq_ignore_ascii_case(HEADER) { Self::ProjectsHeader } else { Self::SetsHeader }
        } else if file.contains('$') {
            Self::AddSet
        } else {
            Self::EditSet
        }
    }
}

/// d-merge's parser check of one `animationdatasinglefile` patch, in `mode`. The patch editor always
/// checks in `Strict`: see `Behavior::validate`.
///
/// The mode only matters for whole clips and motions. `Lenient` takes a wrong count (`7` triggers,
/// none listed): d-merge counts them itself, so that is neither an error nor a warning here, as a
/// message about what will work anyway would only hide the real ones.
///
/// # Errors
/// What the parser rejects in the patch.
pub fn validate_anim_data(id: &str, patch: &str, mode: ParserMode) -> Result<(), ParserError> {
    let counts = match mode {
        ParserMode::Strict => Counts::Exact,
        ParserMode::Lenient => Counts::Ignored,
    };
    let is_edit = has_changes(patch);
    match AnimDataPatchFile::of(id) {
        AnimDataPatchFile::ProjectNamesHeader => parse_names(patch, 0).map(drop),
        AnimDataPatchFile::AnimHeader if is_edit => HeaderPatch::parse(patch, 0).map(drop),
        AnimDataPatchFile::AnimHeader => Header::parse(patch, counts).map(drop),
        AnimDataPatchFile::Order => return Ok(()), // Any lines: only the files next to it tell if they are right.
        AnimDataPatchFile::IndexedAnim if is_edit => ClipPatch::parse(patch, 0).map(drop),
        AnimDataPatchFile::AddAnim | AnimDataPatchFile::IndexedAnim => Clip::parse(patch, counts).map(drop),
        AnimDataPatchFile::IndexedMotion if is_edit => MotionPatch::parse(patch, 0).map(drop),
        AnimDataPatchFile::AddMotion | AnimDataPatchFile::IndexedMotion => Motion::parse(patch, counts).map(drop),
    }
    .map_err(ParserError::from)
}

/// d-merge's parser check of one `animationsetdatasinglefile` patch. These parsers have no modes.
///
/// # Errors
/// What the parser rejects in the patch.
pub fn validate_anim_set(id: &str, patch: &str) -> Result<(), ParserError> {
    match AnimSetPatchFile::of(id) {
        AnimSetPatchFile::ProjectsHeader | AnimSetPatchFile::SetsHeader => parse_names(patch, 0).map(drop),
        AnimSetPatchFile::EditSet if has_changes(patch) => SetPatch::parse(patch, 0).map(drop),
        AnimSetPatchFile::AddSet | AnimSetPatchFile::EditSet => AnimSet::parse(patch).map(drop),
    }
    .map_err(ParserError::from)
}

#[cfg(test)]
mod tests {

    #[test]
    fn files_of_pandora_become_those_of_nemesis() {
        let clip = "TurnRight\r\n56\r\n1\r\n";
        let nemesis = |id, patch| as_nemesis(id, patch).map(|(id, patch)| (id.into_owned(), patch));
        let same_text = |id: &str, patch| Some((id.to_owned(), patch));

        assert_eq!(nemesis("pig/TurnRight.txt", clip), same_text("pig~1/TurnRight~56.txt", clip));
        assert_eq!(nemesis("pig~2/TurnRight.txt", clip), same_text("pig~2/TurnRight~56.txt", clip));
        assert_eq!(nemesis("pig/0.txt", "0\n1\n"), same_text("pig~1/0.txt", "0\n1\n"));
        assert_eq!(nemesis("pig/$header$.txt", "4\n1\n1\nP.hkx\n1"), same_text("pig~1/$header$.txt", "1\n1\nP.hkx\n1"));
        assert_eq!(nemesis("pig/$order$.txt", "TurnRight.txt"), None);

        for id in ["$header$/$header$.txt", "A~1/Turn~56.txt", "A~1/Turn~m$0.txt", "A~1/m$0.txt", "A~1/$header$.txt"] {
            assert!(matches!(as_nemesis(id, "1\n2\n"), Some((Cow::Borrowed(same), "1\n2\n")) if same == id), "{id}");
        }
    }
    use std::path::{Path, PathBuf};

    use super::*;

    /// The parser reads a block on its own: its error still says the place in the patch, and why.
    #[test]
    fn a_wrong_attack_trigger_says_where_and_why() {
        let patch = "V3\n0\n0\n1\n<!-- MOD_CODE ~m~ OPEN -->\nattackStat1\n<!-- ORIGINAL -->\nattackStart1\n<!-- CLOSE -->\n0\n0\n0\n";
        let error = validate_anim_set("Project~P/_Set.txt", patch).unwrap_err();
        assert_eq!(error.at.map(|(line, _)| line), Some(5), "{error}");
        assert!(error.message.contains("attackStart"), "{error}");
    }

    fn validate_anim_data(id: &str, patch: &str) -> Result<(), ParserError> {
        super::validate_anim_data(id, patch, ParserMode::Strict)
    }

    /// Every file under `dir`, as `<project>/<file>` ids with their paths.
    fn patch_files(dir: &Path) -> Vec<(String, PathBuf)> {
        let mut files = Vec::new();
        for project in std::fs::read_dir(dir).unwrap().flatten().map(|entry| entry.path()) {
            let Ok(entries) = std::fs::read_dir(&project) else { continue };
            for file in entries.flatten().map(|entry| entry.path()).filter(|path| path.is_file()) {
                let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
                files.push((format!("{}/{}", name(&project), name(&file)), file));
            }
        }
        files
    }

    /// On all the mods in a folder (`PATCH_EDITOR_MODS`): how many patch files each check rejects.
    /// Those files fail in d-merge too, so this finds wrong kinds only as a sudden high count.
    /// Clip data is checked in `Lenient` here; [`each_anim_data_kind_uses_its_parser`] covers `Strict`.
    #[test]
    #[ignore = "needs real mods"]
    fn checks_the_patches_of_real_mods() {
        type Check = fn(&str, &str) -> Result<(), ParserError>;
        let lenient: Check = |id, patch| super::validate_anim_data(id, patch, ParserMode::Lenient);
        let strict: Check = validate_anim_data;
        let checks: [(&str, &str, Check); 3] = [
            ("animationdatasinglefile", "strict", strict),
            ("animationdatasinglefile", "lenient", lenient),
            ("animationsetdatasinglefile", "", validate_anim_set),
        ];
        let mods = std::env::var("PATCH_EDITOR_MODS").unwrap();
        for (folder, mode, check) in checks {
            let (mut total, mut rejected) = (0, 0);
            for mod_dir in std::fs::read_dir(&mods).unwrap().flatten().map(|entry| entry.path()) {
                let Ok(codes) = std::fs::read_dir(mod_dir.join("Nemesis_Engine").join("mod")) else { continue };
                for code in codes.flatten().map(|entry| entry.path().join(folder)).filter(|dir| dir.is_dir()) {
                    for (id, path) in patch_files(&code) {
                        let bytes = std::fs::read(&path).unwrap();
                        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                        total += 1;
                        if let Err(err) = check(&id, &text) {
                            rejected += 1;
                            println!("{}: {err}", path.display());
                        }
                    }
                }
            }
            println!("{folder} {mode}: {rejected} rejected of {total}");
        }
    }

    /// The table in the module docs, which are `behavior_merge`'s `path_parser` tests.
    #[test]
    fn anim_data_files_are_told_by_their_own_name() {
        assert_eq!(AnimDataPatchFile::of("$header$/$header$.txt"), AnimDataPatchFile::ProjectNamesHeader);
        assert_eq!(AnimDataPatchFile::of("DefaultMale~3/$header$.txt"), AnimDataPatchFile::AnimHeader);
        assert_eq!(AnimDataPatchFile::of("Default~1/RunForward~slide$2.txt"), AnimDataPatchFile::AddAnim);
        assert_eq!(AnimDataPatchFile::of("FirstPerson~1/TKDodgeRight~348.txt"), AnimDataPatchFile::IndexedAnim);
        assert_eq!(AnimDataPatchFile::of("Default~1/slide$10.txt"), AnimDataPatchFile::AddMotion);
        assert_eq!(AnimDataPatchFile::of("Default~1/10.txt"), AnimDataPatchFile::IndexedMotion);
        assert_eq!(AnimDataPatchFile::of("pigproject/TurnRightClip.txt"), AnimDataPatchFile::IndexedAnim);
        assert_eq!(AnimDataPatchFile::of("pigproject/$order$.txt"), AnimDataPatchFile::Order);
    }

    #[test]
    fn anim_set_files_are_told_by_their_own_name() {
        assert_eq!(AnimSetPatchFile::of("$header$/$header$.txt"), AnimSetPatchFile::ProjectsHeader);
        assert_eq!(AnimSetPatchFile::of("NemesisData~NemesisProject/$header$.txt"), AnimSetPatchFile::SetsHeader);
        assert_eq!(
            AnimSetPatchFile::of("DefaultFemaleData~DefaultFemale/tkuc$PlayerFNIS1Start.txt"),
            AnimSetPatchFile::AddSet
        );
        assert_eq!(AnimSetPatchFile::of("DefaultMaleData~DefaultMale/_MTSolo.txt"), AnimSetPatchFile::EditSet);
    }

    #[test]
    fn an_indexed_clip_is_whole_without_mod_code() {
        assert!(AnimDataPatchFile::IndexedAnim.is_whole_clip("TKDodgeRight\n348\n1\n0\n0\n0\n"));
        assert!(!AnimDataPatchFile::IndexedAnim.is_whole_clip("<!-- MOD_CODE ~m~ OPEN -->\n"));
        assert!(!AnimDataPatchFile::AddMotion.is_whole_clip("m$0\n"));
    }

    #[test]
    fn each_anim_data_kind_uses_its_parser() {
        let clip = "Idle\npara$2\n1\n0\n0\n1\nAnimObjDraw:0.03\n";
        validate_anim_data("D~1/Idle~para$2.txt", clip).unwrap();
        let indexed = "Idle\n348\n1\n0\n0\n0\n";
        validate_anim_data("D~1/Idle~348.txt", indexed).unwrap();
        let motion = "para$2\n3.5\n1\n3.5 0 0 0\n1\n3.5 0 0 0 1\n";
        validate_anim_data("D~1/para$2.txt", motion).unwrap();
        validate_anim_data("D~1/50.txt", "50\n3.5\n1\n3.5 0 0 0\n1\n3.5 0 0 0 1\n").unwrap();

        assert!(validate_anim_data("D~1/para$2.txt", "not a motion").is_err());
        assert!(validate_anim_data("D~1/50.txt", "not a motion").is_err());
        assert!(validate_anim_data("D~1/Idle~348.txt", "not a clip").is_err());
    }

    /// A real one (BFCO): 7 triggers are announced and none follow.
    #[test]
    fn only_strict_rejects_a_wrong_count() {
        let (id, clip) = ("D~1/Attack~bfco$100.txt", "Attack\nbfco$100\n1\n0\n0\n7\n");
        assert!(super::validate_anim_data(id, clip, ParserMode::Strict).is_err());
        super::validate_anim_data(id, clip, ParserMode::Lenient).unwrap();
        // What is not a clip at all is wrong in both.
        assert!(super::validate_anim_data(id, "not a clip", ParserMode::Lenient).is_err());
    }

    #[test]
    fn each_anim_set_kind_uses_its_parser() {
        validate_anim_set("D~D/x$New.txt", "V3\n0\n0\n0\n1\n1\n2\n7891816\n").unwrap();
        assert!(validate_anim_set("D~D/x$New.txt", "not a set").is_err());
        assert!(validate_anim_set("D~D/x.txt", "not a set").is_err());
    }
}
