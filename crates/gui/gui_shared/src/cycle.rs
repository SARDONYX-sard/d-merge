//! Going through a list with next / previous keys.

/// The place after `at` in a list of `len`, or the one before it (`forward: false`), around the ends.
/// `None`: the list is empty.
///
/// e.g. of 3: `2` -> `0`; backward, `0` -> `2`
#[must_use]
pub const fn neighbor(at: usize, len: usize, forward: bool) -> Option<usize> {
    let Some(last) = len.checked_sub(1) else { return None };
    Some(match (at, forward) {
        (at, true) if at >= last => 0,
        (at, true) => at.saturating_add(1),
        (0, false) => last,
        (at, false) => at.saturating_sub(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_around_the_ends() {
        let all = |forward| [0, 1, 2].map(|at| neighbor(at, 3, forward));
        assert_eq!(all(true), [Some(1), Some(2), Some(0)]);
        assert_eq!(all(false), [Some(2), Some(0), Some(1)]);
        assert_eq!((neighbor(0, 1, true), neighbor(0, 1, false)), (Some(0), Some(0)));
        assert_eq!(neighbor(0, 0, true), None);
    }
}
