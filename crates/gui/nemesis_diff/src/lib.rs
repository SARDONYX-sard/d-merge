//! Nemesis behavior patches from a template xml and an edited copy of it.
//!
//! A Nemesis patch mod has, per behavior (e.g. `draugrbehavior/`):
//! - `#0106.txt`: a template object with the changed lines marked
//!   ```text
//!   <!-- MOD_CODE ~mymod~ OPEN -->
//!   (new lines)
//!   <!-- ORIGINAL -->
//!   (template lines; absent for a pure insertion)
//!   <!-- CLOSE -->
//!   ```
//! - `#mymod$0.txt`: a new object, as is
//!
//! # Why the template xml (not any hkx)
//! Object ids (`#0106`) are the identity Nemesis matches on. Re-serializing an hkx numbers objects
//! differently, so the edited file must be a copy of the template xml (`test_data/game/xml/templates`).
//!
//! # Normalization
//! d-merge's templates keep pointer arrays on one line (`#0105 #0109 #0107`), Nemesis' on one
//! pointer per line. Both sides are split into one pointer per line ([`normalize`]) before
//! diffing, so that each pointer is its own patch line (as Nemesis expects).

pub mod anim_set;
pub mod conflict;
pub mod details;
pub mod fields;
mod format;
mod hunks;
pub mod ids;
mod kept_array;
mod layout;
mod rewrite;
pub mod schema;
mod structure;
mod tags;
mod values;
pub mod vars;

use std::{borrow::Cow, fmt::Write as _, ops::Range};

use fast_hash::{HashMap, HashSet};
use hkx::schema::HK2010;

pub use self::{
    format::format_object,
    hunks::{Hunk, line_changes},
    kept_array::{is_in_kept_array, open_kept_arrays},
    layout::laid_out_like,
    structure::{Structure, check_structure},
    tags::Split,
    values::check_values,
};
use self::{
    hunks::{Lines, Side},
    rewrite::{Rewrite, lines_at},
    tags::one_tag_per_line,
};

/// One top-level `<hkobject name="#0106" class="..">` of a behavior xml.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlObject<'a> {
    /// e.g. `#0106`
    pub id: &'a str,
    /// e.g. `hkbModifierList`
    pub class: &'a str,
    /// From the `<hkobject` line to its `</hkobject>` line, each line ending with `\n`.
    pub text: &'a str,
    /// Byte range of `text` in the whole xml.
    pub range: Range<usize>,
}

/// The top-level objects of `xml` (the ones with a `name`), in file order.
pub fn objects(xml: &str) -> Vec<XmlObject<'_>> {
    let mut found = Vec::new();
    let mut open: Option<(usize, &str, &str, &str)> = None; // (start, indent, id, class)

    for (start, line) in lines_at(xml) {
        let end = start.saturating_add(line.len());
        let trimmed = line.trim_start();
        let indent = &line[..line.len().saturating_sub(trimmed.len())];

        match open {
            None => {
                if trimmed.starts_with("<hkobject ")
                    && let Some(id) = attribute(trimmed, "name")
                {
                    let class = attribute(trimmed, "class").unwrap_or_default();
                    open = Some((start, indent, id, class));
                }
            }
            Some((begin, open_indent, id, class)) => {
                if indent == open_indent && trimmed.trim_end() == "</hkobject>" {
                    found.push(XmlObject { id, class, text: &xml[begin..end], range: begin..end });
                    open = None;
                }
            }
        }
    }
    found
}

/// `name="#0106"` -> `#0106`
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (at, _) = tag.match_indices(name).find(|(at, _)| tag[at.saturating_add(name.len())..].starts_with("=\""))?;
    let start = at.saturating_add(name.len()).saturating_add(2);
    let len = tag[start..].find('"')?;
    Some(&tag[start..start.saturating_add(len)])
}

/// The lines of `text` as a patch has them: one tag on a line (see [`tags`]), and one pointer (same
/// indentation), without what the templates do not have. Most texts already are so, and stay borrowed.
///
/// e.g.
/// - `\t\t\t\t#0105 #0109 #0107\n` -> `\t\t\t\t#0105\n\t\t\t\t#0109\n\t\t\t\t#0107\n`
/// - `\t</hkobject> <hkobject>\n` -> `\t</hkobject>\n\t<hkobject>\n`
pub fn normalize(text: &str) -> Cow<'_, str> {
    then(one_tag_per_line(text), normalize_lines)
}

/// `rewrite` of a text that is a rewrite itself.
fn then<'a>(text: Cow<'a, str>, rewrite: impl Fn(&str) -> Cow<'_, str>) -> Cow<'a, str> {
    match text {
        Cow::Borrowed(text) => rewrite(text),
        Cow::Owned(text) => match rewrite(&text) {
            Cow::Borrowed(same) if same.len() == text.len() => Cow::Owned(text),
            changed => Cow::Owned(changed.into_owned()),
        },
    }
}

/// [`normalize`] for a text with one tag on a line.
fn normalize_lines(text: &str) -> Cow<'_, str> {
    let mut out = Rewrite::new(text);
    for (start, line) in lines_at(text) {
        let end = start.saturating_add(line.len());
        let content = line.trim_end_matches(['\n', '\r']);
        let trimmed = content.trim_start();
        if is_ignored_comment(trimmed) {
            out.remove(start..end);
            continue;
        }

        let content_end = if has_several_pointers(trimmed) {
            split_pointers(&mut out, start, line)
        } else {
            start.saturating_add(content.len())
        };
        if &text[content_end..end] != "\n" {
            out.replace(content_end..end, "\n");
        }
    }
    out.finish()
}

/// Puts each pointer of `line`, which starts at byte `start`, on a line of its own. Returns the byte the last one
/// ends at: what is behind it stays.
fn split_pointers(out: &mut Rewrite<'_>, start: usize, line: &str) -> usize {
    let indent = &line[..line.len().saturating_sub(line.trim_start().len())];
    let mut end = start;
    for (nth, pointer) in line.split_whitespace().enumerate() {
        let at = start.saturating_add(offset_in(line, pointer));
        if nth > 0 {
            out.replace(end..at, "\n");
            out.insert(at, indent);
        }
        end = at.saturating_add(pointer.len());
    }
    end
}

/// The byte `part` (a slice of `whole`) starts at in it.
pub(crate) fn offset_in(whole: &str, part: &str) -> usize {
    part.as_ptr().addr().saturating_sub(whole.as_ptr().addr())
}

