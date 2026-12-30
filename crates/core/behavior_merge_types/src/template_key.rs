use std::{borrow::Cow, path::Path};

use behavior_table::{Behavior, nemesis};
use stdx::text::{ends_with_ignore_case, starts_with_ignore_case};

/// What the merge knows a template by, as `.hkx` whatever it was named: patches of one file must meet at one key.
///
/// Templates were `.bin` files once. That name is still in the directories of mods for `Nemesis_EngineExt` (the editor
/// writes them so, for older versions of d-merge), and in what a user has hidden.
///
/// - `meshes/x/0_master.bin`, `meshes/x/0_master.xml` -> `meshes/x/0_master.hkx`
/// - `meshes/animationdatasinglefile.bin` stays: the animation data is a `.bin` as ever.
#[must_use]
pub fn hkx_name(template_name: &str) -> Cow<'_, str> {
    let stem = match template_name.rsplit_once('.') {
        Some((stem, extension)) if ["bin", "xml"].iter().any(|other| extension.eq_ignore_ascii_case(other)) => stem,
        _ => return Cow::Borrowed(template_name),
    };
    let file = stem.rsplit(['/', '\\']).next().unwrap_or(stem);
    let is_anim =
        ["animationdatasinglefile", "animationsetdatasinglefile"].iter().any(|name| file.eq_ignore_ascii_case(name));
    if is_anim { Cow::Borrowed(template_name) } else { Cow::Owned(format!("{stem}.hkx")) }
}

/// Name of the template that needs to be read.
///
/// - UTF-8 path
/// - starts_with `meshes`
/// - extension: `hkx`
/// - e.g. `meshes/actors/character/_1stperson/behaviors/0_master.hkx`
// #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)] <- Path link manual implemented.
#[derive(Clone)]
pub struct TemplateKey<'a> {
    template_name: Cow<'a, str>,
}

impl TemplateKey<'static> {
    /// From nemesis file stem. e.g. `0_master` -> `meshes/actors/character/behaviors/0_master.hkx`
    #[inline]
    #[must_use]
    pub fn from_nemesis_file(template_file_stem: &str, is_1st_person: bool) -> Option<Self> {
        nemesis::template(template_file_stem, is_1st_person).map(|template| Self::from_static(template.path))
    }

    /// The template of a behavior.
    #[inline]
    #[must_use]
    pub const fn of(behavior: &'static Behavior) -> Self {
        Self::from_static(behavior.path)
    }

    /// Of a path that is known to be right, e.g. of `behavior_table`. In a constant, it is checked at compile time.
    ///
    /// # Panics
    /// It is no path of a `.hkx` in `meshes`.
    #[inline]
    #[must_use]
    pub const fn from_static(template_name: &'static str) -> Self {
        assert!(starts_with_ignore_case(template_name, "meshes") && ends_with_ignore_case(template_name, ".hkx"));

        Self { template_name: Cow::Borrowed(template_name) }
    }
}

impl<'a> TemplateKey<'a> {
    /// new valid template key.
    /// - UTF-8 path
    /// - starts_with `meshes`
    /// - extension: `hkx`, or `bin` or `xml`, which become `hkx`: see [`hkx_name`]
    ///
    /// Otherwise [`Option::None`]
    #[inline]
    #[must_use]
    pub fn new(template_name: Cow<'a, str>) -> Option<Self> {
        let template_name = match hkx_name(&template_name) {
            Cow::Owned(renamed) => Cow::Owned(renamed),
            Cow::Borrowed(_) => template_name,
        };
        let is_valid =
            starts_with_ignore_case(&template_name, "meshes") && ends_with_ignore_case(&template_name, ".hkx");
        is_valid.then_some(Self { template_name })
    }

    /// As utf-8
    #[inline]
    pub fn as_str(&self) -> &str {
        self.template_name.as_ref()
    }

    /// Get inner `meshes` path.
    /// - e.g. `meshes/actors/character/_1stperson/behaviors/0_master.hkx`
    #[inline]
    pub fn as_meshes_inner_path(&self) -> &Path {
        Path::new(self.template_name.as_ref())
    }

