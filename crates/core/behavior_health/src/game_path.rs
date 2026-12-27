//! Paths as the game compares them: without case, and `\` is `/`.
use std::path::Path;

/// `Behaviors\MT_Behavior.hkx` -> `behaviors/mt_behavior.hkx`
pub(crate) fn normalize(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

/// The key of a file by its path under `Data`. All templates are `.hkx` in the game.
///
/// `meshes/actors/bear/behaviors/BearBehavior.bin` -> `meshes/actors/bear/behaviors/bearbehavior.hkx`
pub(crate) fn hkx_key(path: &Path) -> String {
    normalize(&path.with_extension("hkx").to_string_lossy())
}

/// The directory of the project that a character is in. Its paths begin there.
///
/// `meshes/actors/canine/characters wolf/wolf.hkx` -> `meshes/actors/canine`
pub(crate) fn project_dir(character: &str) -> &str {
    let mut parts = character.rsplitn(3, '/');
    parts.nth(2).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_two_below_its_project() {
        assert_eq!(project_dir("meshes/actors/canine/characters wolf/wolf.hkx"), "meshes/actors/canine");
        assert_eq!(project_dir("wolf.hkx"), "");
    }

    #[test]
    fn a_template_has_the_key_of_the_file_in_the_game() {
        let key = hkx_key(Path::new("meshes\\actors\\Bear\\behaviors/BearBehavior.bin"));
        assert_eq!(key, "meshes/actors/bear/behaviors/bearbehavior.hkx");
    }
}
