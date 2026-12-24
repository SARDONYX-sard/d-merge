use std::{fs, path::Path};

use hkx_io::{Document, ObjId, Object, Value};
use hkx_patch::hkx_value;

use crate::{
    errors::Error,
    patch_gen::{Patches, array_of, new_seq_push},
    patches::BehaviorPatchesMap,
    template_key::{THREAD_PERSON_DEFAULTFEMALE_KEY, THREAD_PERSON_DEFAULTMALE_KEY},
};

/// Generate skeleton arm-fix patches from the skeletons distributed by mods.
///
/// The skeleton path is resolved from `skyrim_data_dir_glob`. When multiple
/// files match, the first match is used and a warning is logged.
///
/// `<Skyrim Data directory>/.../skeleton.xml`
/// -> bone count
/// -> character HKX patch
///
/// # Errors
///
/// Returns an error if a matching `skeleton.xml` cannot be found, read, or
/// parsed, or if its HKX structure is invalid.
pub(crate) fn apply<'a>(config: &crate::Config, patches: &mut BehaviorPatchesMap<'a>) -> Result<(), Error> {
    let skyrim_data_dir_glob = config.skyrim_data_dir_glob.as_deref().unwrap_or(".");

    for (template_key, skeleton_suffix) in [
        (THREAD_PERSON_DEFAULTMALE_KEY, "meshes/actors/character/character assets/skeleton.xml"),
        (THREAD_PERSON_DEFAULTFEMALE_KEY, "meshes/actors/character/character assets female/skeleton_female.xml"),
    ] {
        let skeleton_glob = format!("{skyrim_data_dir_glob}/{skeleton_suffix}");
        let skeleton_paths = jwalk_glob::glob_files(&skeleton_glob);

        #[cfg(feature = "tracing")]
        if skeleton_paths.len() > 1 {
            tracing::warn!(
                skeleton_glob, matched_skeleton_paths = ?skeleton_paths,
                "[Skeleton Arm Fix] Multiple skeleton.xml files matched; using the first match."
            );
        }

        let Some(skeleton_path) = skeleton_paths.first() else {
            if matches!(config.parser_mode, crate::ParserMode::Lenient) {
                #[cfg(feature = "tracing")]
                tracing::warn!(
                    template_key = ?template_key,
                    skeleton_glob = %skeleton_glob,
                    "[Skeleton Arm Fix] No skeleton.xml matched in Lenient mode; skipped."
                );

                continue;
            }

            return Err(Error::Skeleton { path: skeleton_glob.into(), message: "no file matches".to_owned() });
        };

        #[cfg(feature = "tracing")]
        tracing::debug!(
            template_key = ?template_key,
            skeleton_glob = %skeleton_glob,
            skeleton_path = %skeleton_path.display(),
            "[Skeleton Arm Fix] Read skeleton.xml."
        );

        let bone_count = read_skeleton_bone_len(skeleton_path)?;

        #[cfg(feature = "tracing")]
        tracing::debug!(skeleton_path = %skeleton_path.display(), bone_count, "[Skeleton Arm Fix] Generated patches.");

        let seq = build_skeleton_arm_fix_patches(bone_count);
        let entry = patches.0.entry(template_key).or_default();
        entry.extend(seq);
    }

    Ok(())
}

/// Read the bone count of `NPC Root [Root]` from a skeleton XML.
///
/// The skeleton is resolved through the HKX object graph:
///
/// `hkRootLevelContainer`
/// -> `namedVariants`
/// -> `hkaAnimationContainer`
/// -> `hkaSkeleton`
fn read_skeleton_bone_len(path: &Path) -> Result<usize, Error> {
    let bytes = fs::read(path).map_err(|source| Error::FailedIo { path: path.to_path_buf(), source })?;
    hkx_io::with_document(&bytes, path, |document| read_character_skeleton(&document))?
        .map_err(|error| Error::Skeleton { path: path.to_path_buf(), message: error.to_string() })
}

