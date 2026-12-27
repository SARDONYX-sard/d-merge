//! Checks that the hkx files the characters use are of the game that the merge is for.
//!
//! ```text
//! 57 E0 E0 57 10 C0 C0 10  ..  08 00 00 00  08  01
//! ^ 0: hkx                     ^ 12: 8 is   ^ 16: bytes of a pointer
//!                              hk2010       4: LE, 8: SE     ^ 17: little endian
//! ```
//! An animation of LE in SE (or the other way round) is not converted by the game: the character gets stuck in a T-pose, or
//! the game crashes.
//!
//! Only what is used counts, i.e. what a character or a behavior names: a mod can have files that nothing plays.
//! Files in the archives of the game (`.bsa`) are not looked at. The merge writes its own files for the target.
use std::{
    cmp::Reverse,
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

use behavior_merge_types::OutPutTarget;
use fast_hash::{HashMap, HashSet, hash_map::Entry};
use rayon::prelude::*;

use crate::{game_path::normalize, oar};

/// The files of one project. e.g. `actors/character`
#[derive(Debug, Default)]
pub struct UsedHkx {
    /// The path under `meshes`.
    pub name: String,
    /// How many were looked at.
    pub files: usize,
    pub problems: Vec<HkxProblem>,
}

/// Files of one directory that are wrong for one reason: mostly all of a mod are.
#[derive(Debug, PartialEq, Eq)]
pub struct HkxProblem {
    pub dir: PathBuf,
    /// e.g. `32 bit (LE), but the output is SE`
    pub message: String,
    /// The names of the files.
    pub files: Vec<String>,
}

/// The files that are used, by the directory of their project, in which they are.
///
/// e.g. `meshes/actors/bear` -> `animations/idle.hkx`, `behaviors/bearbehavior.hkx`, `character assets/skeleton.hkx`
pub(crate) type UsedNames = HashMap<String, HashSet<String>>;

/// `with_oar`: the replacements of the animations in `used` are used too.
pub(crate) fn check(data_dirs: &[PathBuf], used: &UsedNames, with_oar: bool, target: OutPutTarget) -> Vec<UsedHkx> {
    let files = find(data_dirs, used, with_oar);
    let checked: Vec<_> =
        files.into_par_iter().map(|(project, path)| (project, wrong_format(&path, target), path)).collect();

    let mut projects: HashMap<&str, UsedHkx> = HashMap::default();
    for (project, wrong, path) in checked {
        let of_project = projects.entry(project).or_default();
        of_project.files = of_project.files.saturating_add(1);
        if let Some(message) = wrong {
            add_problem(&mut of_project.problems, &path, message);
        }
    }

    let mut projects: Vec<_> = projects
        .into_iter()
        .map(|(project, mut found)| {
            found.name = project.strip_prefix("meshes/").unwrap_or(project).to_owned();
            found.problems.sort_unstable_by(|a, b| a.dir.cmp(&b.dir));
            found.problems.iter_mut().for_each(|problem| problem.files.sort_unstable());
            found
        })
        .collect();
    projects
        .sort_unstable_by(|a, b| a.problems.is_empty().cmp(&b.problems.is_empty()).then_with(|| a.name.cmp(&b.name)));
    projects
}

fn add_problem(problems: &mut Vec<HkxProblem>, path: &Path, message: String) {
    let dir = path.parent().unwrap_or(path);
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match problems.iter_mut().find(|problem| problem.dir == dir && problem.message == message) {
        Some(problem) => problem.files.push(file),
        None => problems.push(HkxProblem { dir: dir.to_path_buf(), message, files: vec![file] }),
    }
}

/// The files that are there, each with its project. The same file can be in several of `data_dirs`.
fn find<'u>(data_dirs: &[PathBuf], used: &'u UsedNames, with_oar: bool) -> Vec<(&'u str, PathBuf)> {
    let tree = Tree::new(used);
    let mut found: Vec<_> =
        data_dirs.par_iter().flat_map(|data_dir| tree.files_in(data_dir.join(ROOT), ROOT.to_owned())).collect();

    if with_oar {
        found.par_extend(data_dirs.par_iter().flat_map(|data_dir| {
            used.par_iter().flat_map_iter(move |(project, names)| {
                let is_used = |key: &str| {
                    let name = key.strip_prefix(project.as_str()).and_then(|name| name.strip_prefix('/'));
                    name.and_then(oar::replaced_animation).is_some_and(|name| names.contains(&name))
                };
                let files = oar::files_of_project(data_dir, project).into_iter();
                files.filter(move |key| is_used(key)).map(move |key| (project.as_str(), data_dir.join(key)))
            })
        }));
    }
    found
}

/// All projects are in it.
const ROOT: &str = "meshes";

