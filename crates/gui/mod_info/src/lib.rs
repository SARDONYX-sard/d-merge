pub mod deps;
pub mod error;

use std::{fs, path::Path};

use rayon::prelude::*;

use crate::error::Error;

/// Collect both Nemesis and FNIS mods into a single vector.
///
/// # Nemesis
/// | is_vfs | glob pattern                                              | id extracted as                                                               |
/// |--------|-----------------------------------------------------------|-------------------------------------------------------------------------------|
/// | true   | `{skyrim_data_dir}/Nemesis_Engine/mod/*/info.ini`         | `<id>` from `Nemesis_Engine/mod/<id>/info.ini`                                |
/// | false  | `{skyrim_data_dir}/Nemesis_Engine/mod/*/info.ini`         | full parent path (e.g. `MO2/mod/mod_name/meshes/.../Nemesis_Engine/mod/aaaa`) |
///
/// # NemesisExt
/// | is_vfs | glob pattern                                              | id extracted as                                                               |
/// |--------|-----------------------------------------------------------|-------------------------------------------------------------------------------|
/// | true   | `{skyrim_data_dir}/Nemesis_EngineExt/mod/*/info.ini`      | `<id>` from `Nemesis_Engine/mod/<id>/info.ini`                                |
/// | false  | `{skyrim_data_dir}/Nemesis_EngineExt/mod/*/info.ini`      | full parent path (e.g. `MO2/mod/mod_name/meshes/.../Nemesis_Engine/mod/aaaa`) |
///
/// # FNIS
/// | is_vfs | glob pattern                                               | id extracted as                                                          |
/// |--------|------------------------------------------------------------|--------------------------------------------------------------------------|
/// | true   | `{skyrim_data_dir}/meshes/**/animations/*/FNIS_*_List.txt` | `<id>` from `animations/<id>`                                            |
/// | false  | `{skyrim_data_dir}/meshes/**/animations/*/FNIS_*_List.txt` | full parent path (e.g. `MO2/mod/mod_name/meshes/.../animations/FNISZoo`) |
///
/// - `is_vfs`:
///   Whether the lookup is done in the virtualized `Data` directory (true) or directly under the mods directory (false).
///
/// # Errors
/// Returns [`Error`] if glob expansion fails or files cannot be read.
///
/// # Examples
/// ```no_run
/// // VFS mode(real Skyrim Data dir)
/// let mods_vfs = mod_info::get_all("C:/Games/Skyrim Special Edition/Data", true)?;
///
/// // Manual mode(MO2-managed mods dir)
/// let mods_mo2 = mod_info::get_all("C:/Modding/MO2/mods/*", false)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[inline]
pub fn get_all(skyrim_data_dir: &str, is_vfs: bool) -> Result<Vec<ModInfo>, Error> {
    let mut mods = Vec::new();
    mods.par_extend(get_all_nemesis(skyrim_data_dir, is_vfs)?);
    mods.par_extend(get_all_nemesis_ext(skyrim_data_dir, is_vfs)?);
    mods.par_extend(get_all_fnis(skyrim_data_dir, is_vfs)?);
    Ok(mods)
}

/// Get `info.ini` and store it in a [`IndexMap`] using `<id>` as the key.
///
/// - `is_vfs` is true:
///   - glob `<skyrim data dir>/Nemesis_Engine/mods/*/info.ini`
///   - id: `Nemesis_Engine/mods/<id>/info.ini` e.g. `aaaa`
///
/// - `is_vfs` is false:
///   - glob: e.g. `<MO2 exe dir>/mods/*/Nemesis_Engine/mods/*/info.ini`
///   - id: (e.g.: `MO2/mods/mod_name/meshes/[...]/Nemesis_Engine/mods/aaaa`)
///
/// # Errors
/// If invalid glob pattern.
///
/// # Note
/// Priority and `id` cannot be obtained at this stage.
fn get_all_nemesis(skyrim_data_dir: &str, is_vfs: bool) -> Result<Vec<ModInfo>, Error> {
    let nemesis_pattern = format!("{skyrim_data_dir}/Nemesis_Engine/mod/*/info.ini");

    let mods = jwalk_glob::glob_files(&nemesis_pattern)
        .par_iter()
        .filter_map(|path| {
            let id = if is_vfs {
                extract_nemesis_id_from_path(path)?.to_string()
            } else {
                path.parent().unwrap_or(path).display().to_string()
            };
            read_mod_info(path, id)
        })
        .collect();

    Ok(mods)
}

