//! Tells which mods refer to a behavior that was not found: these are what the user can turn off.
//!
//! ```text
//! Nemesis_Engine/mod/zcbe/_1stperson/0_master/#zcbe$1.txt
//!                    ^mod ^1st person ^the behavior that refers
//! <hkparam name="behaviorName">Behaviors\JumpBehavior.hkx</hkparam>
//!                                        ^ the behavior that was not found
//! ```
use std::path::{Path, PathBuf};

use fast_hash::HashSet;
use rayon::prelude::*;

use crate::{
    objects::ObjectProblem,
    report::{Check, FileCheck, Missing},
};

/// A mod of the merge.
#[derive(Debug, Clone)]
pub struct PatchMod {
    /// What the user knows it by. e.g. `Character Behaviors Enhanced (zcbe)`
    pub label: String,
    pub source: PatchSource,
}

#[derive(Debug, Clone)]
pub enum PatchSource {
    /// The directory of its patches. e.g. `D:/Data/Nemesis_Engine/mod/zcbe`
    Nemesis(PathBuf),
    /// The namespace. e.g. `FNISFlyer`, for which the merge adds `behaviors/FNIS_FNISFlyer_Behavior.hkx`
    Fnis(String),
}

/// Fills in [`Missing::mods`] and `ObjectProblem::mods`. Looks at no directory if there are none.
pub(crate) fn add_mods(checks: &mut [Check], files: &mut [FileCheck], mods: &[PatchMod]) {
    let mut missing: Vec<&mut Missing> = checks.iter_mut().flat_map(|check| &mut check.missing).collect();
    let mut problems: Vec<(Place, &mut ObjectProblem)> = files
        .iter_mut()
        .flat_map(|file| {
            let place = Place::of_key(&file.name);
            file.problems.iter_mut().map(move |problem| (place.clone(), problem))
        })
        .collect();
    let of_problems = problems.iter().map(|(place, _)| place.clone());
    let places: HashSet<Place> = missing.iter().flat_map(|missing| missing.referrers()).chain(of_problems).collect();
    if places.is_empty() {
        return;
    }

    let paths = patch_paths(mods, &places);
    problems.par_iter_mut().for_each(|(place, problem)| problem.mods = mods_to_blame(problem, place, mods, &paths));
    if !missing.is_empty() {
        add_referring_mods(&mut missing, mods, &paths);
    }
}

/// The labels of the mods wanted. Two versions of a mod have one label. e.g. `TK Dodge (tkuc) ×2`
fn labels(mods: &[PatchMod], is_wanted: impl Fn(usize, &PatchSource) -> bool) -> Vec<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for (index, PatchMod { label, source }) in mods.iter().enumerate() {
        if !is_wanted(index, source) {
            continue;
        }
        match counts.iter_mut().find(|(counted, _)| counted == label) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => counts.push((label, 1)),
        }
    }

    let label = |(label, count): (&str, usize)| if count > 1 { format!("{label} ×{count}") } else { label.to_owned() };
    counts.into_iter().map(label).collect()
}

/// The mods that a problem is from, as close as the patches tell.
///
/// Many mods change `#0340` of the game, but one adds `#tkuc$32`: if there are such objects, only they count.
fn mods_to_blame(problem: &ObjectProblem, place: &Place, mods: &[PatchMod], paths: &[PatchPath]) -> Vec<String> {
    let (added, of_game): (Vec<&str>, Vec<&str>) =
        problem.objects.iter().map(String::as_str).partition(|object| object.contains('$'));
    let objects = if added.is_empty() { of_game } else { added };

    if let Some(written) = &problem.written {
        let writes_it = |patch: &PatchPath| {
            std::fs::read(&patch.path)
                .is_ok_and(|text| text.windows(written.len()).any(|part| part == written.as_bytes()))
        };
        let found = labels(mods, |index, source| changes_one(&objects, place, (index, source), paths, writes_it));
        if !found.is_empty() {
            return found;
        }
    }
    labels(mods, |index, source| changes_one(&objects, place, (index, source), paths, |_| true))
}

/// Does the mod add or change one of the `objects` of the behavior `place`, with a patch that `is_wanted`? Its patches are named after them.
///
/// e.g. `#0106` -> `0_master/#0106.txt`
fn changes_one(
    objects: &[&str],
    place: &Place,
    (mod_index, source): (usize, &PatchSource),
    paths: &[PatchPath],
    is_wanted: impl Fn(&PatchPath) -> bool,
) -> bool {
    match source {
        PatchSource::Nemesis(_) => {
            let mut paths = paths.iter().filter(|patch| patch.mod_index == mod_index && patch.place == *place);
            paths.any(|patch| {
                let name = patch.path.file_stem().unwrap_or_default();
                objects.iter().any(|object| name.eq_ignore_ascii_case(object)) && is_wanted(patch)
            })
        }
        PatchSource::Fnis(namespace) => objects.iter().any(|object| is_fnis_object(object, namespace)),
    }
}

