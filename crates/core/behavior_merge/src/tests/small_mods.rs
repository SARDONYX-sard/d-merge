//! A whole merge, from the directories of mods to the files for the game. The mods are made here, so that it needs no
//! files of a developer.
use std::{
    fs,
    path::{Path, PathBuf},
};

use skyrim_anim_data::packed::{pack_anim_data, pack_anim_set};

use crate::{Config, PatchMaps, behavior_gen};

const MASTER: &str = "meshes/actors/character/behaviors/0_master";

/// The behaviors and characters that a list of `character` changes, besides [`MASTER`].
const OTHER_TEMPLATES: [&str; 3] = [
    "meshes/actors/character/behaviors/mt_behavior",
    "meshes/actors/character/characters/defaultmale",
    "meshes/actors/character/characters female/defaultfemale",
];

fn write(path: PathBuf, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// With `\n` only: git on Windows can check the templates out with `\r\n`, as it does on CI.
fn xml_template(name: &str) -> String {
    fs::read_to_string(test_data::xml_template(name)).unwrap().replace("\r\n", "\n")
}

/// Only what is needed: a merge of FNIS looks at no other template.
fn write_templates(dir: &Path) {
    for name in OTHER_TEMPLATES.into_iter().chain([MASTER]) {
        let file = format!("{name}.xml");
        write(dir.join(&file), xml_template(&file));
    }
    let anim_data = pack_anim_data(&xml_template("meshes/animationdatasinglefile.txt")).unwrap();
    write(dir.join("meshes/animationdatasinglefile.bin"), anim_data);
    let anim_set = pack_anim_set(&xml_template("meshes/animationsetdatasinglefile.txt")).unwrap();
    write(dir.join("meshes/animationsetdatasinglefile.bin"), anim_set);
}

/// A mod of Nemesis: the root state machine of [`MASTER`], to which FNIS adds a state too, starts with another state.
///
/// Returns the key for `PatchMaps::nemesis_entries`.
fn write_nemesis_mod(dir: &Path) -> String {
    const OLD: &str = "\t\t\t<hkparam name=\"startStateId\">14</hkparam>\n";
    const NEW: &str = "\t\t\t<hkparam name=\"startStateId\">15</hkparam>\n";

    let xml = xml_template(&format!("{MASTER}.xml"));
    let from = xml.find("\t\t<hkobject name=\"#0340\"").unwrap();
    let object = xml[from..].split_inclusive("\n\t\t</hkobject>\n").next().unwrap();
    assert_eq!(object.matches(OLD).count(), 1);

    let change = format!("<!-- MOD_CODE ~tiny~ OPEN -->\n{NEW}<!-- ORIGINAL -->\n{OLD}<!-- CLOSE -->\n");
    let code_dir = dir.join("Nemesis_Engine/mod/tiny");
    write(code_dir.join("0_master/#0340.txt"), object.replace(OLD, &change));
    code_dir.display().to_string()
}

/// A mod of FNIS with an animation that moves the character.
///
/// Returns the key for `PatchMaps::fnis_entries`.
fn write_fnis_mod(dir: &Path) -> String {
    let namespace_dir = dir.join("meshes/actors/character/animations/Tiny");
    write(namespace_dir.join("FNIS_Tiny_List.txt"), "Version V1.0\nb TinyWalk walk.hkx\nMD 1.5 0 100 0\n");
    // Both must be there, but as they are no hkx, they are not converted.
    write(namespace_dir.join("walk.hkx"), "an animation of FNIS");
    write(dir.join("meshes/actors/character/behaviors/FNIS_Tiny_Behavior.hkx"), "a behavior of FNIS");
    namespace_dir.display().to_string()
}

#[tokio::test]
async fn a_nemesis_and_a_fnis_mod_are_merged() {
    let dir = std::env::temp_dir().join(format!("behavior_merge_small_mods_{}", std::process::id()));
    let (resource_dir, output_dir) = (dir.join("templates"), dir.join("output"));
    write_templates(&resource_dir);
    let patches = PatchMaps {
        nemesis_entries: std::iter::once((write_nemesis_mod(&dir.join("mods/A")), 0)).collect(),
        fnis_entries: std::iter::once((write_fnis_mod(&dir.join("mods/B")), 1)).collect(),
    };
    let config = Config { resource_dir, output_dir: output_dir.clone(), ..Config::default() };

    let result = behavior_gen(patches, config).await;

    let read = |name: &str| fs::read(output_dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let hkx = |name: &str| {
        let name = format!("{name}.hkx");
        hkx_io::template_xml(&read(&name), Path::new(&name)).unwrap()
    };
    let master = hkx(MASTER);
    let characters = [OTHER_TEMPLATES[1], OTHER_TEMPLATES[2]].map(hkx);
    let anim_data = read("meshes/animationdatasinglefile.txt");
    let errors = fs::read_to_string(output_dir.join(".d_merge/d_merge_errors.log")).unwrap_or_default();
    fs::remove_dir_all(&dir).unwrap();
    result.unwrap_or_else(|e| panic!("{e}\n{errors}"));

    // Both changes of one object, by a mod of each kind.
    assert!(master.contains("<hkparam name=\"startStateId\">15</hkparam>"));
    assert!(master.contains(r"FNIS_Tiny_Behavior.hkx"));
    assert!(master.contains("<hkcstring>TinyWalk</hkcstring>"));
    for character in characters {
        assert!(character.contains(r"Animations\Tiny\walk.hkx"));
    }
    let anim_data = String::from_utf8(anim_data).unwrap();
    assert!(anim_data.contains("Tiny_walk"));
}