/// Where the used files can be. Only its directories are read: with `mods/*`, reading all animations of all mods took 3 s
/// of the 4 s of the whole check.
struct Tree<'u> {
    /// The key of each file, with its project.
    files: HashMap<String, &'u str>,
    /// The keys of all directories above the files. e.g. `meshes`, `meshes/actors`, ..
    dirs: HashSet<String>,
}

impl<'u> Tree<'u> {
    fn new(used: &'u UsedNames) -> Self {
        let (mut files, mut dirs) = (HashMap::default(), HashSet::default());
        for (project, names) in used {
            for name in names {
                let key = resolved(&format!("{project}/{name}"));
                let mut dir = key.as_str();
                while let Some((above, _)) = dir.rsplit_once('/') {
                    if !dirs.insert(above.to_owned()) {
                        break; // The ones above it are there too.
                    }
                    dir = above;
                }
                match files.entry(key) {
                    Entry::Vacant(entry) => drop(entry.insert(project.as_str())),
                    Entry::Occupied(mut entry) => {
                        if owner_rank(project, entry.key()) > owner_rank(entry.get(), entry.key()) {
                            entry.insert(project);
                        }
                    }
                }
            }
        }
        Self { files, dirs }
    }

    /// `key`: of `dir`. Reads the whole directory before those in it, as the lock of MO2 needs it: see [`jwalk_glob`].
    fn files_in(&self, dir: PathBuf, key: String) -> Vec<(&'u str, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() }; // It is not there.
        let (mut files, mut dirs) = (Vec::new(), Vec::new());
        for entry in entries.flatten() {
            let key = format!("{key}/{}", normalize(&entry.file_name().to_string_lossy()));
            if let Some(project) = self.files.get(&key) {
                files.push((*project, entry.path()));
            } else if self.dirs.contains(&key) {
                dirs.push((entry.path(), key));
            }
        }
        files.par_extend(dirs.into_par_iter().flat_map(|(dir, key)| self.files_in(dir, key)));
        files
    }
}

/// Of the projects that use a file, that of the highest rank counts it: the one that it is in, or else the first by name.
/// `used` is in another order in each run.
///
/// e.g. `meshes/actors/bear/animations/idle.hkx`, which the horse uses too: `meshes/actors/bear`
fn owner_rank<'p>(project: &'p str, key: &str) -> (usize, Reverse<&'p str>) {
    let is_in = key.strip_prefix(project).is_some_and(|name| name.starts_with('/'));
    // The longer: `actors/character/_1stperson` is in `actors/character`.
    (if is_in { project.len() } else { 0 }, Reverse(project))
}

