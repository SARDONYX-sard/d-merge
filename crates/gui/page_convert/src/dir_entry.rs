//! The files under a directory that can be converted, as a tree.

use std::{fs, io, path::Path};

use rayon::prelude::*;

/// A file or directory of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DirEntry {
    /// e.g. `C:/mod/meshes/a.hkx`
    pub(crate) path: String,
    /// e.g. `a.hkx`
    pub(crate) name: String,
    /// `None`: a file.
    pub(crate) children: Option<Vec<Self>>,
}

impl DirEntry {
    /// Lists the files that can be converted under `root`. Directories without any of them are left out, and so are
    /// those that cannot be read: the user sees what is listed, and picks from that.
    ///
    /// # Errors
    /// `root` itself could not be read.
    pub(crate) fn load(root: &Path) -> io::Result<Self> {
        Ok(Self::new(root, Some(children_of(root)?)))
    }

    fn new(path: &Path, children: Option<Vec<Self>>) -> Self {
        // e.g. `C:/` has no name.
        let name = path.file_name().unwrap_or(path.as_os_str());
        Self { path: path.to_string_lossy().into_owned(), name: name.to_string_lossy().into_owned(), children }
    }
}

/// Reads the directories in parallel: a mod may have thousands of files.
fn children_of(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.flatten().collect();
    let children = entries.par_iter().filter_map(|entry| {
        let path = entry.path();
        if !is_dir(entry) {
            return crate::is_input_file(&path).then(|| DirEntry::new(&path, None));
        }
        let children = children_of(&path).ok().filter(|children| !children.is_empty())?;
        Some(DirEntry::new(&path, Some(children)))
    });
    Ok(children.collect())
}

/// The listing says it, except for a link: only then the disk is asked again.
fn is_dir(entry: &fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if !kind.is_symlink() => kind.is_dir(),
        _ => entry.path().is_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_converted_is_listed() {
        let root = std::env::temp_dir().join(format!("page_convert_tree_{}", std::process::id()));
        for (dir, file) in [("a/b", "walk.HKX"), ("a", "readme.txt"), ("textures", "a.dds")] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(file), "").unwrap();
        }
        let tree = DirEntry::load(&root).unwrap();
        let empty = DirEntry::load(&root.join("textures")).unwrap();
        fs::remove_dir_all(&root).unwrap();

        let (a, b) = (root.join("a"), root.join("a").join("b"));
        let file = DirEntry::new(&b.join("walk.HKX"), None);
        let expected = DirEntry::new(&a, Some(vec![DirEntry::new(&b, Some(vec![file]))]));
        assert_eq!(tree.children, Some(vec![expected]));
        assert_eq!(empty.children, Some(Vec::new()), "a directory, not a file");
        assert!(DirEntry::load(&root).is_err(), "it is gone");
    }
}
