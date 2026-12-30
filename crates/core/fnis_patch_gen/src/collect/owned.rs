//! # FNIS Path collector
//!
//! - [_<suffix>] is optional. e.g. `animations/FNISZoo/FNIS_FNISZoo_tail_List.txt`
//!
//! ```txt
//! <skyrim data dir>/
//! └── meshes/
//!     └── actors/
//!         ├── character/                                      <- defaultmale, defaultfemale humanoid animations
//!         │   ├── animations/
//!         │   │   └── <fnis_mod_namespace>/                   <- this is `animations_mod_dir`
//!         │   │       ├── *.hkx                               <- HKX animation files collected by `animation_paths`
//!         │   │       └── FNIS_<fnis_mod_namespace>[_<suffix>]_List.txt  <- List file read into `list_content`
//!         │   └── behaviors/
//!         │       └── FNIS_<fnis_mod_namespace>_Behavior.hkx  <- Behavior file path returned as `behavior_path`
//!         │
//!         └── cow/                                            <- any Creature
//!             ├── animations/
//!             │   └── <fnis_mod_namespace>/                   <- this is `animations_mod_dir`
//!             │       ├── *.hkx                               <- HKX animation files collected by `animation_paths`
//!             │       └── FNIS_<fnis_mod_namespace>[_<suffix>]_List.txt  <- List file read into `list_content`
//!             └── behaviors/
//!                 └── FNIS_<fnis_mod_namespace>_Behavior.hkx  <- Behavior file path returned as `behavior_path`
//! ```
//!
//! # Note
//! - Linux path is case sensitive: https://learn.microsoft.com/windows/wsl/case-sensitivity
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use behavior_table::fnis::BehaviorEntry;
use stdx::arena::StrArena;

use crate::errors::FnisError;

/// The necessary information for creating a single FNIS mod as a d_merge patch for hkx.
/// # Note
/// This is derived by considering the information necessary to generate the Borrowed Nemesis patch after parsing the list.
#[derive(Debug)]
pub struct OwnedFnisInjection {
    /// # Format
    /// `<skyrim_data_dir>/meshes/<base_dir>/<fnis_namespace>/animations`
    ///
    /// # Example
    /// `D:/STEAM/steamapps/common/Skyrim Special Edition/Data/meshes/actors/character/FNISZoo/animations`
    ///
    /// # Where is it used?
    /// The base directory used for converting FNIS animation files to the target HKX format (LE/SE).
    ///
    /// This path defines the starting point for automatic FNIS → HKX conversion.
    ///
    /// Conversion flow:
    ///
    /// ```text
    /// (this path)
    ///    ↓ join
    /// <FNIS file path>
    ///    ↓ canonicalize
    /// <absolute HKX source path>
    ///    ↓ convert
    /// <output_dir>/meshes/<...>/converted.hkx
    /// ```
    pub(crate) animations_mod_dir: PathBuf,

    /// Information required for patch generation, such as actor names(e.g. `character`, `dragon`, `dog`)
    /// and behavior file paths
    pub(crate) behavior_entry: &'static BehaviorEntry,

    /// Primarily used for generating havok class IDs(XML name attribute). e.g. `#namespace$1` (The value must be unique.)
    ///
    /// In Nemesis, it is called `mod_code`.
    /// - `<namespace>` under `meshes\actors\character\animations\<namespace>\`.
    pub(crate) namespace: String,

    /// The index of the `paths` in the `behavior_merge::behavior_gen` passed from the GUI is the priority, and that is passed.
    pub(crate) priority: usize,

    /// The contents of the FNIS list.txt files in this namespace.
    ///
    /// # About duplicated list
    /// When animations for dog and wolf exist simultaneously in the same path, multiple List.txt files may exist at the same level,
    /// but they should be processed separately.
    /// - e.g. `FNIS Zoo 5.0.1/Meshes/actors/canine/animations/FNISZoo/FNIS_FNISZoo_{dog|wolf}_List.txt`
    pub(crate) list_content: String,

    /// Relative path to the behavior file.
    ///
    /// NOTE: To ensure Skyrim reads the game, use `\` regardless of the OS.
    ///
    /// e.g., `Behaviors\FNIS_FNISFlyer_Behavior.hkx`
    ///
    /// # Why is this necessary?
    ///
    /// This path is used when registering the behavior in the generated
    /// `hkbBehaviorReferenceGenerator.behaviorName`.
    ///
    /// Steps:
    /// 1. Set the `generator` field in each created `hkbStateMachineStateInfo`
    ///    to the generator's index.
    /// 2. Set the `stateId` field to the hashed version of this string.
    /// 3. Push the state info index into `hkbStateMachine.states` so that
    ///    vanilla HKX recognizes the behavior.
    pub behavior_path: String,

