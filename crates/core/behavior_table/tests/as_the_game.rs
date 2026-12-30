//! The tables must be as the files of the game are: a wrong id compiles, and is only seen in the game.
#![expect(clippy::unwrap_used, reason = "a test")]
use behavior_table::{BEHAVIORS, fnis::ENTRIES};
use hkx_io::Document;
// A dependency of the library, that a test has too.
use phf as _;

/// Reads a template with the ids of hkxcmd.
fn read<T>(path: &str, f: impl FnOnce(&Document<'_>) -> T) -> T {
    let file = test_data::template(path);
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
    hkx_io::with_document(&bytes, &file, |mut document| {
        hkxcmd_ids::assign_ids(&mut document).unwrap();
        f(&document)
    })
    .unwrap()
}

/// The ids of all objects of a class. e.g. `["#0106"]`
fn ids(document: &Document<'_>, class: &str) -> Vec<String> {
    let objects = document.objects().filter(|(_, object)| object.class.name == class);
    objects.map(|(id, _)| document.name(id).to_string()).collect()
}

#[test]
#[ignore = "needs the templates of the game"]
fn the_ids_of_behaviors() {
    for behavior in BEHAVIORS {
        let classes = ["hkbBehaviorGraphStringData", "hkbVariableValueSet", "hkbBehaviorGraphData"];
        let found = read(behavior.path, |document| classes.map(|class| ids(document, class)));
        let expected = [behavior.string_data, behavior.value_set, behavior.graph_data];
        assert_eq!(found, expected.map(|id| vec![id.to_owned()]), "{}", behavior.path);
    }
}

#[test]
#[ignore = "needs the templates of the game"]
fn the_ids_of_what_fnis_knows() {
    for entry in ENTRIES {
        let machines = read(entry.master.path, |document| ids(document, "hkbStateMachine"));
        assert!(machines.iter().any(|id| id == entry.master_root), "{}", entry.behavior_object);

        for character in entry.characters {
            let found = read(character.path, |document| ids(document, "hkbCharacterStringData"));
            assert_eq!(found, [character.string_data], "{}", character.path);
        }
    }
}
