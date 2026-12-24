//! Makes the behaviors of the game: each from its template and the patches of all mods.
//!
//! ```text
//! template file ─ parse ─┐
//!                        ├─ apply ─ write ─ hkx file
//! patches of all mods ───┘
//! ```
//! A behavior goes all the way on one thread. So only those that are being made are in memory, not all templates.
use rayon::prelude::*;

use super::{
    hkx::{generate::write_behavior, names::TemplateNames},
    patches::{
        apply::apply_patches,
        types::{BehaviorIndexMap, BehaviorPatchesMap, HkxPatchMaps},
    },
    templates::{file::TemplateFile, in_mods::ModTemplates, key::TemplateKey},
};
use crate::{
    Config,
    config::{ReportType, StatusReportCounter},
    errors::{Error, Result},
};

/// What went wrong with the behaviors.
#[derive(Debug, Default)]
pub(crate) struct BehaviorErrors {
    /// A template could not be read, or a patch does not fit to it.
    pub apply: Vec<Error>,
    /// The patched template could not be written.
    pub write: Vec<Error>,
}

impl BehaviorErrors {
    fn merge(mut self, other: Self) -> Self {
        self.apply.extend(other.apply);
        self.write.extend(other.write);
        self
    }
}

/// Makes each behavior that has patches. An error of one does not stop the others.
pub(crate) fn make_behaviors(
    patches: BehaviorPatchesMap<'_>,
    indexes: &BehaviorIndexMap<'_>,
    config: &Config,
) -> BehaviorErrors {
    let reporter = StatusReportCounter::new(&config.status_report, ReportType::GeneratingHkxFiles, patches.0.len());
    let in_mods = ModTemplates::new(config.skyrim_data_dir_glob.as_deref(), &config.output_dir);

    patches
        .0
        .into_par_iter()
        .map(|(key, patches)| {
            let errors = make_behavior(&key, patches, indexes, (&in_mods, config))
                .unwrap_or_else(|error| BehaviorErrors { apply: vec![error], write: Vec::new() });
            reporter.increment();
            errors
        })
        .reduce(BehaviorErrors::default, BehaviorErrors::merge)
}

/// # Errors
/// There is no template to patch. All other errors are in [`BehaviorErrors`].
fn make_behavior(
    key: &TemplateKey<'_>,
    patches: HkxPatchMaps<'_>,
    indexes: &BehaviorIndexMap<'_>,
    (in_mods, config): (&ModTemplates<'_>, &Config),
) -> Result<BehaviorErrors> {
    let indexes = indexes.0.get(key);
    let file = TemplateFile::read(&config.resource_dir, in_mods, key)?;
    let mut behavior = file.parse(key)?;
    let template_names = indexes.and_then(|indexes| TemplateNames::of(&behavior, indexes.behavior_graph.as_deref()?));

    // The patches that fit are applied, so the behavior is written also when others do not.
    let apply = apply_patches(&mut behavior, key, patches, config);
    if let Some(template_names) = template_names {
        template_names.remove_repeated(&mut behavior);
    }
    let write = write_behavior(behavior, key, indexes, config).err();
    Ok(BehaviorErrors { apply, write: write.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use hkx::{Object, schema::HK2010};
    use hkx_patch::{Edit, Place};

    use super::*;

    const TEMPLATE: &str = r##"<?xml version="1.0" encoding="ascii"?>
<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#0010">
<hksection name="__data__">
<hkobject name="#0010" class="hkRootLevelContainer" signature="0x2772c11e"></hkobject>
</hksection>
</hkpackfile>"##;

    fn key(name: &str) -> TemplateKey<'static> {
        TemplateKey::new(format!("meshes/{name}.bin").into()).unwrap()
    }

    fn added_object() -> HkxPatchMaps<'static> {
        let object = Object::new(HK2010.find("hkbStateMachine").unwrap());
        let mut patches = HkxPatchMaps::default();
        patches.insert(Place::object("#m$1".into()), Edit::Object(object), 0);
        patches
    }

    #[test]
    fn a_missing_template_does_not_stop_the_others() {
        let dir = std::env::temp_dir().join(format!("behavior_merge_{}", std::process::id()));
        let (resource_dir, output_dir) = (dir.join("templates"), dir.join("output"));
        std::fs::create_dir_all(resource_dir.join("meshes")).unwrap();
        std::fs::write(resource_dir.join("meshes/a.xml"), TEMPLATE).unwrap();

        let config = Config { resource_dir, output_dir: output_dir.clone(), ..Config::default() };
        let patches = ["a", "missing"].map(|name| (key(name), added_object()));
        let patches = BehaviorPatchesMap(patches.into_iter().collect());
        let BehaviorErrors { apply, write } = make_behaviors(patches, &BehaviorIndexMap::new(), &config);

        assert!(matches!(apply.as_slice(), [Error::NotFoundTemplate { .. }]), "{apply:?}");
        assert!(write.is_empty(), "{write:?}");
        assert!(output_dir.join("meshes/a.hkx").is_file());
        assert!(!output_dir.join("meshes/missing.hkx").exists());

        // Now a mod has it.
        std::fs::create_dir_all(dir.join("mods/a mod/meshes")).unwrap();
        std::fs::copy(output_dir.join("meshes/a.hkx"), dir.join("mods/a mod/meshes/missing.hkx")).unwrap();
        let glob = format!("{}/mods/*", dir.to_string_lossy().replace('\\', "/"));
        let config = Config { skyrim_data_dir_glob: Some(glob), ..config };
        let patches = BehaviorPatchesMap(std::iter::once((key("missing"), added_object())).collect());
        let BehaviorErrors { apply, write } = make_behaviors(patches, &BehaviorIndexMap::new(), &config);

        assert!(apply.is_empty() && write.is_empty(), "{apply:?} {write:?}");
        assert!(output_dir.join("meshes/missing.hkx").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
