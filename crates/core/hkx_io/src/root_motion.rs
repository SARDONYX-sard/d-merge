//! How an animation moves the whole character.

use hkx::{Document, Value};

/// The root motion of an animation, as `[x, y, z, turn]`: the position, and the turn around the up axis in radians.
///
/// The first one is of the start and the last one of the end, with the same time between each of them. e.g. with 3 of
/// them, the second one is of the middle of the animation.
///
/// Empty: the animation has no root motion, so the character stays in place.
#[must_use]
pub fn root_motion(document: &Document<'_>) -> Vec<[f32; 4]> {
    let frame = document.objects().find(|(_, object)| object.class.name == "hkaDefaultAnimatedReferenceFrame");

    match frame.and_then(|(_, frame)| frame.get("referenceFrameSamples")) {
        Some(Value::Pod(bytes)) => vectors(bytes).collect(),
        _ => Vec::new(),
    }
}

/// Little endian bytes -> `hkVector4`s
fn vectors(bytes: &[u8]) -> impl Iterator<Item = [f32; 4]> {
    let (numbers, _) = bytes.as_chunks::<4>();
    let (vectors, _) = numbers.as_chunks::<4>();
    vectors.iter().map(|vector| vector.map(f32::from_le_bytes))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{
        Format,
        test_files::{ANIMATION, animations},
        to_bytes, with_document,
    };

    #[test]
    fn the_samples_are_the_same_from_xml_and_hkx() {
        let path = Path::new("walk.xml");
        let expected = [[0.0, 0.0, 0.0, 0.0], [0.0, 96.5, -1.0, 1.5]];

        let (from_xml, hkx) = with_document(ANIMATION.as_bytes(), path, |mut document| {
            (root_motion(&document), to_bytes(&mut document, Format::Amd64, path).unwrap())
        })
        .unwrap();
        assert_eq!(from_xml, expected);
        assert_eq!(with_document(&hkx, path, |document| root_motion(&document)).unwrap(), expected);
    }

    #[test]
    fn an_animation_in_place_has_none() {
        let motion = with_document(animations(1).as_bytes(), Path::new("idle.xml"), |document| root_motion(&document));
        assert!(motion.unwrap().is_empty());
    }
}
