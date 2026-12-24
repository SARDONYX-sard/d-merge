//! A template that several works have open is in memory once.
//!
//! The user patch and the work in the editor mostly change the same behaviors (`0_master`, `1hm_behavior`, ...), whose
//! templates are megabytes each and take the longest of what opening a work does.
//!
//! ```text
//! user patch ──┐
//!              ├─ Arc<Template>  0_master.hkx      <- OPEN: Weak, so it goes with the last work that has it
//! editor     ──┘
//! ```

use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError, Weak},
    time::SystemTime,
};

use fast_hash::HashMap;

use super::template::Template;

static OPEN: LazyLock<Mutex<HashMap<PathBuf, Open>>> = LazyLock::new(Mutex::default);

#[derive(Debug)]
struct Open {
    stamp: Stamp,
    template: Weak<Template>,
}

/// Tells whether a file is still the one that was read: templates can be generated again while a work is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self { modified: metadata.modified().ok(), len: metadata.len() })
    }
}

/// The template at `path`: the one another work has open, or what `read` makes of the file.
///
/// # Errors
/// That of `read`.
pub(super) fn template(path: &Path, read: impl FnOnce() -> Result<Template, String>) -> Result<Arc<Template>, String> {
    // Before it is read: if it is written meanwhile, the next one to open it reads it again.
    let Some(stamp) = Stamp::of(path) else { return read().map(Arc::new) };
    if let Some(template) = find(path, stamp) {
        return Ok(template);
    }

    // Not while the table is locked: the behaviors of a work are read at the same time.
    let template = Arc::new(read()?);
    keep(path, Open { stamp, template: Arc::downgrade(&template) });
    Ok(template)
}

/// Also forgets the ones that no work has open any more.
fn keep(path: &Path, template: Open) {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    open.retain(|_, open| open.template.strong_count() > 0);
    open.insert(path.to_path_buf(), template);
}

fn find(path: &Path, stamp: Stamp) -> Option<Arc<Template>> {
    let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    open.get(path).filter(|open| open.stamp == stamp)?.template.upgrade()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::template::TemplateObject;

    fn with_object(id: &str) -> Result<Template, String> {
        let mut template = Template::default();
        template.push(TemplateObject { id, class: "", name: "", text: "" });
        Ok(template)
    }

    #[test]
    fn an_open_template_is_not_read_again() {
        let path = std::env::temp_dir().join(format!("d_merge_shared_template_{}.xml", std::process::id()));
        std::fs::write(&path, "1").unwrap();

        let first = template(&path, || with_object("#1")).unwrap();
        let mut second = template(&path, || Err("read again".to_owned())).unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        // What a work adds to it (animation data) is only its own.
        Arc::make_mut(&mut second).push(TemplateObject { id: "#2", class: "", name: "", text: "" });
        assert_eq!((first.iter().len(), second.iter().len()), (1, 2));

        std::fs::write(&path, "generated again").unwrap();
        let again = template(&path, || with_object("#3")).unwrap();
        assert!(again.get("#3").is_some(), "another file now");

        drop(again);
        let closed = template(&path, || with_object("#4")).unwrap();
        assert!(closed.get("#4").is_some(), "no work had it open");
        std::fs::remove_file(&path).unwrap();
    }
}