fn get_all_nemesis_ext(skyrim_data_dir: &str, is_vfs: bool) -> Result<Vec<ModInfo>, Error> {
    let nemesis_pattern = format!("{skyrim_data_dir}/Nemesis_EngineExt/mod/*/info.ini");

    let mods = jwalk_glob::glob_files(&nemesis_pattern)
        .par_iter()
        .filter_map(|path| {
            let id = if is_vfs {
                extract_nemesis_id_from_path(path)?.to_string()
            } else {
                path.parent().unwrap_or(path).display().to_string()
            };
            let mut mod_info = read_mod_info(path, id)?;
            mod_info.mod_type = ModType::NemesisExt;

            Some(mod_info)
        })
        .collect();

    Ok(mods)
}

/// The mod codes that the mod at `dir` (its patch directory) depends on, see [`ModInfo::deps`]. Empty if it
/// has no `info.ini`.
///
/// e.g. `D:/mods/a/Nemesis_EngineExt/mod/amco` -> `bfco`
#[must_use]
pub fn read_deps(dir: &Path) -> Vec<String> {
    read_mod_info(&dir.join("info.ini"), String::new()).map(|info| info.deps).unwrap_or_default()
}

fn read_mod_info(path: &Path, id: String) -> Option<ModInfo> {
    let contents = fs::read_to_string(path).ok()?;
    let mut mod_info: ModInfo = serde_ini::from_str(&contents).ok()?;
    mod_info.id = id;
    Some(mod_info)
}

/// Get `<id>` from `Nemesis_Engine/mods/<id>/info.ini`
fn extract_nemesis_id_from_path(path: &Path) -> Option<&str> {
    path.parent().and_then(Path::file_name).and_then(|os_str| os_str.to_str())
}

/// FNIS: `<skyrim_data_dir>/meshes/actors/character/animations/*/FNIS_*_List.txt`
///
/// One mod of each namespace that a `Data` directory has, however many creatures it has lists of.
///
/// ```text
/// mods/FNIS Zoo/meshes/actors/bear/animations/FNISZoo/FNIS_FNISZoo_bear_List.txt      one mod: the id is the directory
/// mods/FNIS Zoo/meshes/actors/canine/animations/FNISZoo/FNIS_FNISZoo_wolf_List.txt    of the first list
/// ```
///
/// # Errors
/// If invalid glob pattern.
fn get_all_fnis(skyrim_data_dir: &str, is_vfs: bool) -> Result<Vec<ModInfo>, Error> {
    // TkDodgeSE lacks FNIS_*_List.txt and consists solely of animations, making acquisition difficult.
    // It would be easier to distribute the FNIS patch separately as a Nemesis patch.
    let lists = jwalk_glob::glob_files(&format!("{skyrim_data_dir}/meshes/**/animations/*/FNIS_*_List.txt"));
    // e.g. `D:/MO2/mods/*`: only then does the name of a `Data` directory tell the mod.
    let is_mods_dir = jwalk_glob::is_glob(skyrim_data_dir);

    let mut seen = fast_hash::HashSet::<_>::default();
    let mut mods: Vec<_> = lists
        .iter()
        .filter_map(|path| {
            let namespace_dir = path.parent()?;
            let namespace = namespace_dir.file_name()?;
            let data_dir = if is_vfs { None } else { stdx::path::dir_with(namespace_dir, "meshes") };
            if !seen.insert((data_dir, namespace)) {
                return None;
            }

            let id = if is_vfs { Path::new(namespace) } else { namespace_dir };
            let name = data_dir.filter(|_| is_mods_dir).and_then(Path::file_name).unwrap_or(namespace);
            Some(ModInfo {
                id: id.display().to_string(),
                name: name.display().to_string(),
                mod_type: ModType::Fnis,
                ..Default::default()
            })
        })
        .collect();
    mods.par_sort_unstable_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));

    Ok(mods)
}

