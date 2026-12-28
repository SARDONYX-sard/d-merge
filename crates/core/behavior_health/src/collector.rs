//! Takes in the files of a merge, finds the rest of the behaviors, and counts.
use std::path::{Path, PathBuf};

use behavior_merge_types::{OutPutTarget, Output};
use fast_hash::{HashMap, HashSet};
use parking_lot::Mutex;
use rayon::prelude::*;

use crate::{
    ANIMATION_LIMIT, NODE_LIMIT,
    game_path::{hkx_key, normalize, project_dir},
    hkx_file::{Character, HkxFile},
    oar, objects,
    patch_mod::{PatchMod, add_mods},
    report::{Check, FileCheck, Missing, Report},
    used_hkx::{self, UsedNames},
};

/// By [`hkx_key`]. e.g. `meshes/actors/character/behaviors/0_master.hkx`
type Files = HashMap<String, HkxFile>;

/// Where the files are that the merge did not write.
#[derive(Debug, Clone)]
pub struct Sources {
    /// The parent of `meshes`. e.g. `assets/templates`
    pub template_dir: PathBuf,
    /// The `Data` of the game, or a glob of such directories. e.g. `D:/MO2/mods/*`
    pub data_dir: String,
    /// The mods of the merge, to tell which refer to what is not there.
    pub mods: Vec<PatchMod>,
    /// The game that the merge is for.
    pub target: OutPutTarget,
}

/// Is shown the files while they are written, from several threads: see `Config::output_inspector`.
#[derive(Debug, Default)]
pub struct Collector {
    files: Mutex<Files>,
    objects: Mutex<Vec<FileCheck>>,
    oar: Mutex<HashSet<String>>,
}

impl Collector {
    pub fn inspect(&self, output: Output<'_>) {
        match output {
            Output::Hkx { path, document } => {
                let file = HkxFile::of(document);
                let key = hkx_key(path);
                let checked = FileCheck { name: shown_name(&key).to_owned(), problems: objects::problems(document) };
                self.objects.lock().push(checked);
                self.files.lock().insert(key, file);
            }
            Output::OarAnimation { path } => {
                self.oar.lock().insert(normalize(&path.to_string_lossy()));
            }
        }
    }

    /// Reads what the merge did not write, and counts. Call it after the merge, not on the thread of the UI.
    #[must_use]
    pub fn finish(&self, sources: &Sources) -> Report {
        let mut files = std::mem::take(&mut *self.files.lock());
        let generated_oar = std::mem::take(&mut *self.oar.lock());
        add_templates(&mut files, &sources.template_dir);
        let data_dirs = jwalk_glob::glob_dirs(&sources.data_dir);
        add_references(&mut files, &data_dirs);

        let characters: Vec<(&str, &Character)> = files
            .iter()
            .filter_map(|(path, file)| match file {
                HkxFile::Character(character) => Some((path.as_str(), character)),
                _ => None,
            })
            .collect();

        let has_oar = !jwalk_glob::is_glob(&sources.data_dir);
        let animations = if has_oar {
            let data_dir = Path::new(&sources.data_dir);
            let project_dirs: HashSet<&str> = characters.iter().map(|(path, _)| project_dir(path)).collect();
            let oar_files = oar_by_project(data_dir, &project_dirs, &generated_oar);
            count_animations(&characters, &oar_files)
        } else {
            count_animations(&characters, &HashMap::default())
        };
        let mut nodes = count_nodes(&characters, &files);
        let mut objects = std::mem::take(&mut *self.objects.lock());
        objects.sort_unstable_by(|a, b| {
            let is_fine = |file: &FileCheck| file.problems.is_empty();
            b.level().cmp(&a.level()).then_with(|| is_fine(a).cmp(&is_fine(b))).then_with(|| a.name.cmp(&b.name))
        });
        add_mods(&mut nodes, &mut objects, &sources.mods);
        let used_hkx = used_hkx::check(&data_dirs, &used_names(&files), has_oar, sources.target);
        Report { nodes, animations, objects, used_hkx, has_oar }
    }
}

/// Adds the files of the game that no mod changed.
fn add_templates(files: &mut Files, template_dir: &Path) {
    let read: Vec<_> = jwalk_glob::walk_files(template_dir.join("meshes"))
        .filter_map(|path| {
            let is_xml = path.extension()?.eq_ignore_ascii_case("xml");
            // As in the merge: the file of the game goes before the XML of the user.
            if is_xml && path.with_extension("hkx").is_file() {
                return None;
            }
            let key = hkx_key(path.strip_prefix(template_dir).ok()?);
            if files.contains_key(&key) {
                return None;
            }
            Some((key, read_file(&path)?))
        })
        .collect();
    files.extend(read);
}