/// serde-hkx's `<!-- referenceCount SERIALIZE_IGNORED -->`: not in Nemesis' templates.
fn is_ignored_comment(trimmed: &str) -> bool {
    trimmed.starts_with("<!--") && trimmed.ends_with("SERIALIZE_IGNORED -->")
}

/// e.g. `#0105 #0109`
fn has_several_pointers(trimmed: &str) -> bool {
    let mut tokens = trimmed.split_whitespace();
    let is_pointer = |token: &str| token.starts_with('#');
    tokens.next().is_some_and(is_pointer) && tokens.next().is_some_and(is_pointer) && tokens.all(is_pointer)
}

const fn open_marker(mod_code: &str) -> MarkerOpen<'_> {
    MarkerOpen(mod_code)
}

struct MarkerOpen<'a>(&'a str);

impl std::fmt::Display for MarkerOpen<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<!-- MOD_CODE ~{}~ OPEN -->", self.0)
    }
}

const ORIGINAL: &str = "<!-- ORIGINAL -->";
const CLOSE: &str = "<!-- CLOSE -->";

/// The template and the edited object as they are compared: [`normalize`]d, and with the indents and the
/// `numelements` of the template. What is left to differ is what the mod changes.
///
/// XML does not mind the white space between tags, but a diff of lines does. So the edited object is written
/// as the template is. It stays as it was typed while its tags do not close, or if the template is not
/// formatted itself: then there is no telling what its indents are.
///
/// e.g. `</hkobject> <hkobject>` of the edited object are two lines, as in the template.
pub(crate) fn sides<'a>(template: &'a str, edited: &'a str) -> (Cow<'a, str>, Cow<'a, str>) {
    let (before, edited) = (normalize(template), normalize(edited));
    if before == edited {
        return (before, edited);
    }
    // Not animation data, which comes here too: its lines are not XML, and a blank one is a value.
    let is_formatted =
        before.starts_with("\t\t<hkobject ") && format_object(&before).is_some_and(|formatted| formatted == before);
    let edited = match is_formatted.then(|| format_object(&edited)).flatten() {
        Some(formatted) => Cow::Owned(without_blank_lines(&formatted).into_owned()),
        None => edited,
    };
    let after = then(edited, |edited| align_numelements(&before, edited));
    (before, after)
}

fn without_blank_lines(text: &str) -> Cow<'_, str> {
    let mut out = Rewrite::new(text);
    for (start, line) in lines_at(text).filter(|(_, line)| line.trim().is_empty()) {
        out.remove(start..start.saturating_add(line.len()));
    }
    out.finish()
}

/// Does `edited` say the same as `template`? They may be written differently: see [`object_patch`].
///
/// e.g. `<hkobject> <hkparam name="flags">0</hkparam>` on one line, and on two: the same
#[inline]
pub fn is_unchanged(template: &str, edited: &str) -> bool {
    template == edited || {
        let (before, after) = sides(template, edited);
        before == after
    }
}

/// The `#XXXX.txt` contents for an edited template object, or `None` when nothing changed.
///
/// Only what the object says is compared, not where its lines break or how they are indented.
pub fn object_patch(mod_code: &str, template: &str, edited: &str) -> Option<String> {
    if template == edited {
        return None;
    }
    let (before, after) = sides(template, edited);
    if before == after {
        return None;
    }
    let lines = Lines::new(&before, &after);
    Some(write_patch(mod_code, &lines, &lines.hunks()))
}

/// The patch of `hunks`. See [`object_patch`].
fn write_patch(mod_code: &str, lines: &Lines<'_>, hunks: &[Hunk]) -> String {
    let Lines { before, after } = lines;
    let mut out = String::with_capacity(after.text.len().saturating_add(128));
    let mut at = 0; // next unwritten `before` line
    for Hunk { old, new } in hunks {
        out.push_str(before.lines(at..old.start));

        let _ = writeln!(out, "{}", open_marker(mod_code));
        if new.is_empty() {
            // Nemesis' way of deleting: a blank line for each line taken out. See `is_deletion_mark`.
            old.clone().for_each(|_| out.push('\n'));
        }
        out.push_str(after.lines(new.clone()));
        if !old.is_empty() {
            let _ = writeln!(out, "{ORIGINAL}");
            out.push_str(before.lines(old.clone()));
        }
        let _ = writeln!(out, "{CLOSE}");
        at = old.end;
    }
    out.push_str(before.lines(at..before.len()));
    out
}

/// The changed blocks of an edited object (the `OPEN` blocks of its patch, in order).
#[inline]
pub fn hunks(template: &str, edited: &str) -> Vec<Hunk> {
    let (before, after) = sides(template, edited);
    Lines::new(&before, &after).hunks()
}

/// `edited`, written as the template is, with hunk `index` put back to the template's lines.
pub fn revert_hunk(template: &str, edited: &str, index: usize) -> String {
    let (before, after) = sides(template, edited);
    let lines = Lines::new(&before, &after);
    let Some(Hunk { old, new }) = lines.hunks().into_iter().nth(index) else {
        return after.into_owned();
    };
    let Lines { before, after } = &lines;
    [after.lines(0..new.start), before.lines(old), after.lines(new.end..after.len())].concat()
}

/// `edited` with the `<hkparam ... numelements=` lines as a patch has to write them. The k-th such line
/// of a name matches the template's k-th.
///
/// - The count goes back to the template's value: Nemesis / d-merge count the elements themselves, and
///   a changed `<hkparam ...>` line would become a patch block where the parsers do not accept one.
/// - An array that is empty in the template keeps its line, however its elements were written, so
///   that the patch only adds them instead of replacing the array: see [`kept_array`].
fn align_numelements<'a>(template: &str, edited: &'a str) -> Cow<'a, str> {
    if template == edited || !edited.contains(NUMELEMENTS) {
        return Cow::Borrowed(edited);
    }
    let mut seen: HashMap<&str, usize> = HashMap::default();
    // (field name, how many of it came before) -> its `numelements`, and the line if it is an empty array
    let mut template_counts: HashMap<(&str, usize), (&str, Option<&str>)> = HashMap::default();
    for line in template.lines() {
        if let (Some(name), Some(count)) = (counted_field(line), count_of(line)) {
            let empty = line.trim_end().ends_with("\"0\"></hkparam>").then_some(line);
            let nth = seen.entry(name).or_default();
            template_counts.insert((name, *nth), (count, empty));
            *nth = nth.saturating_add(1);
        }
    }

    let mut seen: HashMap<&str, usize> = HashMap::default();
    let mut out = Rewrite::new(edited);
    let mut done = 0; // The lines before this byte are taken care of.
    for (start, line) in lines_at(edited) {
        let Some(name) = counted_field(line).filter(|_| start >= done) else { continue };
        let nth = seen.entry(name).or_default();
        let Some(&(original, empty)) = template_counts.get(&(name, *nth)) else { continue };
        *nth = nth.saturating_add(1);

        let end = start.saturating_add(line.len());
        if let Some(kept) = empty
            && let Some((lines, new)) = kept_empty_array(kept, line, &edited[end..])
        {
            done = end.saturating_add(lines);
            out.replace(start..done, &new);
        } else if let Some(current) = count_of(line).filter(|current| *current != original) {
            let at = offset_in(edited, current);
            out.replace(at..at.saturating_add(current.len()), original);
        }
    }
    out.finish()
}

