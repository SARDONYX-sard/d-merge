//! The objects of a template, borrowed from its text.
//!
//! A template is large (`1hm_behavior`: about 4,800 objects), and a work opens many. So its text is there once, and
//! an object is only where in it its parts are:
//!
//! ```text
//! text      <hkobject name="#0106" class="hkbClipGenerator" ..>
//!                           └id─┘         └───class──────┘        ..<hkparam name="name">Walk</hkparam>
//! spans     { id: 16..21, class: 30..46, name: .., text: 0..300 }
//! index     "#0106" -> 0, without the id: it is compared with that of the span
//! ```

use std::hash::BuildHasher as _;

use hashbrown::HashTable;
use nemesis_diff::{XmlObject, objects};

/// An object of a [`Template`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateObject<'a> {
    /// e.g. `#0106`
    pub id: &'a str,
    /// e.g. `hkbClipGenerator`. Of an anim set, its project: `DefaultMaleData~DefaultMale`
    pub class: &'a str,
    /// Its `name` field, if any (e.g. `GetUpModList`), for the list and the filter.
    pub name: &'a str,
    pub text: &'a str,
}

/// See the module docs.
#[derive(Debug, Clone, Default)]
pub struct Template {
    text: String,
    objects: Vec<Spans>,
    /// Positions in `objects`, by the hash of the id. The lookups run for every object in several places, so a scan
    /// of `objects` each time would be quadratic.
    index: HashTable<u32>,
    hasher: fast_hash::RandomState,
}

/// Where the parts of an object are in the text.
#[derive(Debug, Clone, Copy)]
struct Spans {
    id: Span,
    class: Span,
    name: Span,
    text: Span,
}

/// `u32`: half the size, and no template is near 4 GiB.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: u32,
    end: u32,
}

impl Span {
    /// Where `part`, a part of `whole`, is in it. An empty part can be from anywhere.
    fn of(part: &str, whole: &str) -> Self {
        if part.is_empty() {
            return Self::new(0, 0);
        }
        let start = part.as_ptr().addr().wrapping_sub(whole.as_ptr().addr());
        debug_assert!(whole.get(start..start.saturating_add(part.len())).is_some(), "not a part of the text");
        Self::new(start, part.len())
    }

    #[expect(clippy::cast_possible_truncation, reason = "far less than 4 GiB")]
    const fn new(start: usize, len: usize) -> Self {
        Self { start: start as u32, end: start.saturating_add(len) as u32 }
    }

    fn in_text(self, text: &str) -> &str {
        &text[self.start as usize..self.end as usize]
    }
}

impl Spans {
    fn in_text(self, text: &str) -> TemplateObject<'_> {
        TemplateObject {
            id: self.id.in_text(text),
            class: self.class.in_text(text),
            name: self.name.in_text(text),
            text: self.text.in_text(text),
        }
    }
}

impl Template {
    /// The objects of the XML of a behavior.
    pub fn from_xml(mut xml: String) -> Self {
        xml.shrink_to_fit();
        let spans = |object: XmlObject<'_>| Spans {
            id: Span::of(object.id, &xml),
            class: Span::of(object.class, &xml),
            name: Span::of(name_of(object.text), &xml),
            text: Span::of(object.text, &xml),
        };
        let objects: Vec<_> = objects(&xml).into_iter().map(spans).collect();

        let mut template = Self { text: xml, ..Self::default() };
        template.index.reserve(objects.len(), |_| 0); // empty: nothing is hashed again
        for spans in objects {
            template.insert(spans);
        }
        template
    }

    /// Adds an object that is not in the XML of a behavior: animation data.
    pub fn push(&mut self, object: TemplateObject<'_>) {
        let mut add = |part: &str| {
            let start = self.text.len();
            self.text.push_str(part);
            Span::new(start, part.len())
        };
        let spans =
            Spans { id: add(object.id), class: add(object.class), name: add(object.name), text: add(object.text) };
        self.insert(spans);
    }

    /// After the last [`Self::push`] of many.
    pub fn shrink_to_fit(&mut self) {
        self.text.shrink_to_fit();
        self.objects.shrink_to_fit();
    }

    /// The last one of an id is found, if there is more than one.
    fn insert(&mut self, spans: Spans) {
        #[expect(clippy::cast_possible_truncation, reason = "far fewer than 4 billion objects")]
        let position = self.objects.len() as u32;
        self.objects.push(spans);

        let Self { text, objects, index, hasher } = self;
        let id_at = |position: u32| objects[position as usize].id.in_text(text);
        let id = id_at(position);
        let entry =
            index.entry(hasher.hash_one(id), |&other| id_at(other) == id, |&other| hasher.hash_one(id_at(other)));
        entry.insert(position);
    }

    pub fn get(&self, id: &str) -> Option<TemplateObject<'_>> {
        let object_at = |position: u32| self.objects[position as usize].in_text(&self.text);
        let found = self.index.find(self.hasher.hash_one(id), |&position| object_at(position).id == id);
        found.map(|&position| object_at(position))
    }

    /// In the order of the file.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = TemplateObject<'_>> {
        self.objects.iter().map(|spans| spans.in_text(&self.text))
    }
}

/// `..<hkparam name="name">GetUpModList</hkparam>..` -> `GetUpModList`. None: an empty part of `object`.
fn name_of(object: &str) -> &str {
    object
        .split_once("<hkparam name=\"name\">")
        .and_then(|(_, rest)| rest.split_once("</hkparam>"))
        .map_or(&object[..0], |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<hksection name=\"__data__\">\n\t<hkobject name=\"#0106\" class=\"hkbClipGenerator\">\n\t\t\
                       <hkparam name=\"name\">Walk</hkparam>\n\t</hkobject>\n\t<hkobject name=\"#0107\" \
                       class=\"hkbBlendingTransitionEffect\">\n\t</hkobject>\n</hksection>\n";

    #[test]
    fn objects_are_parts_of_the_text() {
        let template = Template::from_xml(XML.to_owned());
        let clip = template.get("#0106").unwrap();
        assert_eq!((clip.id, clip.class, clip.name), ("#0106", "hkbClipGenerator", "Walk"));
        assert!(clip.text.starts_with("\t<hkobject name=\"#0106\"") && clip.text.ends_with("\t</hkobject>\n"));

        assert_eq!(template.get("#0107").map(|object| object.name), Some(""));
        assert_eq!(template.get("#0108"), None);
        assert!(template.iter().map(|object| object.id).eq(["#0106", "#0107"]));
    }

    const fn set<'a>(id: &'a str, text: &'a str) -> TemplateObject<'a> {
        TemplateObject { id, class: "Bear~Bear", name: "FullBody.txt", text }
    }

    #[test]
    fn animation_data_is_added() {
        let mut template = Template::default();
        for at in 0..100 {
            let id = format!("Bear~Bear/{at}.txt");
            template.push(set(&id, "V3\n"));
        }
        template.push(set("Bear~Bear/7.txt", "new\n"));

        assert_eq!(template.get("Bear~Bear/99.txt"), Some(set("Bear~Bear/99.txt", "V3\n")));
        assert_eq!(template.get("Bear~Bear/7.txt").map(|set| set.text), Some("new\n"), "the last one");
        assert_eq!(template.iter().len(), 101);
    }
}
