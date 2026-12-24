//! `cargo xtask pr`: the commits of `main` that are not pushed yet, as one merged pull request.
//!
//! The changelog of a release has a line per commit of `main`. Merged as one, any number of small commits is
//! one line of it, and the pull request on GitHub keeps them:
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
  --dry-run  only show what would be merged";

/// The types of a title, as the changelog knows them.
const TYPES: [&str; 11] =
    ["feat", "fix", "perf", "refactor", "docs", "style", "test", "build", "ci", "chore", "revert"];

/// How often a merge is tried: right after it was made, GitHub may not know yet whether a pull request can be.
const MERGE_TRIES: usize = 5;

pub(crate) fn run(args: &[String]) -> Result {
    let (options, titles): (Vec<&str>, Vec<&str>) =
        args.iter().map(String::as_str).partition(|arg| arg.starts_with('-'));
    if let Some(unknown) = options.iter().find(|option| **option != "--dry-run") {
        return Err(format!("unknown option `{unknown}`").into());
    }

    let commits = unpushed()?;
    let title = title_of(&titles, &commits)?;
    println!("{title}");
    for subject in &commits {
        println!("  - {subject}");
    }
    if options.contains(&"--dry-run") {
        return Ok(());
    }

    merge(title, &commits)?;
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

/// The title given, or the subject of the only commit.
fn title_of<'a>(titles: &[&'a str], commits: &'a [String]) -> Result<&'a str> {
    let title = match (titles, commits) {
        ([title], _) => *title,
        ([], [only]) => only.as_str(),
        ([], _) => return Err(format!("{} commits: give the title that stands for them", commits.len()).into()),
        _ => return Err("more than one title: put it in quotes".into()),
    };
    if !is_conventional(title) {
        return Err(format!("`{title}`: a title is `type(scope): what changed`, of {}", TYPES.join(", ")).into());
    }
    Ok(title)
}

/// e.g. `feat: x`, `fix(log): x`, `perf(core)!: x`; not `Update log`
fn is_conventional(title: &str) -> bool {
    let Some((head, text)) = title.split_once(": ") else { return false };
    let head = head.strip_suffix('!').unwrap_or(head);
    let kind = match head.split_once('(') {
        Some((kind, scope)) if scope.len() > 1 && scope.ends_with(')') => kind,
        Some(_) => return false,
        None => head,
    };
    TYPES.contains(&kind) && !text.trim().is_empty()
}

/// Pushes the commits as a branch, and merges it to one commit of `origin/main`.
fn merge(title: &str, commits: &[String]) -> Result {
    let branch = format!("pr/{}", git(&["rev-parse", "--short", "HEAD"])?);
    git(&["push", "origin", &format!("HEAD:refs/heads/{branch}")])?;

    let body: String = commits.iter().map(|subject| format!("- {subject}\n")).collect();
    let url =
        cmd::output("gh", &["pr", "create", "--base", "main", "--head", &branch, "--title", title, "--body", &body])?;
    println!("{url}");

    // e.g. `https://github.com/o/r/pull/12` -> `feat: x (#12)`, which the changelog links.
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
        for title in ["feat: x", "fix(log): x", "perf(core)!: x", "feat!: a: b"] {
            assert!(is_conventional(title), "{title}");
        }
        for title in ["", "Update log", "feat:x", "feat: ", "feature: x", "fix(): x", "fix(log: x"] {
            assert!(!is_conventional(title), "{title}");
        }
    }

    #[test]
    fn one_commit_needs_no_title() {
        let commits = ["fix: a", "feat: b"].map(str::to_owned);
        assert_eq!(title_of(&[], &commits[..1]).unwrap(), "fix: a");
        assert_eq!(title_of(&["feat: c"], &commits).unwrap(), "feat: c");
        assert!(title_of(&[], &commits).is_err());
        assert!(title_of(&["feat:", "c"], &commits).is_err(), "not quoted");
    }
}
