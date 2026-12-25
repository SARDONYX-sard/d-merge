// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2023-2025 Pandora Behaviour Engine Contributors
//
// This is based on the logic of Pandora-Behaviour-Engine-Plus.

/// Core FNIS animation types from `<AnimType>` syntax.
///
/// **based on and quoted from** _Fore's_ **"FNIS for Modders_V6.2.pdf"(© Fore)**,
/// which is part of the FNIS (Fores New Idles in Skyrim) modding documentation.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum FNISAnimType {
    /// **b** – Basic: simple idle animation with one animation file.
    Basic,
    /// **s** – Sequenced Animation (SA): first of at least 2 animations played as a sequence.
    Sequenced,
    /// **so** – Sequenced Optimized: SA with AnimObjects and optimized Equip/UnEquip.
    SequencedOptimized,
    /// **fu** – Furniture Animation: first of at least 3 animations played on a furniture object.
    Furniture,
    /// **fuo** – Furniture Animation Optimized: fu with AnimObjects and optimized Equip/UnEquip.
    FurnitureOptimized,
    /// **+** – The second and each later animation of a s/so/fu/fuo or ch definition.
    SequencedContinued,

    /// o - AnimObject: basic animation with one or more AnimObjects
    AnimObject,

    /// **ofa** – Offset Arm Animation: modifies arm position while other animations play.
    OffsetArm,
    /// **pa** – Paired Animation: contains animation data for two actors in one animation file.
    Paired,
    /// **km** – Killmove: paired animation used for the final blow in combat.
    KillMove,
    /// **ch** – Chair Animation.
    Chair,
}

impl FNISAnimType {
    /// From the first word of a line, in any case. e.g. `fu`
    ///
    /// FNIS wants lower case, but for `S`, that is as `so`. (The list of Fort Knox has one.)
    pub(crate) fn from_word(word: &str) -> Option<Self> {
        const WORDS: [(&str, FNISAnimType); 11] = [
            ("b", FNISAnimType::Basic),
            ("s", FNISAnimType::Sequenced),
            ("so", FNISAnimType::SequencedOptimized),
            ("fu", FNISAnimType::Furniture),
            ("fuo", FNISAnimType::FurnitureOptimized),
            ("+", FNISAnimType::SequencedContinued),
            ("o", FNISAnimType::AnimObject),
            ("ofa", FNISAnimType::OffsetArm),
            ("pa", FNISAnimType::Paired),
            ("km", FNISAnimType::KillMove),
            ("ch", FNISAnimType::Chair),
        ];
        if word == "S" {
            return Some(Self::SequencedOptimized);
        }
        WORDS.into_iter().find_map(|(name, anim_type)| name.eq_ignore_ascii_case(word).then_some(anim_type))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_a_whole_word() {
        assert_eq!(FNISAnimType::from_word("b"), Some(FNISAnimType::Basic));
        assert_eq!(FNISAnimType::from_word("FU"), Some(FNISAnimType::Furniture));
        assert_eq!(FNISAnimType::from_word("S"), Some(FNISAnimType::SequencedOptimized));
        assert_eq!(FNISAnimType::from_word("full"), None);
        assert_eq!(FNISAnimType::from_word(""), None);
    }
}
