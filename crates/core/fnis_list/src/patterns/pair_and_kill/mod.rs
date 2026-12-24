mod flags;

use winnow::{
    ModalResult, Parser,
    ascii::{Caseless, space0, space1},
    combinator::{alt, opt, repeat, seq},
    error::{StrContext, StrContextValue},
    token::take_till,
};

use crate::{
    combinator::comment::skip_ws_and_comments0,
    patterns::pair_and_kill::flags::{FNISPairAndKillMoveAnimFlagSet, parse_anim_flags},
};

#[derive(Debug, PartialEq)]
pub struct FNISPairedAndKillAnimation<'a> {
    pub kind: FNISPairedType,
    pub flag_set: FNISPairAndKillMoveAnimFlagSet<'a>,
    pub anim_event: &'a str,
    pub anim_file: &'a str,
    /// Animation objects
    pub anim_objects: Vec<AnimObject<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FNISPairedType {
    /// paired animation
    Paired,
    /// kill move
    KilMove,
}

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

pub(crate) fn parse_paired_animation<'a>(input: &mut &'a str) -> ModalResult<FNISPairedAndKillAnimation<'a>> {
    seq!(FNISPairedAndKillAnimation {
        _: space0,
        kind: alt((Caseless("pa").value(FNISPairedType::Paired), Caseless("km").value(FNISPairedType::KilMove))),
        _: space1,
        flag_set: parse_anim_flags,
        _: space1,

        anim_event: take_till(1.., [' ' , '\t']).context(StrContext::Label("anim_event: str")),
        _: space1,
        anim_file: take_till(1.., [' ' , '\t', '\r', '\n']).context(StrContext::Label("anim_file: str")),
        _: space0,
        anim_objects: repeat(0.., parse_anim_object_numbered),
        _: opt(skip_ws_and_comments0),
    })
    .context(StrContext::Label("FNIS Paired/KillMove Animation"))
    .context(StrContext::Expected(StrContextValue::Description(
        "Format: pa|km [-<option,option ...>] <AnimEvent> <AnimFile> [<AnimObject>/<number> ...]",
    )))
    .parse_next(input)
}

/// `<AnimObject>/<1 or 2>`
fn parse_anim_object_numbered<'a>(input: &mut &'a str) -> ModalResult<AnimObject<'a>> {
    winnow::seq! {
        AnimObject {
            // Not beyond the line: the next one can have a `/` too. e.g. `km -D2.0,T2_killactor/1.5 ..`
            name: take_till(1.., ['/', ' ', '\t', '\r', '\n']),
            _: "/",
            role: alt((
                "1".value(ActorRole::Active),
                "2".value(ActorRole::Passive),
            ))
            .context(StrContext::Expected(StrContextValue::Description("1 (Active) | 2 (Passive)"))),
            _: space0,
    }}
    .parse_next(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combinator::{Trigger, flags::FNISAnimFlags},
        test_helpers::must_parse,
    };

    #[test]
    fn test_parse_paired_animation_valid() {
        let parsed = must_parse(
            parse_paired_animation,
            "pa -o,D3.466667,Tnpcsoundplay.npckillchop/2.555,T2_killactor/3.333 HugB paired_hugb.hkx AnimObjectSword/1 AnimObjectAxe/2\n",
        );

        let expected = FNISPairedAndKillAnimation {
            kind: FNISPairedType::Paired,
            flag_set: FNISPairAndKillMoveAnimFlagSet {
                flags: FNISAnimFlags::AnimObjects,
                duration: 3.466667,
                triggers: vec![Trigger { event: "npcsoundplay.npckillchop", time: 2.555 }],
                triggers2: vec![Trigger { event: "2_killactor", time: 3.333 }],
            },
            anim_event: "HugB",
            anim_file: "paired_hugb.hkx",
            anim_objects: vec![
                AnimObject { name: "AnimObjectSword", role: ActorRole::Active },
                AnimObject { name: "AnimObjectAxe", role: ActorRole::Passive },
            ],
        };

        assert_eq!(parsed, expected);
    }

    /// As in the list of Enderal: the next line was taken for an AnimObject `km .. T2_killactor`, of the role `2`.
    #[test]
    fn the_next_line_is_no_anim_object() {
        const NEXT: &str = "km -D32.03,T2_killactor/28.13 CaliaMassacre paired_calia_massacre.hkx \r\n";
        let text = format!("pa -D14.8,ac KissFemaleMale paired_kiss_female_male.hkx\r\n\r\n{NEXT}");
        let mut input = text.as_str();

        let paired = parse_paired_animation(&mut input).unwrap();
        assert_eq!(paired.anim_objects, []);
        assert_eq!(input, NEXT);
        assert_eq!(must_parse(parse_paired_animation, NEXT).anim_event, "CaliaMassacre");
    }
}
