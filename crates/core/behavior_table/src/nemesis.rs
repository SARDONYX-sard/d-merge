//! The names that Nemesis has for the templates: the directories of a patch.
//!
//! ```text
//! Nemesis_Engine/mod/<code>/0_master/#0106.txt               3rd person, and creatures
//! Nemesis_Engine/mod/<code>/_1stperson/0_master/#0095.txt    1st person
//! ```
use crate::{Behavior, find};

/// A template that Nemesis knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    /// e.g. `meshes/actors/character/behaviors/0_master.hkx`
    pub path: &'static str,
    /// `None`: it is no behavior, but a character or a project. e.g. `defaultmale`
    pub behavior: Option<&'static Behavior>,
}

const fn new(path: &'static str) -> Template {
    Template { path, behavior: find(path) }
}

type Table = phf::Map<&'static str, Template>;

/// By the name of the directory, whatever its case. e.g. `0_master`, or `MagicBehavior` as in `Nemesis_Engine/mod/pscd`
#[must_use]
pub fn template(name: &str, is_1st_person: bool) -> Option<&'static Template> {
    let table = if is_1st_person { &FIRST_PERSON } else { &THIRD_PERSON };
    // Nearly all mods have the case of Nemesis: only the others need to look at each.
    table
        .get(name)
        .or_else(|| table.entries().find_map(|(known, template)| known.eq_ignore_ascii_case(name).then_some(template)))
}

/// The directory of a template, and is it of the 1st person: the reverse of [`template`].
///
/// Neither the case nor the extension of `path` matter. e.g. `meshes/actors/character/behaviors/0_master.bin` ->
/// `("0_master", false)`
#[must_use]
pub fn directory(path: &str) -> Option<(&'static str, bool)> {
    let path = without_extension(path);
    let in_table = |table: &'static Table| {
        let mut entries = table.entries();
        entries.find(|(_, template)| without_extension(template.path).eq_ignore_ascii_case(path)).map(|(name, _)| *name)
    };
    in_table(&THIRD_PERSON).map(|name| (name, false)).or_else(|| in_table(&FIRST_PERSON).map(|name| (name, true)))
}

fn without_extension(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(path, _)| path)
}

#[rustfmt::skip]
static FIRST_PERSON: Table = phf::phf_map! {
    "0_master" => new("meshes/actors/character/_1stperson/behaviors/0_master.hkx"),
    "1hm_behavior" => new("meshes/actors/character/_1stperson/behaviors/1hm_behavior.hkx"),
    "1hm_locomotion" => new("meshes/actors/character/_1stperson/behaviors/1hm_locomotion.hkx"),
    "bashbehavior" => new("meshes/actors/character/_1stperson/behaviors/bashbehavior.hkx"),
    "blockbehavior" => new("meshes/actors/character/_1stperson/behaviors/blockbehavior.hkx"),
    "bow_direction_behavior" => new("meshes/actors/character/_1stperson/behaviors/bow_direction_behavior.hkx"),
    "crossbow_direction_behavior" => new("meshes/actors/character/_1stperson/behaviors/crossbow_direction_behavior.hkx"),
    "firstperson" => new("meshes/actors/character/_1stperson/characters/firstperson.hkx"),
    "firstperson_Project" => new("meshes/actors/character/_1stperson/firstperson_Project.hkx"),
    "horsebehavior" => new("meshes/actors/character/_1stperson/behaviors/horsebehavior.hkx"),
    "idlebehavior" => new("meshes/actors/character/_1stperson/behaviors/idlebehavior.hkx"),
    "magicbehavior" => new("meshes/actors/character/_1stperson/behaviors/magicbehavior.hkx"),
    "magicmountedbehavior" => new("meshes/actors/character/_1stperson/behaviors/magicmountedbehavior.hkx"),
    "mt_behavior" => new("meshes/actors/character/_1stperson/behaviors/mt_behavior.hkx"),
    "shout_behavior" => new("meshes/actors/character/_1stperson/behaviors/shout_behavior.hkx"),
    "shoutmounted_behavior" => new("meshes/actors/character/_1stperson/behaviors/shoutmounted_behavior.hkx"),
    "sprintbehavior" => new("meshes/actors/character/_1stperson/behaviors/sprintbehavior.hkx"),
    "staggerbehavior" => new("meshes/actors/character/_1stperson/behaviors/staggerbehavior.hkx"),
    "weapequip" => new("meshes/actors/character/_1stperson/behaviors/weapequip.hkx"),
};

