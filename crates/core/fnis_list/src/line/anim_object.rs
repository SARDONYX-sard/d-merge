//! The AnimObjects at the end of a line of an animation: `<AnimObject>[/<1 or 2>] ...`
//!
//! ```text
//! AnimObjectSword/1 AnimObjectAxe/2
//! ```
//!
//! `/1`, `/2`: which of two actors has it. Without it, the first. FNIS also takes it away where only one actor is.
use crate::{
    error::{Problem, Wrong},
    reader::Words,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimObject<'a> {
    /// e.g. `AnimObjectSword`
    pub name: &'a str,
    pub role: ActorRole,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActorRole {
    /// Active actor: initiates the paired animation
    #[default]
    Active,
    /// Passive actor: receives the paired animation
    Passive,
}

/// The rest of the line: at least one with `-o`, else none. e.g. `AnimObjectBread AnimObjectTankard`
///
/// `into`: what to keep of each.
pub(crate) fn read_objects<'a, T>(
    words: &mut Words<'a>,
    has_objects: bool,
    into: impl Fn(AnimObject<'a>) -> T,
) -> Result<Vec<T>, Wrong<'a>> {
    if !has_objects {
        words.expect_end(Problem::ObjectWithoutOption)?;
        return Ok(vec![]);
    }

    let mut objects = vec![into(read_object(words.expect(Problem::MissingObject)?)?)];
    while let Some(word) = words.next_word() {
        objects.push(into(read_object(word)?));
    }
    Ok(objects)
}

/// e.g. `AnimObjectSword/2`
///
/// As FNIS, only a `/` before the last char counts: any other is part of the name.
fn read_object(word: &str) -> Result<AnimObject<'_>, Wrong<'_>> {
    let suffix = word.len().checked_sub("/1".len()).and_then(|name_len| word.split_at_checked(name_len));
    match suffix {
        Some((name, "/1")) if !name.is_empty() => Ok(AnimObject { name, role: ActorRole::Active }),
        Some((name, "/2")) if !name.is_empty() => Ok(AnimObject { name, role: ActorRole::Passive }),
        Some((_, actor)) if actor.starts_with('/') => Err(Problem::ObjectActor.at(word)),
        _ => Ok(AnimObject { name: word, role: ActorRole::Active }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_is_of_the_first_actor_unless_it_says_so() {
        for (word, name, role) in [
            ("AnimObjectSword", "AnimObjectSword", ActorRole::Active),
            ("AnimObjectSword/1", "AnimObjectSword", ActorRole::Active),
            ("AnimObjectSword/2", "AnimObjectSword", ActorRole::Passive),
            ("Mod/Sword", "Mod/Sword", ActorRole::Active),
            ("X", "X", ActorRole::Active),
        ] {
            assert_eq!(read_object(word), Ok(AnimObject { name, role }));
        }
        for wrong in ["AnimObjectSword/3", "/2"] {
            assert_eq!(read_object(wrong), Err(Problem::ObjectActor.at(wrong)));
        }
    }
}
