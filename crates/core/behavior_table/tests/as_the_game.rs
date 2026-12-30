//! The tables must be as the files of the game are: a wrong id compiles, and is only seen in the game.
use behavior_table::{BEHAVIORS, fnis::ENTRIES};
// A dependency of the library, that a test has too.
use phf as _;

/// The ids of all objects of a class, in a template as XML. e.g. `["#0106"]`
fn ids<'a>(xml: &'a str, class: &str) -> Vec<&'a str> {
    let objects = xml.lines().filter_map(|line| line.trim_start().strip_prefix("<hkobject name=\"")?.split_once('"'));
    let class = format!(" class=\"{class}\"");
    objects.filter(|(_, rest)| rest.starts_with(&class)).map(|(id, _)| id).collect()
}

/// `read`: the XML of a template. e.g. `meshes/actors/bear/behaviors/bearbehavior.hkx`
fn assert_tables_are_as(read: impl Fn(&str) -> String) {
    for behavior in BEHAVIORS {
        let xml = read(behavior.path);
        let found = ["hkbBehaviorGraphStringData", "hkbVariableValueSet", "hkbBehaviorGraphData"];
        let expected = [behavior.string_data, behavior.value_set, behavior.graph_data];
        assert_eq!(found.map(|class| ids(&xml, class)), expected.map(|id| vec![id]), "{}", behavior.path);
    }

    for entry in ENTRIES {
        let xml = read(entry.master.path);
        assert!(ids(&xml, "hkbStateMachine").contains(&entry.master_root), "{}", entry.behavior_object);
        for character in entry.characters {
            let xml = read(character.path);
            assert_eq!(ids(&xml, "hkbCharacterStringData"), [character.string_data], "{}", character.path);
        }
    }
}

#[test]
fn the_ids_are_those_of_the_xml_templates() {
    assert_tables_are_as(|path| std::fs::read_to_string(test_data::xml_template(path).with_extension("xml")).unwrap());
}

#[test]
#[ignore = "needs the templates of the game: `cargo xtask gen templates`"]
fn the_ids_are_those_of_the_game() {
    assert_tables_are_as(|path| {
        let file = test_data::template(path);
        hkx_io::template_xml(&std::fs::read(&file).unwrap(), &file).unwrap()
    });
}