const NUMELEMENTS: &str = " numelements=\"";

/// `<hkparam name="x" numelements="2">` -> `x`
fn counted_field(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("<hkparam name=\"")?;
    line.contains(NUMELEMENTS).then(|| rest.split('"').next().unwrap_or_default())
}

/// `<hkparam name="x" numelements="2">` -> `2`
fn count_of(line: &str) -> Option<&str> {
    let at = line.find(NUMELEMENTS)?.saturating_add(NUMELEMENTS.len());
    line[at..].split('"').next()
}

/// An array that is empty in the template, written the way that keeps its line (`kept`): how many bytes of `rest`,
/// what follows `line`, go too, and what comes for them. `None`: it stays, as it is that line already, or the array
/// does not close yet.
///
/// e.g., for `numelements="0"></hkparam>`
/// - `numelements="0">`, `<hkcstring>a</hkcstring>`, `</hkparam>`: the line, and the rest as it is
/// - `numelements="0">`, `</hkparam>`: the line alone, since nothing is added
/// - `numelements="0"><hkcstring>a</hkcstring></hkparam>`: the line, the element, `</hkparam>`
fn kept_empty_array(kept: &str, line: &str, rest: &str) -> Option<(usize, String)> {
    let indent = &kept[..kept.len().saturating_sub(kept.trim_start().len())];
    if line.contains("</hkparam>") {
        let (_, value) = line.split_once('>')?;
        let (value, _) = value.rsplit_once("</hkparam>")?;
        let value = value.trim();
        return (!value.is_empty()).then(|| (0, format!("{kept}\n{indent}\t{value}\n{indent}</hkparam>\n")));
    }
    let end = kept_array::array_end(rest)?;
    let gone = if end.has_elements {
        0
    } else {
        rest.split_inclusive('\n').take(end.close.saturating_add(1)).map(str::len).sum()
    };
    Some((gone, format!("{kept}\n")))
}

/// What a patch file means: the edited object (`Mod`) or the template object (`Original`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// `OPEN` sections kept, `ORIGINAL` sections dropped.
    Mod,
    /// `ORIGINAL` sections kept, `OPEN` sections dropped.
    Original,
}

/// Removes the markers of a patch file, keeping the `view` side.
///
/// e.g. [`View::Mod`] of a `#0106.txt` is the object as the mod changes it.
pub fn resolve(patch: &str, view: View) -> Cow<'_, str> {
    let mut out = Rewrite::new(patch);
    let mut end = 0; // of the last line kept
    for (start, line) in lines_of_view(patch, view) {
        if end < start {
            out.remove(end..start);
        }
        end = start.saturating_add(line.len());
        if !line.ends_with('\n') {
            out.insert(end, "\n");
        }
    }
    if end < patch.len() {
        out.remove(end..patch.len());
    }
    out.finish()
}

/// The lines [`resolve`] keeps, and the byte each starts at.
fn lines_of_view(patch: &str, view: View) -> impl Iterator<Item = (usize, &str)> {
    let mut section = None; // The marker above.
    lines_at(patch).filter(move |(_, line)| {
        if let Some(marker) = Marker::of(line) {
            section = Some(marker);
            return false;
        }
        match section {
            None | Some(Marker::Close) => true,
            Some(Marker::Open) => view == View::Mod && !is_deletion_mark(line),
            Some(Marker::Original) => view == View::Original,
        }
    })
}

/// Is `template` what `patch` says it patches? Both [`normalize`]d.
fn is_made_for(patch: &str, template: &str) -> bool {
    let mut rest = template;
    lines_of_view(patch, View::Original).all(|(_, line)| rest.strip_prefix(line).map(|next| rest = next).is_some())
        && rest.is_empty()
}

/// A line of a patch file that is not of the object.
#[derive(Clone, Copy)]
enum Marker {
    /// `<!-- MOD_CODE ~mymod~ OPEN -->`
    Open,
    Original,
    Close,
}

impl Marker {
    fn of(line: &str) -> Option<Self> {
        // Nearly every line stops here.
        let comment = line.trim_start();
        if !comment.starts_with("<!--") {
            return None;
        }
        match comment.trim_end() {
            open if open.starts_with("<!-- MOD_CODE ~") && open.ends_with("OPEN -->") => Some(Self::Open),
            ORIGINAL => Some(Self::Original),
            CLOSE => Some(Self::Close),
            _ => None,
        }
    }
}

/// A blank line in the `OPEN` section of a block: Nemesis' mark of a deleted line, not a line of the
/// object. It must not be read as one, or writing the patch again makes a block that adds blank lines.
///
/// e.g., this block deletes the two lines of its `ORIGINAL`:
/// ```text
/// <!-- MOD_CODE ~mymod~ OPEN -->
/// (blank)
/// (blank)
/// <!-- ORIGINAL -->
///     <hkparam name="a">1</hkparam>
///     <hkparam name="b">2</hkparam>
/// <!-- CLOSE -->
/// ```
fn is_deletion_mark(line: &str) -> bool {
    line.trim().is_empty()
}

/// A patch file's block: `old` lines from line `at` of what the patch says the template is, replaced
/// by `new`.
struct PatchBlock<'a> {
    at: usize,
    old: usize,
    /// With the marks of deleted lines, see [`is_deletion_mark`].
    new: &'a str,
}

