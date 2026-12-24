//! `cargo xtask pr`: the commits of `main` that are not pushed yet, as one merged pull request.
//!
//! The changelog of a release has a line per pull request, under the heading of its label
//! (`.github/release.yml`). Any number of small commits is one line of it, and the pull request on GitHub keeps
//! them:
//!
//! ```text
//! local main:   o──a──b──c        cargo xtask pr "feat(log): show the whole log"
//! origin/main:  o──S              S: `feat(log): show the whole log (#12)`, the files as of `c`
//! ```
//!
//! No CI is waited for: `main` is checked after the merge, as after a push.

use std::{thread, time::Duration};

use crate::{
    Result,
    cmd::{self, git},
};

pub(crate) const USAGE: &str = "[<title>] [--dry-run]";
pub(crate) const HELP: &str = "\
Makes a pull request of the commits of main that are not pushed yet, merges it as one commit at once (squash,
no wait for CI), and moves the local main to it. Uncommitted changes stay.
  <title>    `type(scope): what changed`, the line of the changelog. e.g. \"feat(log): show the whole log\"
             (default, if there is only one commit: its subject)
             feat, fix and perf are in the changelog; refactor, docs, style, test, build, ci, chore and revert
             are not
  --dry-run  only show what would be merged";

/// The label of a pull request that users of the app do not notice: the changelog leaves it out.
const IGNORED: &str = "ignore-for-release";
/// The types of a title, each with its label, which is its place in the changelog.
const TYPES: [(&str, &str); 11] = [
    ("feat", "enhancement"),
    ("fix", "bug"),
    ("perf", "performance"),
    ("refactor", IGNORED),
    ("docs", IGNORED),
    ("style", IGNORED),
    ("test", IGNORED),
    ("build", IGNORED),
    ("ci", IGNORED),
    ("chore", IGNORED),
    ("revert", IGNORED),
];

/// How often a merge is tried: right after it was made, GitHub may not know yet whether a pull request can be.
const MERGE_TRIES: usize = 5;

pub(crate) fn run(args: &[String]) -> Result {
    let (options, titles): (Vec<&str>, Vec<&str>) =
        args.iter().map(String::as_str).partition(|arg| arg.starts_with('-'));
    if let Some(unknown) = options.iter().find(|option| **option != "--dry-run") {
        return Err(format!("unknown option `{unknown}`").into());
    }

    let commits = unpushed()?;
    let (title, label) = title_of(&titles, &commits)?;
    println!("{title}  [{label}]");
    for subject in &commits {
        println!("  - {subject}");
    }
    if options.contains(&"--dry-run") {
        return Ok(());
    }

    merge((title, label), &commits)?;
    move_main()
}

/// The subjects of the commits of `main` that `origin/main` does not have, the oldest first.
fn unpushed() -> Result<Vec<String>> {
    let branch = git(&["branch", "--show-current"])?;
    if branch != "main" {
        return Err(format!("on `{branch}`: the commits are taken from `main`").into());
    }
    git(&["fetch", "origin", "main"])?;
    if git(&["rev-list", "--count", "HEAD..origin/main"])? != "0" {
        return Err("origin/main has commits that are not here: `git pull --rebase` first".into());
    }

    let subjects = git(&["log", "--reverse", "--format=%s", "origin/main..HEAD"])?;
    if subjects.is_empty() {
        return Err("nothing to merge: every commit is pushed".into());
    }
    Ok(subjects.lines().map(str::to_owned).collect())
}

/// The title given, or the subject of the only commit, and the label of its type.
fn title_of<'a>(titles: &[&'a str], commits: &'a [String]) -> Result<(&'a str, &'static str)> {
    let title = match (titles, commits) {
        ([title], _) => *title,
        ([], [only]) => only.as_str(),
        ([], _) => return Err(format!("{} commits: give the title that stands for them", commits.len()).into()),
        _ => return Err("more than one title: put it in quotes".into()),
    };
    let label = label_of(title).ok_or_else(|| {
        let types = TYPES.map(|(kind, _)| kind).join(", ");
        format!("`{title}`: a title is `type(scope): what changed`, of {types}")
    })?;
    Ok((title, label))
}