/// `None`: it is not there, it is not hkx or XML, or its content is wrong.
fn read_file(path: &Path) -> Option<HkxFile> {
    let bytes = std::fs::read(path).ok()?;
    match hkx_io::with_document(&bytes, path, |document| HkxFile::of(&document)) {
        Ok(file) => Some(file),
        Err(hkx_io::Error::UnknownFormat { .. }) => None,
        Err(error) => {
            tracing::warn!("Not in the health check: {error}");
            None
        }
    }
}

/// Adds the behaviors that others refer to, but that are only in mods. e.g. `behaviors/FNIS_FNISFlyer_Behavior.hkx`
fn add_references(files: &mut Files, data_dirs: &[PathBuf]) {
    let mut wanted = references(files.iter());
    let mut looked_for: HashSet<String> = HashSet::default();
    loop {
        wanted.retain(|key| !files.contains_key(key) && looked_for.insert(key.clone()));
        if wanted.is_empty() {
            return;
        }

        let found: Vec<_> = wanted
            .par_iter()
            .filter_map(|key| {
                // As in the merge: the last directory wins.
                let file = data_dirs.iter().rev().map(|dir| dir.join(key)).find(|path| path.is_file())?;
                Some((key.clone(), read_file(&file)?))
            })
            .collect();
        // A behavior of a mod can refer to more of them.
        wanted = references(found.iter().map(|(key, file)| (key, file)));
        files.extend(found);
    }
}

/// The keys of the behaviors that these files refer to.
fn references<'f>(files: impl Iterator<Item = (&'f String, &'f HkxFile)>) -> HashSet<String> {
    files
        .flat_map(|(key, file)| {
            let names = match file {
                HkxFile::Behavior(behavior) => behavior.references.as_slice(),
                HkxFile::Character(character) => std::slice::from_ref(&character.behavior),
                HkxFile::Other => &[],
            };
            names.iter().map(|name| format!("{}/{name}", project_dir(key)))
        })
        .collect()
}

/// What the characters and the behaviors name.
fn used_names(files: &Files) -> UsedNames {
    let mut used = UsedNames::default();
    for (path, file) in files {
        let mut add = |names: &[String]| {
            used.entry(project_dir(path).to_owned()).or_default().extend(names.iter().cloned());
        };
        match file {
            HkxFile::Character(character) => {
                add(&character.animations);
                add(&character.skeletons);
                add(std::slice::from_ref(&character.behavior));
            }
            HkxFile::Behavior(behavior) => add(&behavior.references),
            HkxFile::Other => {}
        }
    }
    used
}

/// One check for each root: `defaultmale` and `defaultfemale` have the same graph.
fn count_nodes(characters: &[(&str, &Character)], files: &Files) -> Vec<Check> {
    let roots: HashSet<String> =
        characters.iter().map(|(path, character)| format!("{}/{}", project_dir(path), character.behavior)).collect();
    sorted(roots.into_par_iter().map(|root| count_graph(root, files)).collect())
}

/// Counts the nodes of a behavior and all that it refers to, each once.
fn count_graph(root: String, files: &Files) -> Check {
    let mut count = 0_usize;
    let mut missing = Vec::new();

    let mut seen: HashSet<String> = HashSet::default();
    let mut stack = vec![root.clone()];
    while let Some(key) = stack.pop() {
        if seen.contains(&key) {
            continue;
        }
        if let Some(HkxFile::Behavior(behavior)) = files.get(&key) {
            count = count.saturating_add(behavior.nodes);
            stack.extend(behavior.references.iter().map(|name| format!("{}/{name}", project_dir(&key))));
        } else {
            missing.push(key.clone());
        }
        seen.insert(key);
    }

    missing.sort_unstable();
    let missing = missing.into_iter().map(|key| {
        let referrers = seen.iter().filter(|referrer| refers_to(files, referrer, &key)).cloned().collect();
        Missing::new(shown_name(&key).to_owned(), referrers)
    });
    Check { name: shown_name(&root).to_owned(), count, limit: NODE_LIMIT, missing: missing.collect() }
}

fn refers_to(files: &Files, referrer: &str, key: &str) -> bool {
    let Some(HkxFile::Behavior(behavior)) = files.get(referrer) else { return false };
    let name = key.strip_prefix(project_dir(referrer)).and_then(|name| name.strip_prefix('/'));
    name.is_some_and(|name| behavior.references.iter().any(|reference| reference == name))
}

/// The animations that OAR replaces in each project, one for each file.
fn oar_by_project<'p>(
    data_dir: &Path,
    project_dirs: &HashSet<&'p str>,
    generated: &HashSet<String>,
) -> HashMap<&'p str, Vec<String>> {
    project_dirs
        .par_iter()
        .map(|&project| {
            let on_disk = oar::files_of_project(data_dir, project);
            let mut files: HashSet<&str> = on_disk.keys().map(String::as_str).collect();
            // They may be in a mod that is not on yet. If it is, the set has them once.
            files.extend(generated.iter().map(String::as_str).filter(|path| path.starts_with(project)));
            (
                project,
                files
                    .iter()
                    .filter_map(|path| oar::replaced_animation(path.strip_prefix(project)?.strip_prefix('/')?))
                    .collect(),
            )
        })
        .collect()
}