fn patch_blocks(patch: &str) -> Vec<PatchBlock<'_>> {
    let (mut blocks, mut at) = (Vec::new(), 0);
    let mut current: Option<(PatchBlock<'_>, bool)> = None; // (the block, in its `ORIGINAL`)
    for (start, line) in lines_at(patch) {
        let end = start.saturating_add(line.len());
        match (Marker::of(line), &mut current) {
            (Some(Marker::Open), _) => current = Some((PatchBlock { at, old: 0, new: &patch[end..end] }, false)),
            (Some(Marker::Original), Some((_, in_original))) => *in_original = true,
            (Some(Marker::Original), None) => {}
            (Some(Marker::Close), _) => blocks.extend(current.take().map(|(block, _)| block)),
            (None, Some((block, false))) => block.new = &patch[offset_in(patch, block.new)..end],
            (None, Some((block, true))) => {
                block.old = block.old.saturating_add(1);
                at = at.saturating_add(1);
            }
            (None, None) => at = at.saturating_add(1),
        }
    }
    blocks
}

/// Where lines `at..at + len` of `old` are in `new`, whose differences are `hunks`. `None`: some of them
/// are not there as they are.
fn place_of_lines(hunks: &[Hunk], at: usize, len: usize) -> Option<Range<usize>> {
    let mut shift = 0_isize;
    for hunk in hunks {
        if hunk.old.end <= at {
            shift = hunk.new.end.cast_signed().saturating_sub(hunk.old.end.cast_signed());
        } else if hunk.old.start >= at.saturating_add(len) {
            break;
        } else {
            return None;
        }
    }
    let start = at.saturating_add_signed(shift);
    Some(start..start.saturating_add(len))
}

/// What a patch file makes of `template`: its blocks, and nothing else.
///
/// A mod's file is a copy of the object as its author had it, which may not be the template: d-merge
/// and Nemesis only read the blocks, so the lines around them do not matter, and must not become
/// changes when the patch is written again.
///
/// e.g., a file of `a`, `b`, a block changing `c` to `C`, `stale` on the template `a`, `b`, `c`, `d`
/// -> `a`, `b`, `C`, `d`
///
/// A block is only placed where the template has what it replaces. If one is not, the lines do not
/// compare, e.g. the file has the values of a vector one per line, and the template all on one line:
/// the result is the file as it is, whose form the block fits.
pub fn apply_to_template(patch: &str, template: &str) -> String {
    let patch = normalize(patch);
    let template = normalize(template);
    if is_made_for(&patch, &template) {
        return resolve(&patch, View::Mod).into_owned();
    }
    let hunks = line_changes(&resolve(&patch, View::Original), &template);
    let blocks = patch_blocks(&patch);
    let places: Option<Vec<Range<usize>>> =
        blocks.iter().map(|block| place_of_lines(&hunks, block.at, block.old)).collect();
    let Some(places) = places else { return resolve(&patch, View::Mod).into_owned() };

    let template = Side::new(&template);
    let mut out = String::with_capacity(template.text.len().saturating_add(patch.len()));
    let mut done = 0; // The lines of the template that were written or replaced.
    for (block, place) in blocks.iter().zip(places) {
        out.push_str(template.lines(done..place.start));
        out.extend(block.new.split_inclusive('\n').filter(|line| !is_deletion_mark(line)));
        done = place.end;
    }
    out.push_str(template.lines(done..template.len()));
    out
}

/// A template object the edited copy changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedObject {
    pub id: String,
    pub class: String,
    /// `#XXXX.txt` contents.
    pub patch: String,
    /// Number of `OPEN` blocks.
    pub hunks: usize,
}

/// An object the template does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedObject {
    /// e.g. `#mymod$0` (the file is `#mymod$0.txt`)
    pub id: String,
    /// Its id in the edited copy, if it was renamed (e.g. `#9001`).
    pub renamed_from: Option<String>,
    pub class: String,
    pub text: String,
}

/// All changes of an edited copy against its template.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BehaviorDiff {
    pub changed: Vec<ChangedObject>,
    pub added: Vec<AddedObject>,
    /// Template objects missing from the edited copy. Nemesis cannot delete objects: the mod
    /// should unlink them instead.
    pub removed: Vec<String>,
}

impl BehaviorDiff {
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.added.is_empty()
    }
}

/// Compares the edited copy with its template.
///
/// Objects the template does not have get Nemesis ids (`#mymod$0`, `#mymod$1`, ...), and every
/// reference to them is renamed too. Ids already in that form are kept.
pub fn diff_behavior(mod_code: &str, template: &str, edited: &str) -> BehaviorDiff {
    let template_objects: HashMap<&str, XmlObject<'_>> = objects(template).into_iter().map(|o| (o.id, o)).collect();
    let edited_objects = objects(edited);

    let renames = new_ids(mod_code, &template_objects, &edited_objects);

    let mut diff = BehaviorDiff::default();
    let mut seen: HashSet<&str> = HashSet::default();
    for object in &edited_objects {
        seen.insert(object.id);
        if let Some(original) = template_objects.get(object.id) {
            if let Some(patch) = object_patch(mod_code, original.text, &renamed(object.text, &renames)) {
                let hunks = patch.matches(CLOSE).count();
                diff.changed.push(ChangedObject {
                    id: object.id.to_string(),
                    class: object.class.to_string(),
                    patch,
                    hunks,
                });
            }
        } else {
            let id = renames.get(object.id).cloned().unwrap_or_else(|| object.id.to_string());
            diff.added.push(AddedObject {
                renamed_from: (id != object.id).then(|| object.id.to_string()),
                id,
                class: object.class.to_string(),
                text: normalize(&renamed(object.text, &renames)).into_owned(),
            });
        }
    }
    diff.removed = objects(template).iter().filter(|o| !seen.contains(o.id)).map(|o| o.id.to_string()).collect();
    diff
}