/// e.g. `feat: x` and `feat(log)!: x` -> `enhancement`; `Update log` -> `None`: not such a title
fn label_of(title: &str) -> Option<&'static str> {
    let (head, text) = title.split_once(": ")?;
    let head = head.strip_suffix('!').unwrap_or(head);
    let kind = match head.split_once('(') {
        Some((kind, scope)) if scope.len() > 1 && scope.ends_with(')') => kind,
        Some(_) => return None,
        None => head,
    };
    let (_, label) = TYPES.iter().find(|(known, _)| *known == kind && !text.trim().is_empty())?;
    Some(label)
}

/// Pushes the commits as a branch, and merges it to one commit of `origin/main`.
fn merge((title, label): (&str, &str), commits: &[String]) -> Result {
    let branch = format!("pr/{}", git(&["rev-parse", "--short", "HEAD"])?);
    git(&["push", "origin", &format!("HEAD:refs/heads/{branch}")])?;

    let body: String = commits.iter().map(|subject| format!("- {subject}\n")).collect();
    // (`--force`: it may be there already.)
    if [IGNORED, "performance"].contains(&label) {
        cmd::output("gh", &["label", "create", label, "--force", "--description", "See .github/release.yml"])?;
    }
    let mut create = vec!["pr", "create", "--base", "main", "--head", &branch];
    create.extend(["--title", title, "--body", &body, "--label", label]);
    let url = cmd::output("gh", &create)?;
    println!("{url}");

    // e.g. `https://github.com/o/r/pull/12` -> `feat: x (#12)`, as GitHub names it.
    let number = url.rsplit('/').next().unwrap_or_default();
    let subject = format!("{title} (#{number})");
    for left in (0..MERGE_TRIES).rev() {
        match cmd::output("gh", &["pr", "merge", &url, "--squash", "--subject", &subject]) {
            Ok(_) => break,
            Err(_) if left > 0 => thread::sleep(Duration::from_secs(2)),
            Err(err) => return Err(format!("{err}\nnot merged: do it at {url}, then `git pull --rebase`").into()),
        }
    }
    Ok(())
}

/// Moves the local `main` to the merged commit, which has the same files. `--keep`: uncommitted changes stay.
fn move_main() -> Result {
    git(&["fetch", "origin", "main"])?;
    if !git(&["diff", "--name-only", "HEAD", "origin/main"])?.is_empty() {
        return Err("merged, but origin/main has other changes too: `git pull --rebase`".into());
    }
    git(&["reset", "--keep", "origin/main"])?;
    println!("merged: main is at {}", git(&["rev-parse", "--short", "HEAD"])?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_a_line_of_the_changelog() {
        let labels = ["feat: x", "fix(log): x", "perf(core)!: x", "feat!: a: b", "ci: x"].map(label_of);
        let expected = ["enhancement", "bug", "performance", "enhancement", IGNORED];
        assert_eq!(labels, expected.map(Some));
        for title in ["", "Update log", "feat:x", "feat: ", "feature: x", "fix(): x", "fix(log: x"] {
            assert_eq!(label_of(title), None, "{title}");
        }
    }

    #[test]
    fn one_commit_needs_no_title() {
        let commits = ["fix: a", "feat: b"].map(str::to_owned);
        assert_eq!(title_of(&[], &commits[..1]).unwrap(), ("fix: a", "bug"));
        assert_eq!(title_of(&["feat: c"], &commits).unwrap(), ("feat: c", "enhancement"));
        assert!(title_of(&[], &commits).is_err());
        assert!(title_of(&["feat:", "c"], &commits).is_err(), "not quoted");
    }
}