    // HACK: This is hack.
    /// This template has event names ` iState_NPCSneaking`(has space prefix) and `iState_NPCSneaking`(non space prefix). If duplicates are removed,
    /// the referenced targets will become misaligned.
    ///
    /// This is a check function to prevent that.
    ///
    /// # Note
    /// Vanilla Skyrim is configured this way. Removing duplicates causes NPCs to become immobile when casting spells.
    #[allow(unused)]
    pub(crate) fn has_duplicate_event_names(&self) -> bool {
        matches!(
            self.as_str(),
            "meshes/actors/character/_1stperson/behaviors/magicbehavior.hkx"
                | "meshes/actors/character/_1stperson/behaviors/magicmountedbehavior.hkx"
                | "meshes/actors/character/behaviors/magicbehavior.hkx"
                | "meshes/actors/character/behaviors/magicmountedbehavior.hkx"
        )
    }
}

/* --- Path-like trait impls --- */

impl<'a> AsRef<Path> for TemplateKey<'a> {
    #[inline]
    fn as_ref(&self) -> &Path {
        self.as_meshes_inner_path()
    }
}

impl<'a> core::borrow::Borrow<Path> for TemplateKey<'a> {
    #[inline]
    fn borrow(&self) -> &Path {
        self.as_meshes_inner_path()
    }
}

impl<'a> std::ops::Deref for TemplateKey<'a> {
    type Target = Path;
    #[inline]
    fn deref(&self) -> &Path {
        self.as_meshes_inner_path()
    }
}

/* Debug: delegate to Path's Debug so the output matches `&Path` derived Debug */
impl core::fmt::Debug for TemplateKey<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_meshes_inner_path(), f)
    }
}

/* Display: pretty print like a Path */
impl core::fmt::Display for TemplateKey<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.as_meshes_inner_path().display())
    }
}

/* Equality comparisons: behave like Path comparisons */
impl<'a, 'b> PartialEq<TemplateKey<'b>> for TemplateKey<'a> {
    #[inline]
    fn eq(&self, other: &TemplateKey<'b>) -> bool {
        self.as_meshes_inner_path() == other.as_meshes_inner_path()
    }
}

impl<'a> PartialEq<Path> for TemplateKey<'a> {
    #[inline]
    fn eq(&self, other: &Path) -> bool {
        self.as_meshes_inner_path() == other
    }
}

impl<'a> PartialEq<&Path> for TemplateKey<'a> {
    #[inline]
    fn eq(&self, other: &&Path) -> bool {
        self.as_meshes_inner_path() == *other
    }
}

impl<'a> Eq for TemplateKey<'a> {}

/* Ordering: delegate to Path ordering */
impl<'a, 'b> PartialOrd<TemplateKey<'b>> for TemplateKey<'a> {
    #[inline]
    fn partial_cmp(&self, other: &TemplateKey<'b>) -> Option<core::cmp::Ordering> {
        self.as_meshes_inner_path().partial_cmp(other.as_meshes_inner_path())
    }
}

impl<'a> Ord for TemplateKey<'a> {
    #[inline]
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.as_meshes_inner_path().cmp(other.as_meshes_inner_path())
    }
}

/* Hash: delegate to Path's Hash (so it hashes like Path would) */
impl<'a> core::hash::Hash for TemplateKey<'a> {
    #[inline]
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.as_meshes_inner_path().hash(state);
    }
}

pub const THREAD_PERSON_0_MASTER_KEY: TemplateKey<'static> = TemplateKey::of(behavior_table::MASTER);
pub const THREAD_PERSON_MT_BEHAVIOR_KEY: TemplateKey<'static> = TemplateKey::of(behavior_table::MT_BEHAVIOR);
pub const THREAD_PERSON_DEFAULTMALE_KEY: TemplateKey<'static> =
    TemplateKey::from_static("meshes/actors/character/characters/defaultmale.hkx");
pub const THREAD_PERSON_DEFAULTFEMALE_KEY: TemplateKey<'static> =
    TemplateKey::from_static("meshes/actors/character/characters female/defaultfemale.hkx");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_has_one_key_whatever_its_extension() {
        let key = |name: &'static str| TemplateKey::new(name.into());
        for name in ["hkx", "bin", "xml"].map(|extension| format!("meshes/actors/x/behaviors/x.{extension}")) {
            let key = TemplateKey::new(name.into()).unwrap();
            assert_eq!(key.as_str(), "meshes/actors/x/behaviors/x.hkx");
        }
        assert_eq!(key("meshes/actors/character/behaviors/0_master.bin"), Some(THREAD_PERSON_0_MASTER_KEY));
        assert_eq!(key("meshes/x.txt"), None);
        assert_eq!(key("actors/x.hkx"), None);
    }

    #[test]
    fn the_animation_data_is_still_a_bin() {
        for name in ["meshes/animationdatasinglefile.bin", "meshes\\AnimationSetDataSingleFile.bin"] {
            assert_eq!(hkx_name(name), name);
        }
    }
}