    /// Every time an XML C++ root class is added, a sequential number must be generated.
    ///
    /// However, `d_merge_serde_hkx` has been extended to allow direct use of Nemesis variables
    /// (which use 1-based indexing and have the format `#<mod_code>$<index>`) as indices.
    ///
    /// Therefore, a counter is established per mod to prevent ID duplication.
    ///
    /// # Intended additional pattern
    /// Note that the actual code uses XML that has been further converted to JSON.
    /// ```xml
    /// <!-- Add new class (current_class_index:1) -->
    /// <hkobject name="#FNIS_Flyer$1" class="hkbStateMachine" signature="0x816c1dcb">...</hkobject>
    ///
    /// <!-- increment index & Add new class again (current_class_index:2) -->
    /// <hkobject name="#FNIS_Flyer$2" class="hkbStateMachine" signature="0x816c1dcb">...</hkobject>
    /// ```
    current_class_index: AtomicUsize,
    /// New ID for adding a patch to the new `animationdatasinglefile.txt`
    current_anim_data_index: AtomicUsize,

    /// New ID for adding a patch to the new `animationsetdatasinglefile.txt`
    current_anim_set_index: AtomicUsize,

    /// What the patches generated from this mod borrow, and is not in its list: see [`Self::keep`].
    generated_text: StrArena,
}

impl OwnedFnisInjection {
    /// All indexes start from 1: the Nemesis variables they stand for are 1-based.
    pub(crate) fn new(
        animations_mod_dir: PathBuf,
        behavior_entry: &'static BehaviorEntry,
        namespace: String,
        priority: usize,
        list_content: String,
        behavior_path: String,
    ) -> Self {
        Self {
            animations_mod_dir,
            behavior_entry,
            namespace,
            priority,
            list_content,
            behavior_path,
            current_class_index: AtomicUsize::new(1),
            current_anim_data_index: AtomicUsize::new(1),
            current_anim_set_index: AtomicUsize::new(1),
            generated_text: StrArena::new(),
        }
    }

    /// The mod of a list that was read. `animations_mod_dir`: see [`Self::animations_mod_dir`].
    pub(super) fn of_list(
        animations_mod_dir: PathBuf,
        behavior_entry: &'static BehaviorEntry,
        namespace: &str,
        priority: usize,
        list_content: String,
    ) -> Self {
        // NOTE: This relative path uses `\` as the path separator for the game to read it.
        // e.g. `behaviors wolf\FNIS_FNISZoo_wolf_Behavior.hkx`
        let behavior_path =
            format!("{}\\{}", behavior_entry.behaviors_dir(), behavior_file_name(behavior_entry, namespace));
        let new =
            Self::new(animations_mod_dir, behavior_entry, namespace.to_owned(), priority, list_content, behavior_path);

        #[cfg(feature = "tracing")]
        if let Ok((path, _)) = new.to_behavior_path()
            && !path.exists()
        {
            tracing::warn!(
                "FNIS behavior file not found: {}. \
                Note: MO2 virtual filesystem may cause false negatives in fs::exists().",
                path.display()
            );
        }
        new
    }

    /// What comes later wins. The path and the creature make it unique: two directories can have one
    /// namespace (so one priority), and one directory can have the lists of two creatures.
    pub(crate) fn load_order(&self) -> (usize, &Path, &str) {
        (self.priority, &self.animations_mod_dir, self.behavior_entry.behavior_object)
    }

    /// Returns relative `meshes/.../FNIS_*_List.txt` path.
    /// - Humanoid: `meshes/{base_dir}/animations/{namespace}/FNIS_{namespace}_List.txt`
    /// - Creature: `meshes/{base_dir}/animations/{namespace}/FNIS_{namespace}_{behavior_object}_List.txt`
    pub(crate) fn to_list_path(&self) -> PathBuf {
        let Self { behavior_entry, namespace, .. } = self;
        let mut path = stdx::path::joined(Path::new("meshes"), &[behavior_entry.base_dir, "animations", namespace]);
        path.push(list_file_name(behavior_entry, namespace));
        path
    }

