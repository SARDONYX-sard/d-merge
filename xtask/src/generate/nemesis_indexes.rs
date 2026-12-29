//! `cargo xtask gen nemesis-indexes`: indexes of `hkbBehaviorGraphStringData` / `hkbBehaviorGraphData`
//! in each 3rd person template -> `test_data/local/output/extracted_indexes.json` (for checking the template tables).

pub(crate) fn run() -> crate::Result {
    use std::collections::BTreeMap;

    use behavior_merge_types::template_key::NEMESIS_3RD_PERSON_MAP;

    #[derive(Debug, serde::Serialize)]
    struct Extracted {
        string_data_index: Option<String>,
        variable_data_index: Option<String>,
    }

    let mut errors: Vec<String> = Vec::new();
    let mut results: BTreeMap<String, Extracted> = BTreeMap::new();

    for key in NEMESIS_3RD_PERSON_MAP.values() {
        let path = test_data::template(key).with_extension("hkx");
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
    test_data::write_output("extracted_indexes.json", json)?;

    if !errors.is_empty() {
        test_data::write_output("extracted_errors.log", errors.join("\n"))?;
    }
    Ok(())
}
