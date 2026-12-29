//! `cargo xtask gen behavior-table`: FNIS behavior table + templates -> `test_data/local/output/behaviors_table.json`.
//!
//! Reads `test_data/local/fnis_output/fnis_table.json` (dumped from FNIS) and looks up, in each
//! template, the indexes `generated_behaviors.rs` needs (root state, string data, ...).
//! The output is the input of `cargo xtask gen behaviors` (moved to `test_data/local/fnis_output`, after adding
//! `anim_data_key` by hand).

use std::path::Path;

pub(crate) fn run() -> crate::Result {
    use hkx_io::Value;
    use rayon::prelude::*;

    // -------------------------------
    // Input structures (from json)
    // -------------------------------
    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    pub(crate) struct Root {
        pub version: String,
        pub columns: Vec<Entry>,
        pub creatures: Vec<Entry>,
        pub skeletons: Vec<Entry>,
        pub auxbones: Vec<Entry>,
        #[serde(rename = "plants/activators")]
        pub plants_activators: Vec<Entry>,
    }

    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    pub(crate) struct Entry {
        /// "behavior_object": "riekling",
        pub behavior_object: String,
        /// "base_folder": "actors\\dlc02\\riekling",
        pub base_folder: String,
        /// "default_behavior": "characters\\rieklingcharacter.hkx",
        pub default_behavior: String,
        /// "master_behavior": "behaviors\\rieklingbehavior.hkx",
        pub master_behavior: String,
        /// "back_to_default_event": "returnToDefault",
        pub back_to_default_event: String,
        /// "DLC_depending": "",
        #[serde(rename = "DLC_depending")]
        pub dlc_depending: String,
        /// "special_AOUnequip": "",
        #[serde(rename = "special_AOUnequip")]
        pub special_aounequip: String,
        /// "Skip_CC": "",
        #[serde(rename = "Skip_CC")]
        pub skip_cc: String,
        #[serde(rename = "BO_Id")]
        /// "BO_Id": "33",
        pub bo_id: String,
        /// "BO_Anims": "88"
        #[serde(rename = "BO_Anims")]
        pub bo_anims: String,
    }

    // -------------------------------
    // Output structures
    // -------------------------------
    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    pub(crate) struct NewRoot {
        pub creatures: Vec<NewEntry>,
        pub skeletons: Vec<NewEntry>,
        pub auxbones: Vec<NewEntry>,
        #[serde(rename = "plants/activators")]
        pub plants_activators: Vec<NewEntry>,
    }

    #[derive(Debug, serde::Serialize, serde::Deserialize)]
    pub(crate) struct NewEntry {
        /// "behavior_object": "riekling",
        pub behavior_object: String,
        /// "base_folder": "actors\\dlc02\\riekling",
        pub base_folder: String,
        /// "default_behavior": "characters\\rieklingcharacter.hkx",
        pub default_behavior: String,
        /// #0200
        pub default_behavior_index: String,
        /// "master_behavior": "behaviors\\rieklingbehavior.hkx",
        pub master_behavior: String,
        /// #0100
        pub master_behavior_index: String,
        /// `hkbBehaviorGraphStringData` index. e.g. `#0106`, _1stperson `#0095`
        pub master_string_data_index: String,
        /// `hkbBehaviorGraphData` index. e.g. `#0108`
        pub master_behavior_graph_index: String,
        /// `hkbVariableValueSet` index
        pub master_value_set_index: String,
    }

    impl NewEntry {
        fn from_indexes(entry: &Entry, indexes: BehaviorIndexes) -> Self {
            Self {
                behavior_object: entry.behavior_object.clone(),
                base_folder: entry.base_folder.replace("\\", "/"),
                default_behavior: entry.default_behavior.replace("\\", "/"),
                default_behavior_index: indexes.default_root_index,
                master_behavior: entry.master_behavior.replace("\\", "/"),
                master_behavior_index: indexes.master_root_index,
                master_string_data_index: indexes.master_string_data_index,
                master_behavior_graph_index: indexes.master_behavior_graph_index,
                master_value_set_index: indexes.master_value_set_index,
            }
        }
    }

    // -------------------------------
    // Common processor for all groups
    // -------------------------------
    fn process_entries(entries: &[Entry], root_dir: &Path, errors: &mut Vec<String>) -> Vec<NewEntry> {
        entries
            .par_iter()
            .map(|entry| match get_behavior(root_dir, entry) {
                Ok(indexes) => Ok(NewEntry::from_indexes(entry, indexes)),
                Err(e) => Err(format!("{}: {}", entry.behavior_object, e)),
            })
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|res| match res {
                Ok(v) => Some(v),
                Err(e) => {
                    errors.push(e);
                    None
                }
            })
            .collect()
    }

    struct BehaviorIndexes {
        default_root_index: String,
        master_root_index: String,
        master_string_data_index: String,
        master_value_set_index: String,
        master_behavior_graph_index: String,
    }

    // -------------------------------
    // Behavior analyzers
    // -------------------------------
    fn get_behavior(root_dir: &Path, entry: &Entry) -> Result<BehaviorIndexes, String> {
        let base = root_dir.join(entry.base_folder.replace('\\', "/"));
        let default = base.join(entry.default_behavior.replace('\\', "/")).with_extension("hkx");
        let master = base.join(entry.master_behavior.replace('\\', "/")).with_extension("hkx");

        let mut characters =
            crate::read_template(&default, |document| crate::names_of(document, "hkbCharacterStringData"))?;
        let (Some(default_root_index), true) = (characters.pop(), characters.is_empty()) else {
            return Err(format!("{}: expected one hkbCharacterStringData", default.display()));
        };
        crate::read_template(&master, |document| {
            let object_of = |class: &str| document.objects().find(|(_, object)| object.class.name == class);
            let pointer = |class, field| match object_of(class)?.1.get(field) {
                Some(Value::Pointer(Some(id))) => Some(document.name(*id).to_string()),
                _ => None,
            };
            Some(BehaviorIndexes {
                default_root_index,
                master_root_index: pointer("hkbBehaviorGraph", "rootGenerator")?,
                master_string_data_index: pointer("hkbBehaviorGraphData", "stringData")?,
                master_value_set_index: pointer("hkbBehaviorGraphData", "variableInitialValues")?,
                master_behavior_graph_index: document.name(object_of("hkbBehaviorGraphData")?.0).to_string(),
            })
        })?
        .ok_or_else(|| format!("{}: this is not a behavior graph", master.display()))
    }

    let root_dir = &test_data::template("meshes");
    let mut errors: Vec<String> = Vec::new();

    // -------------------------------
    // Load source json
    // -------------------------------
    let parsed: Root = {
        let data = std::fs::read_to_string(Path::new(test_data::FNIS_OUTPUT).join("fnis_table.json"))?;
        serde_json::from_str(&data)?
    };

    // -------------------------------
    // Build output
    // -------------------------------
    let new_root = NewRoot {
        creatures: process_entries(&parsed.creatures, root_dir, &mut errors),
        skeletons: process_entries(&parsed.skeletons, root_dir, &mut errors),
        auxbones: process_entries(&parsed.auxbones, root_dir, &mut errors),
        plants_activators: process_entries(&parsed.plants_activators, root_dir, &mut errors),
    };

    // -------------------------------
    // Write outputs
    // -------------------------------
    let json = serde_json::to_string_pretty(&new_root)?;
    test_data::write_output("behaviors_table.json", json)?;

    if !errors.is_empty() {
        let joined = errors.join("\n");
        test_data::write_output("behaviors_table_errors.log", joined)?;
    }
    Ok(())
}