/// Resolve the character skeleton through the HKX object graph.
///
/// # Object graph
///
/// ```text
/// hkRootLevelContainer
///     └── namedVariants
///          └── Merged Animation Container
///               └── variant
///                    └── hkaAnimationContainer
///                         └── skeletons
///                              └── hkaSkeleton
///                                   └── name = NPC Root [Root]
/// ```
///
/// # Errors
///
/// Returns [`SkeletonArmFixPatchGenerationError`] if any required object or
/// reference is missing or malformed.
fn read_character_skeleton(document: &Document<'_>) -> Result<usize, SkeletonArmFixPatchGenerationError> {
    const ANIMATION_CONTAINER_NAME: &str = "Merged Animation Container";
    const NPC_ROOT_BONE: &str = "NPC Root [Root]";

    let mut roots = document.objects().filter(|(_, object)| object.class.name == "hkRootLevelContainer");
    let root = match (roots.next(), roots.count()) {
        (Some((_, root)), 0) => root,
        (root, others) => {
            return RootLevelContainerCountSnafu { count: usize::from(root.is_some()).saturating_add(others) }.fail();
        }
    };

    let Some(&Value::Pointer(index)) = named_variant(root, ANIMATION_CONTAINER_NAME) else {
        return MissingAnimationContainerVariantSnafu { variant_name: ANIMATION_CONTAINER_NAME }.fail();
    };
    let Some(container) = index.and_then(|id| document.get(id)) else {
        return MissingAnimationContainerSnafu {
            variant_name: ANIMATION_CONTAINER_NAME,
            index: name_of(document, index),
        }
        .fail();
    };
    if container.class.name != "hkaAnimationContainer" {
        return UnexpectedAnimationContainerClassSnafu {
            variant_name: ANIMATION_CONTAINER_NAME,
            class_name: container.class.name,
        }
        .fail();
    }

    let skeletons = match container.get("skeletons") {
        Some(Value::Array(skeletons)) if !skeletons.is_empty() => skeletons,
        _ => return EmptySkeletonsSnafu { index: name_of(document, index) }.fail(),
    };
    for skeleton in skeletons {
        let id = match skeleton {
            Value::Pointer(id) => *id,
            _ => None,
        };
        let Some(skeleton) = id.and_then(|id| document.get(id)) else {
            return MissingSkeletonSnafu { index: name_of(document, id) }.fail();
        };
        if skeleton.class.name != "hkaSkeleton" {
            return InvalidSkeletonReferenceSnafu { index: name_of(document, id) }.fail();
        }
        if !matches!(skeleton.get("name"), Some(Value::String(Some(name))) if name == NPC_ROOT_BONE) {
            continue;
        }

        let bone_count = match skeleton.get("bones") {
            Some(Value::Array(bones)) => bones.len(),
            _ => 0,
        };
        if bone_count == 0 {
            return EmptyCharacterSkeletonSnafu { name: NPC_ROOT_BONE }.fail();
        }
        if bone_count.saturating_sub(1) > i16::MAX as usize {
            return BoneIndexOverflowSnafu { bone_count }.fail();
        }
        return Ok(bone_count);
    }
    MissingCharacterSkeletonSnafu { name: NPC_ROOT_BONE }.fail()
}

/// What the variant of this name points to.
fn named_variant<'d, 'a>(root: &'d Object<'a>, wanted: &str) -> Option<&'d Value<'a>> {
    let (_, field) = root.class.field("namedVariants")?;
    let class = field.class?;
    let (name_at, _) = class.field("name")?;
    let (variant_at, _) = class.field("variant")?;
    let Some(Value::Array(variants)) = root.get("namedVariants") else { return None };
    variants.iter().find_map(|variant| {
        let Value::Struct(fields) = variant else { return None };
        let is_wanted = matches!(fields.get(name_at)?, Value::String(Some(name)) if name == wanted);
        if is_wanted { fields.get(variant_at) } else { None }
    })
}

/// e.g. `#0012`
fn name_of(document: &Document<'_>, id: Option<ObjId>) -> String {
    match id {
        Some(id) => document.name(id).to_string(),
        None => "null".to_owned(),
    }
}

