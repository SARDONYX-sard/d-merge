//! What each animation of a furniture group does when it starts and ends.
//!
//! A list only has `-o`, `-h` and `-st`. From these, FNIS works out for each animation of a group the marks that
//! its template asks for: `h-`, `h+`, `o+` and `o-`. (`Finish_Multiline` of `GenerateFNISforUsers.exe` 7.6)
use fnis_list::{
    combinator::{anim_types::FNISAnimType, flags::FNISAnimFlags, fnis_animation::FNISAnimation},
    patterns::furniture::FurnitureAnimation,
};

/// The marks of one animation.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct AnimOptions<'a> {
    /// `h-`: at the start, the head stops to follow what the actor looks at.
    pub head_tracking_off: bool,
    /// `h+`: at the end, the head follows again.
    pub head_tracking_on: bool,
    /// `o+`: the animation objects that appear at the start. e.g. `["AnimObjectMead"]`
    pub loads: Vec<&'a str>,
    /// `o-`: at the end, all animation objects disappear.
    pub unequips: bool,
}

/// The marks of each animation of the group, in the order of the list.
#[must_use]
pub(super) fn resolve_options<'a>(furniture: &FurnitureAnimation<'a>) -> Vec<AnimOptions<'a>> {
    let animations = furniture.animations.as_slice();
    let mut options: Vec<_> = animations.iter().map(|_| AnimOptions::default()).collect();

    resolve_head_tracking(animations, &mut options);

    let Some((first, rest)) = animations.split_first() else {
        return options;
    };
    if rest.iter().all(|animation| same_objects(&first.anim_objects, &animation.anim_objects)) {
        hold_through(&first.anim_objects, &mut options);
    } else if first.anim_type == FNISAnimType::FurnitureOptimized {
        change_only_what_differs(animations, &mut options);
    } else {
        change_at_each(animations, &mut options);
    }

    // `-st` of the last animation: the objects stay after it.
    if let (Some(last), Some(last_options)) = (animations.last(), options.last_mut())
        && last.flag_set.flags.contains(FNISAnimFlags::Sticky)
    {
        last_options.unequips = false;
    }

    options
}

/// Without `-h`, head tracking is off from the start of the group to its end. With `-h` at some of the animations,
/// each of the others switches it off and on again for itself.
fn resolve_head_tracking(animations: &[FNISAnimation<'_>], options: &mut [AnimOptions<'_>]) {
    let keeps = |animation: &FNISAnimation<'_>| animation.flag_set.flags.contains(FNISAnimFlags::HeadTracking);

    if animations.iter().any(keeps) {
        for (animation, options) in animations.iter().zip(options) {
            options.head_tracking_off = !keeps(animation);
            options.head_tracking_on = !keeps(animation);
        }
        return;
    }

    if let Some(first) = options.first_mut() {
        first.head_tracking_off = true;
    }
    if let Some(last) = options.last_mut() {
        last.head_tracking_on = true;
    }
}

/// All animations have the same objects: they appear once, and disappear after the last animation.
fn hold_through<'a>(objects: &[&'a str], options: &mut [AnimOptions<'a>]) {
    if objects.is_empty() {
        return;
    }
    if let Some(first) = options.first_mut() {
        first.loads = objects.to_vec();
    }
    if let Some(last) = options.last_mut() {
        last.unequips = true;
    }
}

/// `fu`: each animation has its own objects.
fn change_at_each<'a>(animations: &[FNISAnimation<'a>], options: &mut [AnimOptions<'a>]) {
    for (animation, options) in animations.iter().zip(options) {
        options.loads.clone_from(&animation.anim_objects);
        options.unequips = true;
    }
}