#[rustfmt::skip]
static THIRD_PERSON: Table = phf::phf_map! {
    "0_master" => new("meshes/actors/character/behaviors/0_master.hkx"),
    "1hm_behavior" => new("meshes/actors/character/behaviors/1hm_behavior.hkx"),
    "1hm_locomotion" => new("meshes/actors/character/behaviors/1hm_locomotion.hkx"),
    "atronachflamebehavior" => new("meshes/actors/atronachflame/behaviors/atronachflamebehavior.hkx"),
    "atronachfrostbehavior" => new("meshes/actors/atronachfrost/behaviors/atronachfrostbehavior.hkx"),
    "atronachstormbehavior" => new("meshes/actors/atronachstorm/behaviors/atronachstormbehavior.hkx"),
    "bashbehavior" => new("meshes/actors/character/behaviors/bashbehavior.hkx"),
    "bcbehavior" => new("meshes/actors/dlc02/dwarvenballistacenturion/behaviors/bcbehavior.hkx"),
    "bearbehavior" => new("meshes/actors/bear/behaviors/bearbehavior.hkx"),
    "benthiclurkerbehavior" => new("meshes/actors/dlc02/benthiclurker/behaviors/benthiclurkerbehavior.hkx"),
    "blockbehavior" => new("meshes/actors/character/behaviors/blockbehavior.hkx"),
    "boarbehavior" => new("meshes/actors/dlc02/boarriekling/behaviors/boarbehavior.hkx"),
    "bow_direction_behavior" => new("meshes/actors/character/behaviors/bow_direction_behavior.hkx"),
    "chaurusbehavior" => new("meshes/actors/chaurus/behaviors/chaurusbehavior.hkx"),
    "chaurusflyerbehavior" => new("meshes/actors/dlc01/chaurusflyer/behaviors/chaurusflyerbehavior.hkx"),
    "chickenbehavior" => new("meshes/actors/ambient/chicken/behaviors/chickenbehavior.hkx"),
    "crossbow_direction_behavior" => new("meshes/actors/character/behaviors/crossbow_direction_behavior.hkx"),
    "deerbehavior" => new("meshes/actors/deer/behaviors/deerbehavior.hkx"),
    "defaultfemale" => new("meshes/actors/character/characters female/defaultfemale.hkx"),
    "defaultmale" => new("meshes/actors/character/characters/defaultmale.hkx"),
    "dogbehavior" => new("meshes/actors/canine/behaviors/dogbehavior.hkx"),
    "dragon_priest" => new("meshes/actors/dragonpriest/behaviors/dragon_priest.hkx"),
    "dragonbehavior" => new("meshes/actors/dragon/behaviors/dragonbehavior.hkx"),
    "draugr" => new("meshes/actors/draugr/characters/draugr.hkx"), // To Support `Draugr MCO-DXP` Edge case
    "draugr_skeleton" => new("meshes/actors/draugr/characterskeleton/draugr_skeleton.hkx"), // To support `Draugr MCO-DXP` Edge case
    "draugrbehavior" => new("meshes/actors/draugr/behaviors/draugrbehavior.hkx"),
    "dwarvenspiderbehavior" => new("meshes/actors/dwarvenspider/behaviors/dwarvenspiderbehavior.hkx"),
    "falmerbehavior" => new("meshes/actors/falmer/behaviors/falmerbehavior.hkx"),
    "frostbitespiderbehavior" => new("meshes/actors/frostbitespider/behaviors/frostbitespiderbehavior.hkx"),
    "giantbehavior" => new("meshes/actors/giant/behaviors/giantbehavior.hkx"),
    "goatbehavior" => new("meshes/actors/goat/behaviors/goatbehavior.hkx"),
    "h-cowbehavior" => new("meshes/actors/cow/behaviors/h-cowbehavior.hkx"),
    "h-cowbehavior_lod" => new("meshes/actors/cow/behaviors/h-cowbehavior_lod.hkx"),
    "harebehavior" => new("meshes/actors/ambient/hare/behaviors/harebehavior.hkx"),
    "havgravenbehavior" => new("meshes/actors/hagraven/behaviors/havgravenbehavior.hkx"),
    "hmdaedra" => new("meshes/actors/dlc02/hmdaedra/behaviors/hmdaedra.hkx"),
    "horkerbehavior" => new("meshes/actors/horker/behaviors/horkerbehavior.hkx"),
    "horsebehavior" => new("meshes/actors/character/behaviors/horsebehavior.hkx"),
    "icewraithbehavior" => new("meshes/actors/icewraith/behaviors/icewraithbehavior.hkx"),
    "idlebehavior" => new("meshes/actors/character/behaviors/idlebehavior.hkx"),
    "magic_readied_direction_behavior" => new("meshes/actors/character/behaviors/magic_readied_direction_behavior.hkx"),
    "magicbehavior" => new("meshes/actors/character/behaviors/magicbehavior.hkx"),
    "magicmountedbehavior" => new("meshes/actors/character/behaviors/magicmountedbehavior.hkx"),
    "mammothbehavior" => new("meshes/actors/mammoth/behaviors/mammothbehavior.hkx"),
    "mt_behavior" => new("meshes/actors/character/behaviors/mt_behavior.hkx"),
    "mudcrabbehavior" => new("meshes/actors/mudcrab/behaviors/mudcrabbehavior.hkx"),
    "netchbehavior" => new("meshes/actors/dlc02/netch/behaviors/netchbehavior.hkx"),
    "rieklingbehavior" => new("meshes/actors/dlc02/riekling/behaviors/rieklingbehavior.hkx"),
    "sabrecatbehavior" => new("meshes/actors/sabrecat/behaviors/sabrecatbehavior.hkx"),
    "scbehavior" => new("meshes/actors/dwarvenspherecenturion/behaviors/scbehavior.hkx"),
    "scribbehavior" => new("meshes/actors/dlc02/scrib/behaviors/scribbehavior.hkx"),
    "shout_behavior" => new("meshes/actors/character/behaviors/shout_behavior.hkx"),
    "shoutmounted_behavior" => new("meshes/actors/character/behaviors/shoutmounted_behavior.hkx"),
    "skeeverbehavior" => new("meshes/actors/skeever/behaviors/skeeverbehavior.hkx"),
    "slaughterfishbehavior" => new("meshes/actors/slaughterfish/behaviors/slaughterfishbehavior.hkx"),
    "sprigganbehavior" => new("meshes/actors/spriggan/behaviors/sprigganbehavior.hkx"),
    "sprintbehavior" => new("meshes/actors/character/behaviors/sprintbehavior.hkx"),
    "staggerbehavior" => new("meshes/actors/character/behaviors/staggerbehavior.hkx"),
    "steambehavior" => new("meshes/actors/dwarvensteamcenturion/behaviors/steambehavior.hkx"),
    "trollbehavior" => new("meshes/actors/troll/behaviors/trollbehavior.hkx"),
    "vampirebrutebehavior" => new("meshes/actors/dlc01/vampirebrute/behaviors/vampirebrutebehavior.hkx"),
    "weapequip" => new("meshes/actors/character/behaviors/weapequip.hkx"),
    "werewolf" => new("meshes/actors/werewolfbeast/characters/werewolf.hkx"),
    "werewolfbeastproject" => new("meshes/actors/werewolfbeast/werewolfbeastproject.hkx"),
    "werewolfbehavior" => new("meshes/actors/werewolfbeast/behaviors/werewolfbehavior.hkx"),
    "wispbehavior" => new("meshes/actors/wisp/behaviors/wispbehavior.hkx"),
    "witchlightbehavior" => new("meshes/actors/witchlight/behaviors/witchlightbehavior.hkx"),
    "wolfbehavior" => new("meshes/actors/canine/behaviors wolf/wolfbehavior.hkx"),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_found_in_any_case() {
        let magic = template("MagicBehavior", false).unwrap();
        assert_eq!(magic.path, "meshes/actors/character/behaviors/magicbehavior.hkx");
        assert_eq!(magic.behavior.map(|behavior| behavior.string_data), Some("#0077"));
        assert_eq!(template("0_master", true).unwrap().behavior.map(|behavior| behavior.string_data), Some("#0095"));
        assert_eq!(template("unknown", false), None);
    }

    /// Else a wrong path in a table is only seen in a merge: `$variableID[..]$` stays as it is.
    #[test]
    fn only_characters_and_projects_have_no_ids() {
        for (name, template) in THIRD_PERSON.entries().chain(FIRST_PERSON.entries()) {
            assert_eq!(template.path.contains("/behaviors"), template.behavior.is_some(), "{name}");
        }
    }

    #[test]
    fn the_directory_of_a_template() {
        assert_eq!(directory("meshes/actors/character/behaviors/0_master.hkx"), Some(("0_master", false)));
        assert_eq!(directory("meshes/actors/character/_1stperson/behaviors/0_Master.bin"), Some(("0_master", true)));
        assert_eq!(directory("meshes/actors/bear/behaviors/quadrupedbehavior.hkx"), None);
    }
}