/// Generate the skeleton arm-fix patch.
///
/// `skeleton.xml` -> `hkaAnimationContainer` -> `NPC Root [Root]`
/// -> bone count -> append missing indices (`99..bone_count`) to `bonePairMap`
/// -> append `0.0` / `1.0` to the corresponding `hkbBoneWeightArray`s.
fn build_skeleton_arm_fix_patches(bone_len: usize) -> Patches<'static> {
    /// Number of bone-pair entries already present in the character template.
    ///
    /// The source skeleton contains 126 bones, while the target character
    /// template contains only the first 99 entries (`0..=98`).
    /// The arm fix therefore appends bone indices `99..=125`.
    const VANILLA_BONE_LEN: usize = 99;

    /// Bone-weight arrays that receive `0.0` for every newly appended bone.
    ///
    /// # Notes
    /// - Same Index defaultmale/defaultfemale
    /// - These additional class specifications can be obtained from the FNIS templates.
    const ZERO_WEIGHT_ARRAYS: &[&str] = &[
        "#0031", "#0032", "#0035", "#0037", "#0038", "#0040", "#0044", "#0045", "#0046", "#0047", "#0048", "#0049",
        "#0050", "#0054", "#0055", "#0056", "#0057",
    ];

    /// Bone-weight arrays that receive `1.0` for every newly appended bone.
    ///
    /// # Notes
    /// - Same Index defaultmale/defaultfemale
    /// - These additional class specifications can be obtained from the FNIS templates.
    const ONE_WEIGHT_ARRAYS: &[&str] = &["#0033", "#0034", "#0036", "#0039", "#0041", "#0051", "#0052", "#0053"];

    let missing_bone_len = bone_len.saturating_sub(VANILLA_BONE_LEN);
    if missing_bone_len == 0 || bone_len <= VANILLA_BONE_LEN {
        return Vec::new();
    }

    let mut seq_patches =
        Vec::with_capacity(ZERO_WEIGHT_ARRAYS.len().saturating_add(1).saturating_add(ONE_WEIGHT_ARRAYS.len()));

    // Append all missing bone-pair indices in one SeqPush.
    let missing_bone_indices: Vec<i32> =
        (VANILLA_BONE_LEN..bone_len).filter_map(|index| i32::try_from(index).ok()).collect();
    seq_patches.push(new_seq_push(
        array_of("#0028", "hkbMirroredSkeletonInfo", "bonePairMap"),
        0,
        hkx_value!(missing_bone_indices),
    ));

    // Append all missing weights in one SeqPush per weight array.
    let zero_weights = vec![0.0_f32; missing_bone_len];
    for &class_index in ZERO_WEIGHT_ARRAYS {
        seq_patches.push(new_seq_push(
            array_of(class_index, "hkbBoneWeightArray", "boneWeights"),
            0,
            hkx_value!(zero_weights.clone()),
        ));
    }

    let one_weights = vec![1.0_f32; missing_bone_len];
    for &class_index in ONE_WEIGHT_ARRAYS {
        seq_patches.push(new_seq_push(
            array_of(class_index, "hkbBoneWeightArray", "boneWeights"),
            0,
            hkx_value!(one_weights.clone()),
        ));
    }

    seq_patches
}

#[derive(Debug, snafu::Snafu)]
pub(crate) enum SkeletonArmFixPatchGenerationError {
    /// The HKX file does not contain exactly one root-level container.
    #[snafu(display("Expected exactly one hkRootLevelContainer, but found {count}"))]
    RootLevelContainerCount { count: usize },

    /// The root-level container does not contain the expected animation
    /// container named variant.
    #[snafu(display("The hkRootLevelContainer does not contain the `{variant_name}` named variant"))]
    MissingAnimationContainerVariant { variant_name: &'static str },

    /// The expected animation container named variant references an
    /// unexpected Havok class.
    #[snafu(display("The `{variant_name}` named variant has an unexpected class name `{class_name}`"))]
    UnexpectedAnimationContainerClass { variant_name: &'static str, class_name: &'static str },

    /// The animation container named variant references an object that does
    /// not exist in the HKX class map.
    #[snafu(display("The `{variant_name}` named variant references missing object `{index}`"))]
    MissingAnimationContainer { variant_name: &'static str, index: String },

    /// The resolved animation container does not reference any skeletons.
    #[snafu(display("The animation container `{index}` contains no skeletons"))]
    EmptySkeletons { index: String },

    /// The animation container references a skeleton object that does not
    /// exist in the HKX class map.
    #[snafu(display("The animation container references missing skeleton `{index}`"))]
    MissingSkeleton { index: String },

    /// The animation container references an object that is not an
    /// `hkaSkeleton`.
    #[snafu(display("The animation container reference `{index}` is not an hkaSkeleton"))]
    InvalidSkeletonReference { index: String },

    /// The animation container does not contain the character skeleton
    /// identified by its expected name.
    #[snafu(display("The animation container does not contain an hkaSkeleton named `{name}`"))]
    MissingCharacterSkeleton { name: &'static str },

    /// The expected character skeleton exists but contains no bones.
    #[snafu(display("The character skeleton `{name}` contains no bones"))]
    EmptyCharacterSkeleton { name: &'static str },

    /// The source skeleton contains more bones than can be represented by
    /// the `i16` indices used by `hkbMirroredSkeletonInfo.bonePairMap`.
    #[snafu(display("The skeleton contains {bone_count} bones, but the bone index cannot be represented by i16"))]
    BoneIndexOverflow { bone_count: usize },
}