fn add_referring_mods(missing: &mut [&mut Missing], mods: &[PatchMod], paths: &[PatchPath]) {
    let file_names: HashSet<&str> = missing.iter().map(|missing| missing.file_name()).collect();
    let patches = read_patches(paths, &file_names);
    drop(file_names);

    missing.par_iter_mut().for_each(|missing| {
        missing.mods = labels(mods, |mod_index, source| match source {
            PatchSource::Fnis(namespace) => is_fnis_behavior(missing.file_name(), namespace),
            PatchSource::Nemesis(_) => patches.iter().any(|(patch, text)| {
                patch.mod_index == mod_index
                    && missing.referrers().any(|place| patch.place == place)
                    && names_file(text, missing.file_name())
            }),
        });
    });
}

/// Which behavior a patch is of. The same names are in the directories of the patches.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    /// In lower case. e.g. `0_master`
    behavior: String,
    is_1st_person: bool,
}

impl Place {
    const FIRST_PERSON: &str = "_1stperson";

    /// e.g. `meshes/actors/character/_1stperson/behaviors/0_master.hkx`
    pub(crate) fn of_key(key: &str) -> Self {
        let file_name = key.rsplit('/').next().unwrap_or(key);
        Self {
            behavior: file_name.strip_suffix(".hkx").unwrap_or(file_name).to_ascii_lowercase(),
            is_1st_person: key.split('/').any(|part| part.eq_ignore_ascii_case(Self::FIRST_PERSON)),
        }
    }

    /// `path`: of a patch, in the directory of its mod. e.g. `_1stperson/0_master/#zcbe$1.txt`
    fn of_patch(path: &Path) -> Option<Self> {
        let dir = path.parent()?;
        let is_1st_person = dir.iter().any(|part| part.eq_ignore_ascii_case(Self::FIRST_PERSON));
        Some(Self { behavior: dir.file_name()?.to_str()?.to_ascii_lowercase(), is_1st_person })
    }
}

/// The file of a patch.
struct PatchPath {
    mod_index: usize,
    place: Place,
    path: PathBuf,
}

/// The patches of the behaviors `places`.
fn patch_paths(mods: &[PatchMod], places: &HashSet<Place>) -> Vec<PatchPath> {
    // One directory after the other: jwalk is parallel itself.
    let mut paths = Vec::new();
    for (mod_index, patch_mod) in mods.iter().enumerate() {
        let PatchSource::Nemesis(dir) = &patch_mod.source else { continue };
        paths.par_extend(jwalk_glob::walk_files(dir).filter_map(|path| {
            let is_patch = path.extension()?.eq_ignore_ascii_case("txt");
            let place = Place::of_patch(path.strip_prefix(dir).ok()?)?;
            (is_patch && places.contains(&place)).then_some(PatchPath { mod_index, place, path })
        }));
    }
    paths
}

/// The patches that name one of `file_names`, with their texts in lower case: a few of e.g. 14,580 files with 33 MB.
fn read_patches<'p>(paths: &'p [PatchPath], file_names: &HashSet<&str>) -> Vec<(&'p PatchPath, Vec<u8>)> {
    let texts = paths.par_iter().filter_map(|patch| {
        let mut text = std::fs::read(&patch.path).ok()?;
        text.make_ascii_lowercase();
        file_names.iter().any(|name| names_file(&text, name)).then_some((patch, text))
    });
    texts.collect()
}

/// Has `text` this file name as a whole? Both in lower case.
///
/// e.g. `jumpbehavior.hkx`: `>behaviors\jumpbehavior.hkx<` -> `true`, `>behaviors\myjumpbehavior.hkx<` -> `false`
fn names_file(text: &[u8], file_name: &str) -> bool {
    let name = file_name.as_bytes();
    text.windows(name.len().saturating_add(1)).any(|window| {
        window.split_first().is_some_and(|(before, rest)| matches!(before, b'\\' | b'/' | b'>') && rest == name)
    })
}

/// e.g. `fnis_fnisflyer_behavior.hkx` of `FNISFlyer`
fn is_fnis_behavior(file_name: &str, namespace: &str) -> bool {
    let of = || file_name.strip_prefix("fnis_")?.strip_suffix("_behavior.hkx");
    of().is_some_and(|name| name.eq_ignore_ascii_case(namespace))
}