/// New object ids -> `#mymod$N`, numbered after the highest `$N` already used.
fn new_ids(
    mod_code: &str,
    template: &HashMap<&str, XmlObject<'_>>,
    edited: &[XmlObject<'_>],
) -> HashMap<String, String> {
    let prefix = format!("#{mod_code}$");
    let first = edited
        .iter()
        .filter_map(|o| o.id.strip_prefix(&prefix)?.parse::<usize>().ok())
        .max()
        .map_or(0, |n| n.saturating_add(1));
    edited
        .iter()
        .filter(|o| !template.contains_key(o.id) && !o.id.starts_with(&prefix))
        .zip(first..)
        .map(|(object, n)| (object.id.to_string(), format!("{prefix}{n}")))
        .collect()
}

/// `text` with its pointers to new objects renamed: whole tokens (`#0109`, not the `#01` in it).
fn renamed<'a>(text: &'a str, renames: &HashMap<String, String>) -> Cow<'a, str> {
    if renames.is_empty() {
        return Cow::Borrowed(text);
    }
    let is_id_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut out = Rewrite::new(text);
    for (at, _) in text.match_indices('#') {
        let len = text[at.saturating_add(1)..]
            .find(|c: char| !is_id_char(c))
            .unwrap_or_else(|| text.len().saturating_sub(at).saturating_sub(1));
        let token = at..at.saturating_add(1).saturating_add(len);
        if let Some(new) = renames.get(&text[token.clone()]) {
            out.replace(token, new);
        }
    }
    out.finish()
}

/// Applies a mod's patch files to the template: the edited copy to keep working on.
///
/// `patches`: `(file stem, contents)`, e.g. `("#0106", "..")`, `("#mymod$0", "..")`.
/// Changed objects are replaced by their [`View::Mod`]; new objects are appended to the section.
pub fn apply_patches<'a>(template: &str, patches: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let objects = objects(template);
    let mut replaced: HashMap<&str, Cow<'a, str>> = HashMap::default();
    let mut appended = String::new();
    for (stem, contents) in patches {
        let resolved = resolve(contents, View::Mod);
        if objects.iter().any(|o| o.id == stem) {
            replaced.insert(stem, resolved);
        } else {
            appended.push_str(&resolved);
        }
    }

    let mut out = String::with_capacity(template.len().saturating_add(appended.len()));
    let mut at = 0;
    for object in &objects {
        if let Some(text) = replaced.get(object.id) {
            out.push_str(&template[at..object.range.start]);
            out.push_str(text);
            at = object.range.end;
        }
    }
    let rest = &template[at..];
    // New objects go on the line before `</hksection>` (or at the end without one).
    let insert_at = rest
        .rfind("</hksection>")
        .and_then(|end| rest[..end].rfind('\n').map(|nl| nl.saturating_add(1)))
        .unwrap_or(rest.len());
    out.push_str(&rest[..insert_at]);
    out.push_str(&appended);
    out.push_str(&rest[insert_at..]);
    out
}

/// Checks that d-merge's Nemesis parser accepts a patch file (as Nemesis would).
///
/// # Errors
/// The parse error, readable.
pub fn validate(patch: &str) -> Result<(), hkx::ReadError> {
    hkx_patch::parse_nemesis(patch).map(|_| ())
}

/// A class or field name the Havok class table does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProblem {
    /// 0-based line in the checked text.
    pub line: usize,
    pub message: String,
}

/// Checks the class and field names of an object (and of its nested classless `<hkobject>`s)
/// against the table of Havok classes, e.g. a typo like `<hkparam name="modifers">`.
pub fn check_fields(object: &str) -> Vec<FieldProblem> {
    let split = Split::new(object);
    let mut problems = check_lines(split.text());
    for problem in &mut problems {
        problem.line = split.source_line(problem.line);
    }
    problems
}

/// [`check_fields`] of a text with one tag on a line.
fn check_lines(object: &str) -> Vec<FieldProblem> {
    let object = open_kept_arrays(object);
    let mut problems = Vec::new();
    // Open objects: (class name, the class if there is one).
    let mut objects: Vec<(&str, Option<&'static schema::Class>)> = Vec::new();
    // Open fields: the class of their nested `<hkobject>`, if they hold objects.
    let mut fields: Vec<Option<&'static str>> = Vec::new();

    for (line_no, line) in object.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("<hkobject") {
            let class = attribute(rest, "class").or_else(|| fields.last().copied().flatten());
            let info = class.and_then(|class| HK2010.find(class));
            if let Some(class) = class.filter(|_| info.is_none()) {
                problems.push(FieldProblem { line: line_no, message: format!("Unknown class `{class}`.") });
            }
            if let Some(info) = schema::class_to_sign(line) {
                let message = format!("The signature of `{}` is `{}`.", info.name, schema::signature_text(info));
                problems.push(FieldProblem { line: line_no, message });
            }
            objects.push((class.unwrap_or("?"), info));
            if trimmed.ends_with("/>") {
                objects.pop();
            }
        } else if trimmed.starts_with("</hkobject>") {
            objects.pop();
        } else if let Some(rest) = trimmed.strip_prefix("<hkparam") {
            let name = attribute(rest, "name").unwrap_or_default();
            let field = match objects.last() {
                Some((class, Some(info))) => {
                    let field = info.field(name).map(|(_, field)| field);
                    if field.is_none() {
                        problems
                            .push(FieldProblem { line: line_no, message: format!("`{class}` has no field `{name}`.") });
                    }
                    field
                }
                _ => None,
            };
            // A struct, or an array of structs: their `<hkobject>`s are of `field.class`.
            let nested = field.and_then(schema::nested_class).map(|class| class.name);
            if !trimmed.contains("</hkparam>") && !trimmed.ends_with("/>") {
                fields.push(nested);
            }
        } else if trimmed.starts_with("</hkparam>") {
            fields.pop();
        }
    }
    problems
}

/// Can a code be used of a mod that already exists? Any ASCII letters/digits, not `vanilla`.
///
/// Mods don't keep to what [`is_valid_mod_code`] asks of a new one, and Nemesis itself ships with
/// `nemesis`. e.g. `nemesis`, `throwws`: yes. `ab-cd`, an empty one: no.
#[inline]
pub fn is_existing_mod_code(code: &str) -> bool {
    !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()) && !code.eq_ignore_ascii_case("vanilla")
}