/// `fuo`: objects that the next animation has too stay.
///
/// `AnimObjectUnequip` takes all objects. So when one of them has to go, the next animation loads all of its own.
///
/// FNIS means the same, but with two or more objects it sometimes loads one twice, or leaves one out.
fn change_only_what_differs<'a>(animations: &[FNISAnimation<'a>], options: &mut [AnimOptions<'a>]) {
    let mut held: &[&'a str] = &[];

    for (i, (animation, options)) in animations.iter().zip(options).enumerate() {
        let objects = animation.anim_objects.as_slice();
        let next = animations.get(i.saturating_add(1)).map_or(&[][..], |next| next.anim_objects.as_slice());

        options.loads = objects.iter().copied().filter(|object| !has_object(held, object)).collect();
        options.unequips = objects.iter().any(|object| !has_object(next, object));

        held = if options.unequips { &[] } else { objects };
    }
}

fn has_object(objects: &[&str], object: &str) -> bool {
    objects.iter().any(|other| other.eq_ignore_ascii_case(object))
}

fn same_objects(a: &[&str], b: &[&str]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

#[cfg(test)]
mod tests {
    use fnis_list::combinator::flags::FNISAnimFlagSet;

    use super::*;

    /// `(options, objects)` of each animation. e.g. `("o,h", "Mead Bread")`
    fn resolve(anim_type: FNISAnimType, animations: &[(&str, &'static str)]) -> Vec<AnimOptions<'static>> {
        let animation = |&(flags, objects): &(&str, &'static str)| {
            let flags = flags.split(',').fold(FNISAnimFlags::empty(), |flags, flag| {
                flags
                    | match flag {
                        "h" => FNISAnimFlags::HeadTracking,
                        "st" => FNISAnimFlags::Sticky,
                        _ => FNISAnimFlags::empty(),
                    }
            });
            FNISAnimation {
                anim_type,
                flag_set: FNISAnimFlagSet { flags, ..Default::default() },
                anim_event: "sample",
                anim_file: "sample.hkx",
                anim_objects: objects.split_whitespace().collect(),
                anim_vars: vec![],
                motions: vec![],
                rotations: vec![],
            }
        };
        resolve_options(&FurnitureAnimation { animations: animations.iter().map(animation).collect() })
    }

    /// e.g. `+Mead -` when `Mead` appears at the start and all disappears at the end.
    fn objects(options: &[AnimOptions<'_>]) -> Vec<String> {
        let text = |options: &AnimOptions<'_>| {
            let loads = options.loads.iter().map(|object| format!("+{object}"));
            loads.chain(options.unequips.then(|| "-".to_owned())).collect::<Vec<_>>().join(" ")
        };
        options.iter().map(text).collect()
    }

    /// `(h-, h+)`
    fn head_tracking(options: &[AnimOptions<'_>]) -> Vec<(bool, bool)> {
        options.iter().map(|options| (options.head_tracking_off, options.head_tracking_on)).collect()
    }

    #[test]
    fn head_tracking_is_off_for_the_whole_group() {
        let options = resolve(FNISAnimType::Furniture, &[("", ""), ("", ""), ("", "")]);
        assert_eq!(head_tracking(&options), [(true, false), (false, false), (false, true)]);
    }

    #[test]
    fn head_tracking_stays_with_h() {
        let options = resolve(FNISAnimType::Furniture, &[("h", ""), ("h", ""), ("h", "")]);
        assert_eq!(head_tracking(&options), [(false, false); 3]);

        let options = resolve(FNISAnimType::Furniture, &[("", ""), ("h", ""), ("", "")]);
        assert_eq!(head_tracking(&options), [(true, true), (false, false), (true, true)]);
    }

    #[test]
    fn the_same_objects_stay_to_the_end() {
        for anim_type in [FNISAnimType::Furniture, FNISAnimType::FurnitureOptimized] {
            let options = resolve(anim_type, &[("", "Mead"), ("", "mead"), ("", "Mead")]);
            assert_eq!(objects(&options), ["+Mead", "", "-"]);
        }
    }

    #[test]
    fn objects_that_differ_change_at_each_animation() {
        let options = resolve(FNISAnimType::Furniture, &[("", ""), ("", "Mead"), ("", "Mead"), ("", "")]);
        assert_eq!(objects(&options), ["-", "+Mead -", "+Mead -", "-"]);
    }

    #[test]
    fn optimized_changes_only_what_differs() {
        let resolve = |animations: &[_]| objects(&resolve(FNISAnimType::FurnitureOptimized, animations));

        assert_eq!(resolve(&[("", ""), ("", "Mead"), ("", "Mead"), ("", "")]), ["", "+Mead", "-", ""]);
        assert_eq!(resolve(&[("", "Mead"), ("", "Mead Bread"), ("", "Bread")]), ["+Mead", "+Bread -", "+Bread -"]);
    }

    #[test]
    fn sticky_objects_stay_after_the_last_animation() {
        let options = resolve(FNISAnimType::Furniture, &[("", "Mead"), ("st", "Mead"), ("st", "Mead")]);
        assert_eq!(objects(&options), ["+Mead", "", ""]);

        let options = resolve(FNISAnimType::Furniture, &[("", ""), ("st", "Mead"), ("st", "Mead")]);
        assert_eq!(objects(&options), ["-", "+Mead -", "+Mead"]);
    }
}
