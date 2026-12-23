//! The templates there are to patch.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use super::{
    TemplateScope,
    behavior::{ADSF, ASDSF},
    locations::{meshes_path, nemesis_folder},
    read_dir,
};

/// `meshes/` relative, lowercase, `/` separated, `.bin` (what Nemesis / d-merge key templates by).
///
/// e.g. `C:/resource/xml/templates/meshes/actors/Draugr/behaviors/draugrbehavior.xml`
/// -> `meshes/actors/draugr/behaviors/draugrbehavior.bin`
/// A template file found by [`catalog`].
#[derive(Debug, Clone)]
pub struct TemplateEntry {
    /// e.g. `meshes/actors/draugr/behaviors/draugrbehavior.bin`
    pub meshes_path: String,
    pub path: PathBuf,
    /// Nemesis supports it (else only NemesisExt can patch it).
    pub nemesis: bool,
}

/// Every `.hkx` / `.xml` template under `template_dir`, and the animation data (`.bin`), that a work of
/// `scope` can patch (sorted; an `.xml` comes last if there is another file of the same template).
pub fn catalog(template_dir: &Path, scope: TemplateScope) -> Vec<TemplateEntry> {
    let mut found: BTreeMap<String, TemplateEntry> = BTreeMap::new();
    let mut stack = vec![template_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = read_dir(&dir) else { continue };
        for path in entries {
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
            let is_stem = |stem: &str| path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem));
            let is_template = match ext.as_deref() {
                Some("hkx" | "xml") => true,
                Some("bin") => is_stem(ASDSF) || is_stem(ADSF),
                Some("txt") => is_stem(ASDSF),
                _ => false,
            };
            if !is_template {
                continue;
            }
            let meshes_path = meshes_path(&path);
            if !meshes_path.starts_with("meshes/") {
                continue;
            }
            let is_shipped = matches!(ext.as_deref(), Some("hkx" | "bin"));
            if is_shipped || !found.contains_key(&meshes_path) {
                let nemesis = nemesis_folder(&meshes_path).is_some();
                found.insert(meshes_path.clone(), TemplateEntry { meshes_path, path, nemesis });
            }
        }
    }
    found.into_values().filter(|entry| scope.allows(entry.nemesis)).collect()
}