    /// Return information for conversion
    ///
    /// Returns (
    ///  input_path: `<skyrim data dir>/meshes/actors/character/behavior/FNIS_<namespace>_Behavior.hkx`,
    ///  inner path for output: `meshes/actors/character/behavior/FNIS_<namespace>_Behavior.hkx`
    /// )
    pub(crate) fn to_behavior_path(&self) -> Result<(PathBuf, PathBuf), FnisError> {
        let Self { animations_mod_dir, behavior_entry, namespace, .. } = self;

        // e.g. ../meshes/actors/canine
        let parent_dir = animations_mod_dir
            .parent()
            .and_then(|p| p.parent())
            .ok_or_else(|| FnisError::BehaviorParentMissing { animations_mod_dir: animations_mod_dir.clone() })?;

        // e.g., `behaviors/FNIS_{namespace}_Behavior.hkx`
        let behavior_path =
            Path::new(behavior_entry.behaviors_dir()).join(behavior_file_name(behavior_entry, namespace));
        let inner_path = stdx::path::joined(Path::new("meshes"), &[behavior_entry.base_dir]).join(&behavior_path);

        Ok((parent_dir.join(behavior_path), inner_path))
    }

    /// Increments the index and returns the full `name` attribute
    /// string in Nemesis format: `#<mod_code>$<index>`.
    ///
    /// # Example
    /// ```ignore
    /// let inj = OwnedFnisInjection { current_class_index: AtomicUsize::new(0), mod_code: "FNIS_Flyer".into() };
    /// assert_eq!(inj.next_class_name_attribute(), "#FNIS_Flyer$1");
    /// assert_eq!(inj.next_class_name_attribute(), "#FNIS_Flyer$2");
    /// ```
    ///
    /// # Note
    /// Don't call this from a parallel iterator: the numbers would differ from run to run, and with them
    /// the generated output.
    pub(crate) fn next_class_name_attribute(&self) -> &str {
        let idx = &self.current_class_index.fetch_add(1, Ordering::Acquire);
        self.keep(format!("#{}${idx}", self.namespace))
    }

    /// Keeps generated text for as long as this mod, for the patches to borrow it instead of copying it.
    ///
    /// Only for what is used in more than one place: otherwise the patch can own it.
    pub(crate) fn keep(&self, text: String) -> &str {
        self.generated_text.keep(text)
    }

    /// Returns a new ID for adding a patch to the new `animationdatasinglefile.txt`.
    /// - `#FNIS_{namespace}${idx}`
    pub(crate) fn next_anim_data_id(&self) -> &str {
        let idx = &self.current_anim_data_index.fetch_add(1, Ordering::Acquire);
        self.keep(format!("#FNIS_{}${idx}", self.namespace))
    }

    /// Returns a new ID for adding a patch to the new `animationsetdatasinglefile.txt`.
    pub(crate) fn next_anim_set_id(&self) -> usize {
        self.current_anim_set_index.fetch_add(1, Ordering::Acquire)
    }
}

/// The list of a mod for one behavior: `FNIS_<namespace>_List.txt`, or `FNIS_<namespace>_<creature>_List.txt`.
///
/// e.g. `FNIS_FNISZoo_wolf_List.txt` in `meshes/actors/canine/animations/FNISZoo`.
pub(crate) fn list_file_name(behavior_entry: &BehaviorEntry, namespace: &str) -> String {
    match behavior_entry.is_humanoid() {
        true => format!("FNIS_{namespace}_List.txt"),
        false => format!("FNIS_{namespace}_{}_List.txt", behavior_entry.behavior_object),
    }
}

/// The behavior of a mod: `FNIS_<namespace>_Behavior.hkx`, or `FNIS_<namespace>_<creature>_Behavior.hkx`.
fn behavior_file_name(behavior_entry: &BehaviorEntry, namespace: &str) -> String {
    match behavior_entry.is_humanoid() {
        true => format!("FNIS_{namespace}_Behavior.hkx"),
        false => format!("FNIS_{namespace}_{}_Behavior.hkx", behavior_entry.behavior_object),
    }
}

/// Reads the list of a mod: see [`list_file_name`].
///
/// `animations_mod_dir`: e.g. `<skyrim data dir>/meshes/actors/character/animations/FNISFlyer`
///
/// # Errors
/// There is no such file, or it cannot be read.
pub(super) fn read_list(
    animations_mod_dir: &Path,
    behavior_entry: &BehaviorEntry,
    namespace: &str,
) -> Result<String, FnisError> {
    let path = animations_mod_dir.join(list_file_name(behavior_entry, namespace));

    // NOTE: Since there are mod files that are not UTF-8, we need to support them.
    std::fs::read(&path)
        .and_then(auto_charset::decode_to_utf8)
        .map_err(|source| FnisError::FailedReadingListFile { expected: path.display().to_string(), source })
}