/// # Note
/// - Intended `Nemesis_Engine/mods/<id>/info.ini`
/// - `priority`: As with MO2, lower numbers indicate lower priority, higher numbers indicate higher priority.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ModInfo {
    /// Mod-specific dir name.
    /// - Nemesis/FNIS(vfs): e.g. `aaaa`
    /// - Nemesis(manual): e.g. `<skyrim data dir>/Nemesis_Engine/mod/aaaa`
    /// - FNIS(manual): e.g. `<skyrim data dir>/meshes/actors/character/animations/aaaa`
    #[serde(default, deserialize_with = "deserialize_remove_null")]
    pub id: String,

    /// Mod name
    #[serde(default, deserialize_with = "deserialize_remove_null")]
    pub name: String,

    /// Mod author
    #[serde(default, deserialize_with = "deserialize_remove_null")]
    pub author: String,

    /// Mod download link
    #[serde(default, deserialize_with = "deserialize_site")]
    pub site: String,

    /// TODO: Unknown
    #[serde(default, deserialize_with = "deserialize_remove_null")]
    pub auto: String,

    /// The mod's version now. `Nemesis_EngineExt` only: Nemesis' own mods have none, and so are empty.
    ///
    /// e.g. `version=1.2.0`
    #[serde(default, deserialize_with = "deserialize_remove_null")]
    pub version: String,

    /// The mod codes this mod depends on. `Nemesis_EngineExt` only, as [`Self::version`]. The
    /// versions of them it works with are left out: see [`deps`].
    ///
    /// e.g. `deps=amco>=1.2.0, bfco` -> `amco`, `bfco`
    #[serde(default, deserialize_with = "deserialize_mod_codes")]
    pub deps: Vec<String>,

    /// Mod type. Nemesis, FNIS
    #[serde(default)]
    pub mod_type: ModType,
}

// NOTE: Order follows the sequence in which the tools were created. The first one created was FNIS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModType {
    /// GUI developers must add the following to the paths array in `behavior_merge::behavior_gen`.
    /// - `<skyrim data dir>/meshes/actors/character/animations/aaaa`
    Fnis,
    /// GUI developers must add the following to the paths array in `behavior_merge::behavior_gen`.
    /// - `<skyrim data dir>/Nemesis_Engine/mod/aaaa`
    #[default]
    Nemesis,

    /// GUI developers must add the following to the paths array in `behavior_merge::behavior_gen`.
    /// - `<skyrim data dir>/Nemesis_EngineExt/mod/aaaa`
    ///
    /// A patch for the exact path from meshes (note that the file extension is .bin, not .hkx)
    /// - e.g., `Nemesis_EngineExt/mod/aaaa/meshes/actors/troll/characters/troll.bin/#0029.txt`
    NemesisExt,
}

impl ModType {
    /// Get the `&static str` corresponding to `ModType`
    ///
    /// # Examples
    ///
    /// ```rust
    /// assert_eq!(mod_info::ModType::Nemesis.as_str(), "Nemesis");
    /// assert_eq!(mod_info::ModType::Fnis.as_str(), "FNIS");
    /// ```
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Nemesis => "Nemesis",
            Self::NemesisExt => "NemesisExt",
            Self::Fnis => "FNIS",
        }
    }

    /// Get the lower `&static str` corresponding to `ModType`
    ///
    /// # Examples
    ///
    /// ```rust
    /// assert_eq!(mod_info::ModType::Nemesis.as_lower_str(), "nemesis");
    /// assert_eq!(mod_info::ModType::Fnis.as_lower_str(), "fnis");
    /// ```
    #[inline]
    pub const fn as_lower_str(&self) -> &'static str {
        match self {
            Self::Nemesis => "nemesis",
            Self::NemesisExt => "nemesisext",
            Self::Fnis => "fnis",
        }
    }
}

/// Remove `null` string
fn deserialize_remove_null<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(deserializer)?;
    Ok(if s.eq_ignore_ascii_case("null") {
        String::new() // 0 alloc
    } else {
        s.to_string()
    })
}

/// `amco, bfco` -> `amco`, `bfco`. `null`, or nothing: none.
fn deserialize_mod_codes<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(deserializer)?;
    if s.eq_ignore_ascii_case("null") {
        return Ok(Vec::new());
    }
    Ok(deps::entries(&s).map(|dep| dep.code.to_owned()).collect())
}