/// e.g. `#FNISFlyer$12` and `#FNIS_FNISFlyer$12` of `FNISFlyer`
fn is_fnis_object(object: &str, namespace: &str) -> bool {
    let of = || object.strip_prefix('#')?.split_once('$');
    of().is_some_and(|(code, _)| {
        code.eq_ignore_ascii_case(namespace)
            || code.strip_prefix("FNIS_").is_some_and(|code| code.eq_ignore_ascii_case(namespace))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_is_of_the_behavior_its_directory_is_named_after() {
        let first = Place::of_key("meshes/actors/character/_1stperson/behaviors/0_master.hkx");
        let third = Place::of_key("meshes/actors/character/behaviors/0_master.hkx");
        let patch = |path: &str| Place::of_patch(Path::new(path)).unwrap();

        assert_eq!(patch("_1stperson/0_master/#zcbe$1.txt"), first);
        assert_eq!(patch("0_master/#zcbe$1.txt"), third);
        assert_eq!(patch("meshes/actors/character/behaviors/0_Master/#0001.txt"), third);
        assert_ne!(first, third);
    }

    #[test]
    fn only_whole_file_names_count() {
        let has = |text: &str| names_file(text.as_bytes(), "jumpbehavior.hkx");
        assert!(has(r#"<hkparam name="behaviorname">behaviors\jumpbehavior.hkx</hkparam>"#));
        assert!(!has(r"behaviors\myjumpbehavior.hkx"));
        assert!(!has(""));
    }

    #[test]
    fn the_mod_that_adds_the_object_or_writes_the_value_is_to_blame() {
        let dir = std::env::temp_dir().join(format!("behavior_health_blame_{}", std::process::id()));
        for (path, text) in [("a/x/#0106.txt", ">3001<"), ("b/x/#0106.txt", ">1<"), ("b/x/#b$2.txt", "")] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let of = |id: &str| PatchMod { label: id.to_owned(), source: PatchSource::Nemesis(dir.join(id)) };
        let mods = [of("a"), of("b"), of("b")];
        let place = Place::of_key("x.hkx");
        let paths = patch_paths(&mods, &HashSet::from_iter([place.clone()]));
        let blame = |objects: &[&str], written: Option<&str>| {
            let objects = objects.iter().map(|&object| object.to_owned()).collect();
            let problem = ObjectProblem { objects, written: written.map(str::to_owned), ..Default::default() };
            mods_to_blame(&problem, &place, &mods, &paths)
        };

        let found = [
            blame(&["#0106"], None),
            blame(&["#0106", "#b$2"], None),
            blame(&["#0106"], Some(">3001<")),
            blame(&["#0106"], Some(">9<")),
        ];
        std::fs::remove_dir_all(&dir).unwrap();
        let all = "a,b ×2";
        assert_eq!(found.map(|mods| mods.join(",")), [all, "b ×2", "a", all]);
    }

    #[test]
    fn the_mods_that_refer_are_told() {
        let dir = std::env::temp_dir().join(format!("behavior_health_patch_mod_{}", std::process::id()));
        for (path, name) in [
            ("zcbe/0_master", "JumpBehavior"),
            ("other/0_master", "Else"),
            ("first/_1stperson/0_master", "JumpBehavior"),
        ] {
            let dir = dir.join(path);
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!(r#"<hkparam name="behaviorName">Behaviors\{name}.hkx</hkparam>"#);
            std::fs::write(dir.join("#a$1.txt"), text).unwrap();
        }
        let nemesis = |id: &str| PatchMod { label: id.to_owned(), source: PatchSource::Nemesis(dir.join(id)) };
        let fnis = PatchMod { label: "Flyer".to_owned(), source: PatchSource::Fnis("FNISFlyer".to_owned()) };
        let mods = [nemesis("zcbe"), nemesis("other"), nemesis("first"), fnis];

        let missing =
            |name: &str| Missing::new(format!("p/behaviors/{name}"), vec!["p/behaviors/0_master.hkx".to_owned()]);
        let mut checks = [Check {
            name: String::new(),
            count: 0,
            limit: 1,
            missing: vec![missing("jumpbehavior.hkx"), missing("fnis_fnisflyer_behavior.hkx"), missing("gone.hkx")],
        }];
        let problem = |objects: &[&str]| ObjectProblem {
            objects: objects.iter().map(|&object| object.to_owned()).collect(),
            ..Default::default()
        };
        let mut files = [FileCheck {
            name: "p/behaviors/0_master.hkx".to_owned(),
            problems: vec![
                problem(&["#a$1"]),
                problem(&["#FNISFlyer$3"]),
                problem(&["#a$2"]),
                problem(&["#a$2", "#0106"]),
            ],
        }];
        add_mods(&mut checks, &mut files, &mods);
        std::fs::remove_dir_all(&dir).unwrap();

        let found: Vec<_> = checks[0].missing.iter().map(|missing| missing.mods.join(",")).collect();
        assert_eq!(found, ["zcbe", "Flyer", ""]);
        let found: Vec<_> = files[0].problems.iter().map(|problem| problem.mods.join(",")).collect();
        assert_eq!(found, ["zcbe,other", "Flyer", "", ""]);
    }
}