fn count_animations(characters: &[(&str, &Character)], oar_files: &HashMap<&str, Vec<String>>) -> Vec<Check> {
    let checks = characters.par_iter().map(|(path, character)| {
        let replaced = oar_files.get(project_dir(path)).map_or(0, |replaced| {
            let names: HashSet<&str> = character.animations.iter().map(String::as_str).collect();
            replaced.iter().filter(|name| names.contains(name.as_str())).count()
        });
        Check {
            name: shown_name(path).to_owned(),
            count: character.animations.len().saturating_add(replaced),
            limit: ANIMATION_LIMIT,
            missing: Vec::new(),
        }
    });
    sorted(checks.collect())
}

/// `meshes/actors/bear/..` -> `actors/bear/..`
fn shown_name(key: &str) -> &str {
    key.strip_prefix("meshes/").unwrap_or(key)
}

fn sorted(mut checks: Vec<Check>) -> Vec<Check> {
    checks.sort_unstable_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    checks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hkx_file::Behavior, patch_mod::Place};

    fn behavior(nodes: usize, references: &[&str]) -> HkxFile {
        HkxFile::Behavior(Behavior { nodes, references: references.iter().map(|&name| name.to_owned()).collect() })
    }

    fn character(animations: &[&str]) -> Character {
        Character {
            behavior: "behaviors/root.hkx".to_owned(),
            animations: animations.iter().map(|&name| name.to_owned()).collect(),
            skeletons: Vec::new(),
        }
    }

    /// `root` refers to `a` two times, and `a` back to `root`.
    #[test]
    fn a_graph_has_the_nodes_of_each_behavior_once() {
        let files: Files = [
            ("p/behaviors/root.hkx", behavior(10, &["behaviors/a.hkx", "behaviors/a.hkx", "behaviors/gone.hkx"])),
            ("p/behaviors/a.hkx", behavior(5, &["behaviors/root.hkx"])),
            ("p/behaviors/unused.hkx", behavior(100, &[])),
        ]
        .into_iter()
        .map(|(key, file)| (key.to_owned(), file))
        .collect();

        let check = count_graph("p/behaviors/root.hkx".to_owned(), &files);

        assert_eq!(check.count, 15);
        let missing: Vec<_> = check.missing.iter().map(|missing| missing.name.as_str()).collect();
        assert_eq!(missing, ["p/behaviors/gone.hkx"]);
        assert_eq!(check.missing[0].referrers().collect::<Vec<_>>(), [Place::of_key("p/behaviors/root.hkx")]);
    }

    #[test]
    fn oar_adds_a_file_only_if_the_character_has_the_animation() {
        let (male, bear) = (character(&["animations/idle.hkx", "animations/male/run.hkx"]), character(&[]));
        let characters = [("p/characters/male.hkx", &male), ("bear/characters/bear.hkx", &bear)];
        let replaced = ["animations/idle.hkx", "animations/idle.hkx", "animations/female/run.hkx"];
        let oar_files = HashMap::from_iter([("p", replaced.map(str::to_owned).to_vec())]);

        let checks = count_animations(&characters, &oar_files);

        assert_eq!(checks.iter().map(|check| check.count).collect::<Vec<_>>(), [4, 0]);
    }

    /// What the game itself has must not be told as a problem.
    #[test]
    #[ignore = "local only: needs the templates of the game"]
    fn the_objects_of_the_game_are_right() {
        let template_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../resource/assets/templates/meshes");
        let paths: Vec<_> = jwalk_glob::walk_files(template_dir).collect();
        let found: Vec<String> = paths
            .par_iter()
            .filter_map(|path| {
                let bytes = std::fs::read(path).ok()?;
                let problems = hkx_io::with_document(&bytes, path, |document| objects::problems(&document)).ok()?;
                Some(problems.into_iter().map(move |problem| format!("{}: {}", path.display(), problem.message)))
            })
            .flatten_iter()
            .collect();
        assert!(!paths.is_empty() && found.is_empty(), "{found:#?}");
    }

    /// The templates of the game, without mods. `cargo test -p behavior_health -- --ignored --nocapture`
    #[test]
    #[ignore = "local only: needs the templates of the game"]
    fn the_game_is_far_from_the_limits() {
        let template_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../resource/assets/templates").into();
        let report = Collector::default().finish(&Sources {
            template_dir,
            data_dir: String::new(),
            mods: Vec::new(),
            target: OutPutTarget::SkyrimSe,
        });

        println!("{report}");
        assert!(report.nodes.iter().all(|check| check.count > 0));
        // The game has it, but it is no template of d-merge.
        let missing: Vec<_> =
            report.nodes.iter().flat_map(|check| &check.missing).map(|missing| missing.name.as_str()).collect();
        assert_eq!(missing, ["actors/canine/behaviors/quadrupedbehavior.hkx"]);
        assert_eq!(report.dangers(), 0);
    }
}
