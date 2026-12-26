//! The translation files, `<language>.json` in the directory of the settings ([`DEFAULT_DIR`]): finding
//! the one of a language, and seeing it change.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

use crate::{error::Error, i18n::I18nMap};

/// The language setting that follows the OS.
pub const SYSTEM: &str = "system";

/// English is in the exe: see [`crate::i18n::I18nKey`].
pub const ENGLISH: &str = "en";

/// Where the translations are unless the settings tell another directory: next to the settings file.
pub const DEFAULT_DIR: &str = "./.d_merge/locales";

/// How often, in seconds, the file in use is checked for changes.
const CHECK_SECONDS: f64 = 1.0;

/// The language of the OS as a BCP-47 tag. e.g. `ja-JP`
pub fn system_language() -> &'static str {
    static LANGUAGE: LazyLock<String> =
        LazyLock::new(|| sys_locale::get_locale().unwrap_or_else(|| ENGLISH.to_owned()));
    &LANGUAGE
}

/// Where to look for translations, the first one first: `i18n_dir` of the settings ([`DEFAULT_DIR`] if
/// it is empty), and for an exe cargo built the `locales` of the source tree.
pub fn dirs(i18n_dir: &str) -> Vec<PathBuf> {
    let chosen = if i18n_dir.is_empty() { DEFAULT_DIR } else { i18n_dir };
    let source_tree = std::env::current_exe().ok().as_deref().and_then(source_tree_dir);
    std::iter::once(PathBuf::from(chosen)).chain(source_tree).collect()
}

/// `locales` of the repository, for an exe in `target/<profile>/`.
fn source_tree_dir(exe: &Path) -> Option<PathBuf> {
    let target = exe.parent()?.parent().filter(|dir| dir.ends_with("target"))?;
    Some(target.with_file_name("locales"))
}

/// The languages to choose from: English, then those with a file in `dirs`.
pub fn languages(dirs: &[PathBuf]) -> Vec<String> {
    let mut found: Vec<String> = dirs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
        .filter(|language| language != ENGLISH)
        .collect();
    found.sort();
    found.dedup();
    found.insert(0, ENGLISH.to_owned());
    found
}

/// The translation file in use, to see it change.
#[derive(Debug, Clone)]
pub struct LocaleFile {
    path: PathBuf,
    modified: Option<SystemTime>,
    checked_at: f64,
}

impl LocaleFile {
    /// The file of `language` (a tag or [`SYSTEM`]) in `dirs`: the tag as it is, then without its last
    /// parts. e.g. `ja-JP` -> `ja-JP.json`, `ja.json`. [`None`]: English.
    #[must_use]
    pub fn find(dirs: &[PathBuf], language: &str) -> Option<Self> {
        let mut tag = if language == SYSTEM { system_language() } else { language };
        while !tag.is_empty() && !tag.eq_ignore_ascii_case(ENGLISH) {
            let file = format!("{tag}.json");
            if let Some(path) = dirs.iter().map(|dir| dir.join(&file)).find(|path| path.is_file()) {
                let modified = modified(&path);
                return Some(Self { path, modified, checked_at: 0.0 });
            }
            tag = tag.rsplit_once(['-', '_']).map_or("", |(base, _)| base);
        }
        None
    }

    #[inline]
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// # Errors
    /// The file can't be read or is no translation.
    pub fn read(&self) -> Result<I18nMap, Error> {
        I18nMap::load(&self.path)
    }

    /// Whether the file changed since the last call (looked at once a second). `now`: seconds of any
    /// clock that goes on.
    pub fn changed(&mut self, now: f64) -> bool {
        if now - self.checked_at < CHECK_SECONDS {
            return false;
        }
        self.checked_at = now;
        let modified = modified(&self.path);
        std::mem::replace(&mut self.modified, modified) != modified
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::i18n::I18nKey;

    /// A `locales` directory with these files, removed at the end of the test.
    struct Locales(PathBuf);

    impl Locales {
        fn new(test: &str, files: &[&str]) -> Self {
            let dir = std::env::temp_dir().join(format!("d_merge_locale_{test}_{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for file in files {
                std::fs::write(dir.join(file), format!(r#"{{ "add_button": "{file}" }}"#)).unwrap();
            }
            Self(dir)
        }

        fn found(&self, language: &str) -> Option<String> {
            let file = LocaleFile::find(std::slice::from_ref(&self.0), language)?;
            Some(file.path().file_name()?.to_str()?.to_owned())
        }
    }

    impl Drop for Locales {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_language_falls_back_to_its_base_and_then_to_english() {
        let locales = Locales::new("find", &["ja.json", "zh-Hant.json", "pt-BR.json", "readme.md"]);
        assert_eq!(locales.found("ja").as_deref(), Some("ja.json"));
        assert_eq!(locales.found("ja-JP").as_deref(), Some("ja.json"));
        assert_eq!(locales.found("zh-Hant-TW").as_deref(), Some("zh-Hant.json"));
        assert_eq!(locales.found("pt-BR").as_deref(), Some("pt-BR.json"));
        for english in ["en", "en-US", "fr-FR", "pt-PT", ""] {
            assert_eq!(locales.found(english), None, "{english}");
        }
        assert_eq!(languages(std::slice::from_ref(&locales.0)), ["en", "ja", "pt-BR", "zh-Hant"]);
        assert_eq!(locales.found(SYSTEM), locales.found(system_language()));
    }

    #[test]
    fn an_edited_file_is_seen_once() {
        let locales = Locales::new("edit", &["ja.json"]);
        let mut file = LocaleFile::find(std::slice::from_ref(&locales.0), "ja").unwrap();
        assert_eq!(file.read().unwrap().t(I18nKey::AddButton), "ja.json");
        assert!(!file.changed(10.0));

        std::fs::write(file.path(), r#"{ "add_button": "edited" }"#).unwrap();
        // The file system may not tell the two writes apart.
        let later = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(file.path()).unwrap().set_modified(later).unwrap();
        assert!(!file.changed(10.5), "once a second");
        assert!(file.changed(11.5));
        assert!(!file.changed(13.0));
        assert_eq!(file.read().unwrap().t(I18nKey::AddButton), "edited");
    }

    #[test]
    fn an_exe_of_cargo_uses_the_source_tree_too() {
        assert_eq!(source_tree_dir(Path::new("mods/d_merge/d_merge.exe")), None);
        assert_eq!(source_tree_dir(Path::new("repo/target/debug/d_merge.exe")), Some("repo/locales".into()));
    }

    #[test]
    fn the_directory_of_the_settings_comes_first() {
        assert_eq!(dirs("D:/my/locales")[0], Path::new("D:/my/locales"));
        assert_eq!(dirs("")[0], Path::new(DEFAULT_DIR));
    }
}