/// Without `..`: a character can use the files of another project.
///
/// `meshes/actors/horse/../bear/animations/idle.hkx` -> `meshes/actors/bear/animations/idle.hkx`
fn resolved(key: &str) -> String {
    let mut parts = Vec::new();
    for part in key.split('/') {
        match part {
            ".." => drop(parts.pop()),
            "" | "." => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// What is wrong with the format of a file. `None`: nothing, or it cannot be read.
fn wrong_format(path: &Path, target: OutPutTarget) -> Option<String> {
    let mut header = [0; HEADER_LEN];
    let mut file = File::open(path).ok()?;
    match file.read_exact(&mut header) {
        Ok(()) => wrong_header(&header, target),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Some("not an hkx file".to_owned()),
        Err(_) => None,
    }
}

/// Up to the endian, the last byte that is looked at.
const HEADER_LEN: usize = 18;

fn wrong_header(header: &[u8; HEADER_LEN], target: OutPutTarget) -> Option<String> {
    const MAGIC: [u8; 8] = [0x57, 0xE0, 0xE0, 0x57, 0x10, 0xC0, 0xC0, 0x10];
    const HK2010: u32 = 8;
    const LITTLE_ENDIAN: u8 = 1;

    let [magic @ .., _, _, _, _, a, b, c, d, pointer_size, endian] = header;
    if *magic != MAGIC {
        return Some("not an hkx file".to_owned());
    }
    if *endian != LITTLE_ENDIAN {
        return Some("of a console (big endian)".to_owned());
    }
    let version = u32::from_le_bytes([*a, *b, *c, *d]);
    if version != HK2010 {
        return Some(format!("not of hk2010: the version is {version}, not {HK2010}"));
    }

    let (expected, name) = match target {
        OutPutTarget::SkyrimLe => (4, "LE"),
        OutPutTarget::SkyrimSe => (8, "SE"),
    };
    let actual = match pointer_size {
        size if *size == expected => return None,
        4 => "32 bit (LE)",
        8 => "64 bit (SE)",
        _ => "of an unknown pointer size",
    };
    Some(format!("{actual}, but the output is {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: u8, pointer_size: u8, endian: u8) -> Vec<u8> {
        let mut bytes = vec![0x57, 0xE0, 0xE0, 0x57, 0x10, 0xC0, 0xC0, 0x10, 0, 0, 0, 0, version, 0, 0, 0];
        bytes.extend([pointer_size, endian, 0, 1]);
        bytes
    }

    #[test]
    fn a_file_must_be_of_the_target() {
        let wrong = |bytes: Vec<u8>, target| wrong_header(bytes.first_chunk().unwrap(), target);
        let (le, se) = (OutPutTarget::SkyrimLe, OutPutTarget::SkyrimSe);

        assert_eq!([wrong(header(8, 4, 1), le), wrong(header(8, 8, 1), se)], [None, None]);
        assert_eq!(wrong(header(8, 4, 1), se).unwrap(), "32 bit (LE), but the output is SE");
        assert_eq!(wrong(header(8, 8, 1), le).unwrap(), "64 bit (SE), but the output is LE");
        assert_eq!(wrong(header(11, 8, 1), se).unwrap(), "not of hk2010: the version is 11, not 8");
        assert_eq!(wrong(header(8, 4, 0), le).unwrap(), "of a console (big endian)");
        assert_eq!(wrong(b"<?xml version=\"1.0\"?>".to_vec(), se).unwrap(), "not an hkx file");
    }

    /// The header of the writer, which is what the game reads.
    #[test]
    fn the_files_of_the_merge_are_right() {
        for (format, target) in
            [(hkx_io::Format::Win32, OutPutTarget::SkyrimLe), (hkx_io::Format::Amd64, OutPutTarget::SkyrimSe)]
        {
            let xml = br##"<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#1"><hksection name="__data__"><hkobject name="#1" class="hkRootLevelContainer"></hkobject></hksection></hkpackfile>"##;
            let path = Path::new("a.xml");
            let bytes = hkx_io::with_document(xml, path, |mut document| hkx_io::to_bytes(&mut document, format, path));
            assert_eq!(wrong_header(bytes.unwrap().unwrap().first_chunk().unwrap(), target), None);
        }
    }

    #[test]
    fn a_shared_file_counts_for_the_project_it_is_in() {
        let owner = |projects: &[&str], key: &str| {
            let name = |project: &str| format!("{}{key}", "../".repeat(project.split('/').count()));
            let used = projects.iter().map(|project| ((*project).to_owned(), HashSet::from_iter([name(project)])));
            let used = UsedNames::from_iter(used);
            Tree::new(&used).files[key].to_owned()
        };
        let (character, first_person) = ("meshes/actors/character", "meshes/actors/character/_1stperson");
        let projects = ["meshes/actors/horse", character, "meshes/actors/bear", first_person];

        // Each has a `HashMap` of its own, i.e. another order.
        for _ in 0..16 {
            assert_eq!(owner(&projects, "meshes/actors/character/animations/idle.hkx"), character);
            assert_eq!(owner(&projects, "meshes/actors/character/_1stperson/animations/idle.hkx"), first_person);
            assert_eq!(owner(&projects, "meshes/actors/cow/animations/idle.hkx"), "meshes/actors/bear");
        }
    }

    #[test]
    fn only_used_files_count_and_are_told_by_directory() {
        let dir = std::env::temp_dir().join(format!("behavior_health_used_{}", std::process::id()));
        let (animations, oar) =
            ("a/meshes/actors/bear/Animations", "a/meshes/actors/bear/animations/OpenAnimationReplacer/m/s");
        for (path, pointer_size) in [
            (format!("{animations}/Idle.hkx"), 4),
            (format!("{animations}/run.hkx"), 4),
            (format!("{animations}/unused.hkx"), 4),
            (format!("{oar}/idle.hkx"), 4),
            ("b/meshes/actors/bear/animations/idle.hkx".to_owned(), 8),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, header(8, pointer_size, 1)).unwrap();
        }
        let names =
            ["animations/idle.hkx", "../bear/animations/run.hkx", "animations/not_there.hkx"].map(str::to_owned);
        let used = UsedNames::from_iter([("meshes/actors/bear".to_owned(), HashSet::from_iter(names))]);
        let of = |with_oar| check(&[dir.join("a"), dir.join("b")], &used, with_oar, OutPutTarget::SkyrimSe);

        let (without_oar, with_oar) = (of(false), of(true));
        std::fs::remove_dir_all(&dir).unwrap();

        let [bear] = without_oar.as_slice() else { panic!("{without_oar:?}") };
        assert_eq!((bear.name.as_str(), bear.files, bear.problems.len()), ("actors/bear", 3, 1));
        assert_eq!(bear.problems[0].files, ["Idle.hkx", "run.hkx"]);
        assert_eq!((with_oar[0].files, with_oar[0].problems.len()), (4, 2));
    }
}