/// Is `code` valid for a **new** Nemesis mod? (4-6 ASCII letters/digits, not `vanilla`)
///
/// The rule of the Nemesis Sub-tool, which makes patches (`T2/main.cpp`).
#[inline]
pub fn is_valid_mod_code(code: &str) -> bool {
    (4..=6).contains(&code.len())
        && code.chars().all(|c| c.is_ascii_alphanumeric())
        && !code.eq_ignore_ascii_case("vanilla")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = "<?xml version=\"1.0\" encoding=\"ascii\"?>
<hkpackfile classversion=\"8\" contentsversion=\"hk_2010.2.0-r1\" toplevelobject=\"#0091\">
\t<hksection name=\"__data__\">
\t\t<hkobject name=\"#0106\" class=\"hkbModifierList\" signature=\"0xa4180ca1\">
\t\t\t<hkparam name=\"variableBindingSet\">null</hkparam>
\t\t\t<hkparam name=\"userData\">1</hkparam>
\t\t\t<hkparam name=\"name\">GetUpModList</hkparam>
\t\t\t<hkparam name=\"enable\">true</hkparam>
\t\t\t<hkparam name=\"modifiers\" numelements=\"3\">
\t\t\t\t#0105 #0107 #0104
\t\t\t</hkparam>
\t\t</hkobject>
\t\t<hkobject name=\"#0115\" class=\"hkbBoneWeightArray\" signature=\"0xcd902b77\">
\t\t\t<hkparam name=\"variableBindingSet\">null</hkparam>
\t\t\t<hkparam name=\"boneWeights\" numelements=\"0\"></hkparam>
\t\t</hkobject>
\t</hksection>
</hkpackfile>
";

    #[test]
    fn finds_objects() {
        let found = objects(TEMPLATE);
        assert_eq!(
            found.iter().map(|o| (o.id, o.class)).collect::<Vec<_>>(),
            [("#0106", "hkbModifierList"), ("#0115", "hkbBoneWeightArray")]
        );
        assert!(found[1].text.ends_with("\t\t</hkobject>\n"));
    }

    #[test]
    fn patch_marks_changed_pointer_only() {
        let edited = TEMPLATE.replace("#0105 #0107 #0104", "#0105 #9000 #0104").replace(
            "\t</hksection>",
            "\t\t<hkobject name=\"#9000\" class=\"hkbBoneWeightArray\" signature=\"0xcd902b77\">\n\t\t\t<hkparam name=\"variableBindingSet\">null</hkparam>\n\t\t</hkobject>\n\t</hksection>",
        );
        let diff = diff_behavior("mymod", TEMPLATE, &edited);

        assert_eq!(diff.changed.len(), 1);
        let patch = &diff.changed[0].patch;
        assert!(patch.contains(
            "\t\t\t\t#0105\n<!-- MOD_CODE ~mymod~ OPEN -->\n\t\t\t\t#mymod$0\n<!-- ORIGINAL -->\n\t\t\t\t#0107\n<!-- CLOSE -->\n\t\t\t\t#0104\n"
        ), "{patch}");
        assert_eq!(resolve(patch, View::Original), normalize(objects(TEMPLATE)[0].text));

        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].id, "#mymod$0");
        assert_eq!(diff.added[0].renamed_from.as_deref(), Some("#9000"));
        assert!(diff.added[0].text.starts_with("\t\t<hkobject name=\"#mymod$0\""));
        assert!(diff.removed.is_empty());

        validate(patch).unwrap();
    }

    #[test]
    fn apply_then_diff_round_trips() {
        let edited =
            TEMPLATE.replace("<hkparam name=\"userData\">1</hkparam>", "<hkparam name=\"userData\">2</hkparam>");
        let diff = diff_behavior("mymod", TEMPLATE, &edited);
        let patch = &diff.changed[0].patch;

        let applied = apply_patches(TEMPLATE, [("#0106", patch.as_str())]);
        assert_eq!(diff_behavior("mymod", TEMPLATE, &applied), diff);
    }

    #[test]
    fn revert_one_hunk() {
        let template = objects(TEMPLATE)[0].text;
        let edited = template
            .replace("<hkparam name=\"userData\">1</hkparam>", "<hkparam name=\"userData\">2</hkparam>")
            .replace("<hkparam name=\"enable\">true</hkparam>", "<hkparam name=\"enable\">false</hkparam>");
        assert_eq!(hunks(template, &edited).len(), 2);

        let reverted = revert_hunk(template, &edited, 0);
        assert_eq!(hunks(template, &reverted).len(), 1);
        assert!(reverted.contains("userData\">1<") && reverted.contains("enable\">false<"));
    }

    #[test]
    fn field_names() {
        assert!(check_fields(objects(TEMPLATE)[0].text).is_empty());
        let typo = objects(TEMPLATE)[0].text.replace("\"modifiers\"", "\"modifers\"");
        let problems = check_fields(&typo);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, 5);
        assert!(problems[0].message.contains("modifers"));
    }

    #[test]
    fn numelements_is_not_a_change() {
        let template = objects(TEMPLATE)[0].text;
        // The modder bumped the count while adding a pointer.
        let edited = template
            .replace("numelements=\"3\"", "numelements=\"4\"")
            .replace("#0105 #0107 #0104", "#0105 #0107 #0104 #0200");
        let patch = object_patch("mymod", template, &edited).unwrap();
        assert!(patch.contains("<hkparam name=\"modifiers\" numelements=\"3\">"), "{patch}");
        assert_eq!(patch.matches("<!-- CLOSE -->").count(), 1, "{patch}");
        validate(&patch).unwrap();
    }

    const EMPTY_ARRAY: &str = "\t\t<hkobject name=\"#0106\" class=\"hkbCharacterStringData\" signature=\"0x655b42bc\">\n\
                               \t\t\t<hkparam name=\"characterPropertyNames\" numelements=\"0\"></hkparam>\n\
                               \t\t</hkobject>\n";
    const EMPTY_LINE: &str = "numelements=\"0\"></hkparam>\n";

    /// What every way of writing the elements of `EMPTY_ARRAY` has to come to.
    const PUSH: &str = "\t\t<hkobject name=\"#0106\" class=\"hkbCharacterStringData\" signature=\"0x655b42bc\">\n\
                        \t\t\t<hkparam name=\"characterPropertyNames\" numelements=\"0\"></hkparam>\n\
                        <!-- MOD_CODE ~mymod~ OPEN -->\n\
                        \t\t\t\t<hkcstring>Hi</hkcstring>\n\
                        \t\t\t</hkparam>\n\
                        <!-- CLOSE -->\n\
                        \t\t</hkobject>\n";

    #[test]
    fn a_push_to_an_empty_array_keeps_its_line() {
        for written in [
            // Nemesis' way.
            "numelements=\"0\"></hkparam>\n\t\t\t\t<hkcstring>Hi</hkcstring>\n\t\t\t</hkparam>\n",
            // The XML way, whatever it counts.
            "numelements=\"0\">\n\t\t\t\t<hkcstring>Hi</hkcstring>\n\t\t\t</hkparam>\n",
            "numelements=\"1\">\n\t\t\t\t<hkcstring>Hi</hkcstring>\n\t\t\t</hkparam>\n",
            // On one line.
            "numelements=\"1\"><hkcstring>Hi</hkcstring></hkparam>\n",
        ] {
            let edited = EMPTY_ARRAY.replace(EMPTY_LINE, written);
            assert_eq!(object_patch("mymod", EMPTY_ARRAY, &edited).as_deref(), Some(PUSH), "{written}");
        }
    }

    #[test]
    fn a_push_to_an_empty_array_passes_the_check_and_is_a_push() {
        validate(PUSH).unwrap();
        let edits = hkx_patch::parse_nemesis(PUSH).unwrap().edits;
        let [(_, hkx_patch::Edit::Array(array_patch::ArrayEdit::Push { .. }))] = edits.as_slice() else {
            panic!("several mods can add to it: {edits:?}");
        };
    }

    #[test]
    fn a_push_to_an_empty_array_survives_reading_the_patch_back() {
        let edited = resolve(PUSH, View::Mod);
        assert_eq!(object_patch("mymod", EMPTY_ARRAY, &edited).as_deref(), Some(PUSH));
    }

    #[test]
    fn an_empty_array_with_nothing_in_it_is_not_a_change() {
        for written in
            [EMPTY_LINE, "numelements=\"0\">\n\t\t\t</hkparam>\n", "numelements=\"0\">\n\t\t\t\t\n\t\t\t</hkparam>\n"]
        {
            let edited = EMPTY_ARRAY.replace(EMPTY_LINE, written);
            assert_eq!(object_patch("mymod", EMPTY_ARRAY, &edited), None, "{written}");
        }
    }

    /// Its elements must not be told apart from a typo in the field names.
    #[test]
    fn a_kept_line_has_no_problems_in_its_fields() {
        let edited = resolve(PUSH, View::Mod);
        assert_eq!(check_fields(&edited), []);
    }

    /// The object of the report: an array of objects in an object.
    const NESTED: &str = "\t\t<hkobject name=\"#0087\" class=\"hkbBehaviorGraphData\" signature=\"0x95aca5d\">