/// Remove "null" and prepend "https://" if starts with "www."
fn deserialize_site<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(deserializer)?;
    if s.eq_ignore_ascii_case("null") || s.trim().is_empty() {
        Ok(String::new())
    } else if s.starts_with("www.") {
        Ok(format!("https://{s}"))
    } else {
        Ok(s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use pretty_assertions::assert_eq;

    use super::*;

    /// `mods/*` with a mod of each kind. The first two have the same code, as two versions of a mod do.
    #[test]
    fn mods_of_all_kinds_are_found() {
        const FILES: [(&str, &str); 5] = [
            ("A/Nemesis_Engine/mod/amco/info.ini", "name=Combo\nauthor=b\nsite=www.a.com\nauto=null\n"),
            ("B/Nemesis_Engine/mod/amco/info.ini", "name=Combo 2\nauthor=null\n"),
            ("B/Nemesis_Engine/mod/none/#0001.txt", ""), // It has no `info.ini`.
            ("C/Nemesis_EngineExt/mod/ext/info.ini", "name=Ext\ndeps=amco\n"),
            ("D/meshes/actors/bear/animations/Zoo/FNIS_Zoo_bear_List.txt", ""),
        ];
        let root = std::env::temp_dir().join(format!("mod_info_all_{}", std::process::id()));
        for (file, text) in FILES {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        let mut manual = get_all(&format!("{}/*", root.display()), false).unwrap();
        let vfs = get_all(&root.join("C").display().to_string(), true).unwrap();
        fs::remove_dir_all(&root).unwrap();

        manual.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let found: Vec<_> = manual
            .iter()
            .map(|info| (info.name.as_str(), info.mod_type, Path::new(&info.id).strip_prefix(&root).unwrap()))
            .collect();
        let expected = [
            ("Combo", ModType::Nemesis, Path::new("A/Nemesis_Engine/mod/amco")),
            ("Combo 2", ModType::Nemesis, Path::new("B/Nemesis_Engine/mod/amco")),
            ("Ext", ModType::NemesisExt, Path::new("C/Nemesis_EngineExt/mod/ext")),
            ("D", ModType::Fnis, Path::new("D/meshes/actors/bear/animations/Zoo")),
        ];
        assert_eq!(found, expected);
        assert_eq!((manual[0].author.as_str(), manual[0].site.as_str()), ("b", "https://www.a.com"));
        assert_eq!((manual[1].author.as_str(), manual[2].deps.as_slice()), ("", ["amco".to_owned()].as_slice()));
        assert_eq!(vfs.iter().map(|info| info.id.as_str()).collect::<Vec<_>>(), ["ext"]);
    }

    #[test]
    fn a_fnis_mod_is_one_namespace_of_one_data_directory() {
        const LISTS: [&str; 4] = [
            "A/meshes/actors/bear/animations/Zoo/FNIS_Zoo_bear_List.txt",
            "A/meshes/actors/canine/animations/Zoo/FNIS_Zoo_wolf_List.txt",
            "B/meshes/actors/bear/animations/Zoo/FNIS_Zoo_bear_List.txt",
            "B/meshes/actors/character/animations/Fly/FNIS_Fly_List.txt",
        ];
        let root = std::env::temp_dir().join(format!("mod_info_fnis_{}", std::process::id()));
        for list in LISTS {
            let path = root.join(list);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }

        let manual = get_all_fnis(&format!("{}/*", root.display()), false).unwrap();
        let vfs = get_all_fnis(&root.join("B").display().to_string(), true).unwrap();
        fs::remove_dir_all(&root).unwrap();

        let found: Vec<_> =
            manual.iter().map(|info| (info.name.as_str(), Path::new(&info.id).strip_prefix(&root).unwrap())).collect();
        let expected = [
            ("A", Path::new("A/meshes/actors/bear/animations/Zoo")),
            ("B", Path::new("B/meshes/actors/bear/animations/Zoo")),
            ("B", Path::new("B/meshes/actors/character/animations/Fly")),
        ];
        assert_eq!(found, expected);
        let found: Vec<_> = vfs.iter().map(|info| (info.name.as_str(), info.id.as_str())).collect();
        assert_eq!(found, [("Fly", "Fly"), ("Zoo", "Zoo")]);
    }

    #[test]
    fn version_and_deps_are_optional() {
        let info: ModInfo = serde_ini::from_str("name=a\nauthor=b\nsite=null\nauto=null\n").unwrap();
        assert_eq!(info.version, "");
        assert!(info.deps.is_empty());

        let info: ModInfo = serde_ini::from_str("name=a\nversion=1.2.0\ndeps=amco, bfco\n").unwrap();
        assert_eq!(info.version, "1.2.0");
        assert_eq!(info.deps, ["amco", "bfco"]);

        let info: ModInfo = serde_ini::from_str("version=null\ndeps=null\n").unwrap();
        assert_eq!(info.version, "");
        assert!(info.deps.is_empty());
    }

    #[test]
    fn test_extract_id_from_path() {
        fn assert_eq_id(path: impl AsRef<Path>, id: Option<&str>) {
            let path = path.as_ref();
            assert_eq!(extract_nemesis_id_from_path(path), id);
        }

        assert_eq_id("Nemesis_Engine/mods/123/info.ini", Some("123"));
        assert_eq_id("Nemesis_Engine/mods/test_id/info.ini", Some("test_id"));
        assert_eq_id("Nemesis_Engine/info.ini", Some("Nemesis_Engine"));
        // assert_eq_id(r"Nemesis_Engine\mods\456\info.ini", Some("456")); // <- windows only
        assert_eq_id("info.ini", None);
    }
}
