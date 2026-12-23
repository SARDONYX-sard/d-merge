//! `cargo xtask gen nemesis-indexes`: indexes of `hkbBehaviorGraphStringData` / `hkbBehaviorGraphData`
//! in each 3rd person template -> `dummy/extracted_indexes.json` (for checking the template tables).

use std::path::Path;

pub(crate) fn run(ws: &Path) -> crate::Result {
    use std::{collections::BTreeMap, fs};

    use behavior_merge_types::template_key::NEMESIS_3RD_PERSON_MAP;

    #[derive(Debug, serde::Serialize)]
    struct Extracted {
        string_data_index: Option<String>,
        variable_data_index: Option<String>,
    }

    let root_dir = ws.join("resource/assets/templates");
    let mut errors: Vec<String> = Vec::new();
    let mut results: BTreeMap<String, Extracted> = BTreeMap::new();

    for key in NEMESIS_3RD_PERSON_MAP.values() {
        let path = root_dir.join(key).with_extension("hkx");
        let file_stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut one_of = |mut names: Vec<String>| {
            if names.len() > 1 {
                errors.push(format!("{}: more than one: {names:?}", path.display()));
            }
            names.pop()
        };
        let names = crate::read_template(&path, |document| {
            ["hkbBehaviorGraphStringData", "hkbBehaviorGraphData"].map(|class| crate::names_of(document, class))
        });
        match names {
            Ok([strings, variables]) => {
                let extracted =
                    Extracted { string_data_index: one_of(strings), variable_data_index: one_of(variables) };
                results.insert(file_stem, extracted);
            }
            Err(e) => errors.push(e),
        }
    }

    let json = serde_json::to_string_pretty(&results)?;
    fs::write(ws.join("dummy/extracted_indexes.json"), json)?;

    if !errors.is_empty() {
        fs::write(ws.join("dummy/extracted_errors.log"), errors.join("\n"))?;
    }
    Ok(())
}