\t\t\t<hkparam name=\"attributeDefaults\" numelements=\"0\"></hkparam>
\t\t\t<hkparam name=\"variableInfos\" numelements=\"2\">
\t\t\t\t<hkobject>
\t\t\t\t\t<hkparam name=\"role\">
\t\t\t\t\t\t<hkobject>
\t\t\t\t\t\t\t<hkparam name=\"role\">ROLE_DEFAULT</hkparam>
\t\t\t\t\t\t\t<hkparam name=\"flags\">0</hkparam>
\t\t\t\t\t\t</hkobject>
\t\t\t\t\t</hkparam>
\t\t\t\t\t<hkparam name=\"type\">VARIABLE_TYPE_REAL</hkparam>
\t\t\t\t</hkobject>
\t\t\t\t<hkobject>
\t\t\t\t\t<hkparam name=\"role\">
\t\t\t\t\t\t<hkobject>
\t\t\t\t\t\t\t<hkparam name=\"role\">ROLE_DEFAULT</hkparam>
\t\t\t\t\t\t\t<hkparam name=\"flags\">0</hkparam>
\t\t\t\t\t\t</hkobject>
\t\t\t\t\t</hkparam>
\t\t\t\t\t<hkparam name=\"type\">VARIABLE_TYPE_REAL</hkparam>
\t\t\t\t</hkobject>
\t\t\t</hkparam>
\t\t</hkobject>
";

    /// [`NESTED`] with only its white space changed.
    fn other_layouts() -> Vec<String> {
        let with = |from: &str, to: &str| {
            assert!(NESTED.contains(from), "{from}");
            NESTED.replacen(from, to, 1)
        };
        vec![
            with("<hkobject>\n\t\t\t\t\t\t\t<", "<hkobject> <"),
            with("DEFAULT</hkparam>\n\t\t\t\t\t\t\t<", "DEFAULT</hkparam><"),
            with("0</hkparam>\n\t\t\t\t\t\t</", "0</hkparam></"),
            with("</hkobject>\n\t\t\t\t<hkobject>", "</hkobject> <hkobject>"),
            with("\t\t\t\t<hkobject>", "  <hkobject>"),
            with("\t\t\t\t\t\t\t<hkparam name=\"flags\"", "<hkparam name=\"flags\""),
            with("\t\t\t\t\t\t</hkobject>", "</hkobject>"),
            with("\t\t\t</hkparam>\n\t\t</hkobject>", "</hkparam>\n</hkobject>"),
            with("<hkobject>\n", "<hkobject>  \n\n"),
            with(">0<", ">\n0\n<"),
            with("<hkparam name=\"flags\"", "<hkparam\n  name=\"flags\""),
            NESTED.lines().map(str::trim).collect(),
            NESTED.replace('\n', "\r\n"),
        ]
    }

    #[test]
    fn the_layout_of_an_object_is_not_a_change() {
        for edited in other_layouts() {
            assert_eq!(object_patch("m", NESTED, &edited), None, "{edited}");
            assert!(is_unchanged(NESTED, &edited), "{edited}");
            assert_eq!(hunks(NESTED, &edited), [], "{edited}");
            assert_eq!(check_fields(&edited), [], "{edited}");
        }
    }

    #[test]
    fn a_change_in_another_layout_is_the_change_alone() {
        let (value, new) = ("<hkparam name=\"type\">VARIABLE_TYPE_REAL", "<hkparam name=\"type\">VARIABLE_TYPE_BOOL");
        let expected = object_patch("m", NESTED, &NESTED.replacen(value, new, 1));
        for edited in other_layouts() {
            assert_eq!(object_patch("m", NESTED, &edited.replacen(value, new, 1)), expected, "{edited}");
        }
        validate(&expected.unwrap()).unwrap();
    }

    #[test]
    fn a_problem_is_on_the_line_it_was_typed_on() {
        let edited = NESTED.replacen("</hkobject>\n\t\t\t\t<hkobject>\n", "</hkobject> <hkobject> ", 1);
        let edited =
            format!("{}typo{}", &edited[..edited.rfind("flags").unwrap()], &edited[edited.rfind("flags").unwrap()..]);
        let line = edited.lines().position(|line| line.contains("typo")).unwrap();
        assert_eq!(check_fields(&edited).iter().map(|problem| problem.line).collect::<Vec<_>>(), [line]);
    }

    /// While the tags do not close, it is a mistake, not a layout.
    #[test]
    fn a_missing_tag_is_still_an_error() {
        let edited = NESTED.replacen("\t\t\t\t\t\t</hkobject>\n", "", 1);
        assert!(validate(&object_patch("m", NESTED, &edited).unwrap()).is_err());
    }

    fn patch_of(common: &str, block: &str, rest: &str) -> String {
        format!("{common}<!-- MOD_CODE ~m~ OPEN -->\n{block}<!-- CLOSE -->\n{rest}")
    }

    /// `Draugr Dagger Animation Fix`: a copy of other data than the template around its one change.
    #[test]
    fn only_the_blocks_of_a_patch_change_the_template() {
        let template = "a\nb\nc\nd\ne\nf\n";
        let patch = patch_of("a\nb\n", "C\n<!-- ORIGINAL -->\nc\n", "d\nstale\nf\n");
        assert_eq!(apply_to_template(&patch, template), "a\nb\nC\nd\ne\nf\n");
    }

    #[test]
    fn a_block_goes_to_its_place_in_a_template_of_another_length() {
        // A line is missing before the block, and two more are after it.
        let template = "a\nnew\nb\nc\nd\ne\nf\n";
        let patch = patch_of("a\nb\n", "C\n<!-- ORIGINAL -->\nc\n", "d\n");
        assert_eq!(apply_to_template(&patch, template), "a\nnew\nb\nC\nd\ne\nf\n");
    }

    /// `Dodge MCO-DXP`: the values of a vector one per line, and all on one line in the template.
    #[test]
    fn a_block_that_the_template_has_no_place_for_keeps_the_file() {
        let template = "a\n(0 1)\nb\n";
        let patch = patch_of("a\n", "2\n<!-- ORIGINAL -->\n0\n", "1\nb\n");
        assert_eq!(apply_to_template(&patch, template), "a\n2\n1\nb\n");
    }

    #[test]
    fn a_block_that_only_adds_goes_to_its_place() {
        let template = "a\nb\nc\nd\n";
        let patch = patch_of("a\nb\n", "new\n", "c\nstale\n");
        assert_eq!(apply_to_template(&patch, template), "a\nb\nnew\nc\nd\n");
    }

    /// Writing the patch again gives what the file had.
    #[test]
    fn a_patch_on_its_own_template_stays_the_same() {
        let template = "a\nb\nc\nd\n";
        let patch = patch_of("a\nb\n", "C\n<!-- ORIGINAL -->\nc\n", "d\n");
        let edited = apply_to_template(&patch, template);
        assert_eq!(edited, "a\nb\nC\nd\n");
        assert_eq!(object_patch("m", template, &edited).as_deref(), Some(patch.as_str()));
    }

    /// `Combat Gameplay Overhaul` (`#0521`): blank lines in a block delete the lines of its `ORIGINAL`.
    ///
    /// e.g., `a`, [`b`, `c` -> 2 blank lines], `d` -> `a`, `d`
    #[test]
    fn blank_lines_of_a_block_delete() {
        let template = "a\nb\nc\nd\n";
        let patch = patch_of("a\n", "\n\n<!-- ORIGINAL -->\nb\nc\n", "d\n");
        assert_eq!(resolve(&patch, View::Mod), "a\nd\n");
        assert_eq!(apply_to_template(&patch, template), "a\nd\n");
        // Before its fix the blank lines were read as lines, and written again as a block adding them.
        assert_eq!(object_patch("m", template, "a\nd\n").as_deref(), Some(patch.as_str()));
    }

    /// A deletion written again passes d-merge's parser.
    #[test]
    fn a_deleted_array_element_passes_the_check() {
        let template = "\t\t<hkobject name=\"#0521\" class=\"hkbClipTriggerArray\" signature=\"0x59c23a0f\">\n\
                        \t\t\t<hkparam name=\"triggers\" numelements=\"2\">\n\
                        \t\t\t\t<hkobject>\n\t\t\t\t\t<hkparam name=\"localTime\">0.000000</hkparam>\n\t\t\t\t</hkobject>\n\
                        \t\t\t\t<hkobject>\n\t\t\t\t\t<hkparam name=\"localTime\">1.000000</hkparam>\n\t\t\t\t</hkobject>\n\
                        \t\t\t</hkparam>\n\
                        \t\t</hkobject>\n";
        let edited = template.replace(
            "\t\t\t\t<hkobject>\n\t\t\t\t\t<hkparam name=\"localTime\">1.000000</hkparam>\n\t\t\t\t</hkobject>\n",
            "",
        );
        let patch = object_patch("mymod", template, &edited).unwrap();
        assert!(patch.contains("OPEN -->\n\n\n\n<!-- ORIGINAL -->"), "{patch}");
        validate(&patch).unwrap();
    }

    #[test]
    fn mod_codes() {
        assert!(is_valid_mod_code("colisc"));
        assert!(!is_valid_mod_code("abc"));
        assert!(!is_valid_mod_code("vanilla"));
        assert!(!is_valid_mod_code("ab-cd"));
    }

    #[test]
    fn existing_mods_have_longer_codes() {
        assert!(!is_valid_mod_code("nemesis"));
        assert!(is_existing_mod_code("nemesis"));
        assert!(is_existing_mod_code("throwws"));
        assert!(is_existing_mod_code("abc"));
        assert!(!is_existing_mod_code(""));
        assert!(!is_existing_mod_code("VANILLA"));
        assert!(!is_existing_mod_code("ab-cd"));
    }

    #[test]
    fn a_text_that_stays_as_it_is_is_not_copied() {
        let object = "<hkobject>\n\t<hkparam name=\"a\" numelements=\"1\">\n\t\t#1\n\t</hkparam>\n</hkobject>\n";
        let more = object.replace("#1\n", "#1\n\t\t#2\n");

        assert!(matches!(normalize(object), Cow::Borrowed(_)));
        assert!(matches!(resolve(object, View::Mod), Cow::Borrowed(_)), "no blocks");
        assert!(matches!(align_numelements(object, object), Cow::Borrowed(_)));
        assert!(matches!(align_numelements(object, &more), Cow::Borrowed(_)), "its count is the template's");
        assert!(matches!(open_kept_arrays(object), Cow::Borrowed(_)));
    }
}
