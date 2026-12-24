//! Pointer arrays are written in two ways, which mean the same:
//!
//! ```text
//! the game's hkx as XML                      a Nemesis patch
//! <hkparam name="modifiers" ..>              <hkparam name="modifiers" ..>
//!     #0105 #0107 #0104      up to 16 a line     #0105
//! </hkparam>                                     #0107
//!                                                #0104
//!                                            </hkparam>
//! ```
//!
//! Comparing one with the other line by line shows the whole array as changed. So the template is written
//! the way the text it is compared with is.

use std::borrow::Cow;

use fast_hash::{HashMap, HashSet};

use crate::{
    counted_field, has_several_pointers,
    rewrite::{Rewrite, lines_at},
    split_pointers,
};

/// An array of an object: its field, and how many arrays of that field came before.
type ArrayKey<'a> = (&'a str, usize);

/// `template` with one pointer per line in the arrays `edited` does not have several of them on a line in.
///
/// e.g., `#0105 #0107 #0104` in the template
/// - `#0105`, `#9000`, `#0104` on lines of their own in `edited`: `#0105`, `#0107`, `#0104` on lines of their own
/// - `#0105 #9000 #0104` in `edited`: as it is
pub fn laid_out_like<'a>(template: &'a str, edited: &str) -> Cow<'a, str> {
    if template == edited {
        return Cow::Borrowed(template);
    }
    let in_rows: HashSet<ArrayKey<'_>> = pointer_rows(edited).map(|(array, ..)| array).collect();

    let mut out = Rewrite::new(template);
    for (_, start, line) in pointer_rows(template).filter(|(array, ..)| !in_rows.contains(array)) {
        split_pointers(&mut out, start, line);
    }
    out.finish()
}

/// The lines that hold several pointers: the array each is in, the byte it starts at, and the line.
fn pointer_rows(text: &str) -> impl Iterator<Item = (ArrayKey<'_>, usize, &str)> {
    let mut seen: HashMap<&str, usize> = HashMap::default();
    let mut array = ("", 0);
    lines_at(text).filter_map(move |(start, line)| {
        if let Some(name) = counted_field(line) {
            let nth = seen.entry(name).or_default();
            array = (name, *nth);
            *nth = nth.saturating_add(1);
            return None;
        }
        has_several_pointers(line).then_some((array, start, line))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An object with the arrays `a` and `b`.
    fn arrays(a: &str, b: &str) -> String {
        format!(
            "<hkobject>\n\t<hkparam name=\"a\" numelements=\"3\">\n{a}\t</hkparam>\n\t<hkparam name=\"b\" numelements=\"2\">\n{b}\t</hkparam>\n</hkobject>\n"
        )
    }

    #[test]
    fn each_array_is_written_as_in_the_edited_text() {
        let template = arrays("\t\t#1 #2\n\t\t#3\n", "\t\t#4 #5\n");

        let edited = arrays("\t\t#1\n\t\t#9\n\t\t#3\n", "\t\t#4 #6\n");
        assert_eq!(laid_out_like(&template, &edited), arrays("\t\t#1\n\t\t#2\n\t\t#3\n", "\t\t#4 #5\n"));

        let edited = arrays("\t\t#1\n", "\t\t#4\n");
        assert_eq!(laid_out_like(&template, &edited), arrays("\t\t#1\n\t\t#2\n\t\t#3\n", "\t\t#4\n\t\t#5\n"));
    }

    #[test]
    fn a_template_written_alike_is_borrowed() {
        let template = arrays("\t\t#1 #2\n\t\t#3\n", "\t\t#4 #5\n");
        for edited in [template.clone(), template.replace("#2", "#9")] {
            assert!(matches!(laid_out_like(&template, &edited), Cow::Borrowed(_)));
        }
    }
}
