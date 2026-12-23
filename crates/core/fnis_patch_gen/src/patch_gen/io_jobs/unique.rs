//! Leaves one job for each output file.
use std::{
    hash::{Hash, Hasher},
    path::Path,
};

use fast_hash::HashSet;

/// Of the jobs that write the same file, keeps the last one. The order of the rest stays.
///
/// Two mod directories can hold the same namespace, e.g. two versions of XPMSE under `MO2/mods/*`. Jobs run
/// in parallel, so without this the file would come from whichever of them wrote last.
///
/// # Example
/// ```txt
/// [a/xpe0_equip.hkx -> out/equip.hkx, a/xpe0_draw.hkx -> out/draw.hkx, b/xpe0_equip.hkx -> OUT/Equip.hkx]
///                                  ↓
///                                    [a/xpe0_draw.hkx -> out/draw.hkx, b/xpe0_equip.hkx -> OUT/Equip.hkx]
/// ```
pub(super) fn keep_last_writers<T>(jobs: Vec<T>, output_path: impl Fn(&T) -> &Path) -> Vec<T> {
    let mut is_last: Vec<bool> = {
        let mut seen: HashSet<_> = HashSet::default();
        seen.reserve(jobs.len());
        jobs.iter().rev().map(|job| seen.insert(GamePath(output_path(job)))).collect()
    };
    is_last.reverse();

    jobs.into_iter().zip(is_last).filter_map(|(job, is_last)| is_last.then_some(job)).collect()
}

/// A path as the game compares it: `Meshes/A.HKX` is `meshes/a.hkx`, on every OS.
struct GamePath<'a>(&'a Path);

impl GamePath<'_> {
    fn bytes(&self) -> &[u8] {
        self.0.as_os_str().as_encoded_bytes()
    }
}

impl PartialEq for GamePath<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes().eq_ignore_ascii_case(other.bytes())
    }
}

impl Eq for GamePath<'_> {}

impl Hash for GamePath<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for byte in self.bytes() {
            state.write_u8(byte.to_ascii_lowercase());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_job_of_each_file_in_order() {
        let jobs = vec![("a", "out/equip.hkx"), ("a", "out/draw.hkx"), ("b", "OUT/Equip.hkx"), ("b", "out/idle.hkx")];

        let kept = keep_last_writers(jobs, |(_, output)| Path::new(output));

        assert_eq!(kept, [("a", "out/draw.hkx"), ("b", "OUT/Equip.hkx"), ("b", "out/idle.hkx")]);
    }
}
