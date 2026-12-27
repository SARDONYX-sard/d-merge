//! Checks `$order$.txt` against the files next to it. **Pandora syntax**: Nemesis has no such file.

use skyrim_anim_data::anim_data::{FileOrder, OrderDifference};

use super::{AnimDataPatch, PatchKind};
use crate::{ParserMode, errors::Error};

/// Every `$order$.txt` that does not have exactly the files of its folder.
///
/// All is written either way, only the order is not known. So [`ParserMode::Lenient`] only logs it.
///
/// `patches`: those of a folder one after another.
pub(super) fn check(patches: &[AnimDataPatch<'_>], mode: ParserMode) -> Vec<Error> {
    let folders = patches.chunk_by(|a, b| (a.target, a.id) == (b.target, b.id));
    let errors = folders.filter_map(check_folder);
    match mode {
        ParserMode::Strict => errors.collect(),
        ParserMode::Lenient => {
            errors.for_each(|_error| {
                #[cfg(feature = "tracing")]
                tracing::warn!("{_error}");
            });
            Vec::new()
        }
    }
}

fn check_folder(files: &[AnimDataPatch<'_>]) -> Option<Error> {
    let (first, order) = files.iter().find_map(|file| match &file.patch {
        PatchKind::Order(order) => Some((file, order)),
        _ => None,
    })?;
    let stems: Vec<&str> = files.iter().filter_map(|file| file.patch.file_stem()).collect();
    let difference = describe(order, &stems)?;
    Some(Error::AnimOrder { mod_id: first.id.to_owned(), target: first.target.to_owned(), difference })
}

/// None: they are the same.
fn describe(order: &FileOrder<'_>, files: &[&str]) -> Option<String> {
    let OrderDifference { missing, unlisted } = order.difference(files);
    let parts = [("not there, or with an error", missing), ("not in the order", unlisted)];

    let texts = parts.iter().filter(|(_, files)| !files.is_empty());
    let texts: Vec<String> = texts.map(|(what, files)| format!("{what}: `{}`", files.join("`, `"))).collect();
    (!texts.is_empty()).then(|| texts.join("; "))
}

#[cfg(test)]
mod tests {
    use skyrim_anim_data::anim_data::Motion;

    use super::*;

    #[test]
    fn a_difference_is_an_error_only_in_strict() {
        let file = |target, patch| AnimDataPatch { target, id: "m", priority: 0, patch };
        let motion = |clip_id| PatchKind::PutMotion { clip_id, motion: Motion::default() };
        let patches = [
            file("Right", PatchKind::Order(FileOrder::parse("1.txt\n0.txt"))),
            file("Right", motion("0")),
            file("Right", motion("1")),
            file("Without", motion("5")),
            file("Wrong", PatchKind::Order(FileOrder::parse("0.txt\n2.txt"))),
            file("Wrong", motion("0")),
            file("Wrong", motion("1")),
        ];

        let errors: Vec<String> = check(&patches, ParserMode::Strict).iter().map(ToString::to_string).collect();
        assert_eq!(
            errors,
            [
                "[Animation data Error] m:\n`$order$.txt` (Pandora syntax) of `Wrong`: not there, or with an error: `2`; not in the order: `1`"
            ]
        );
        assert!(check(&patches, ParserMode::Lenient).is_empty());
    }
}
