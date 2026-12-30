//! What FNIS can add animations to: humans, creatures, and what else moves.
use crate::Behavior;

/// What a `FNIS_<mod>_<behavior object>_List.txt` is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BehaviorEntry {
    /// The name in FNIS. e.g. `character`, `character/_1stperson`, `wolf`
    pub behavior_object: &'static str,
    /// The directory in `meshes`: that of the mods is `<base_dir>/animations/<mod>`. More than one can share it, as the
    /// `dog` and the `wolf` do. e.g. `actors/character`, `actors/canine`
    pub base_dir: &'static str,
    /// Who has the animations. All of them get what a mod adds: they have the same master behavior, and one that does
    /// not know an animation stands in an A pose.
    ///
    /// Only `character` (male and female) and `draugr` (draugr and skeleton) have two.
    pub characters: &'static [Character],
    /// The behavior that gets the behaviors of the mods, and the events. e.g. `0_master.hkx`
    pub master: &'static Behavior,
    /// The `hkbStateMachine` of [`Self::master`] that gets a state for each mod. e.g. `#0340`
    pub master_root: &'static str,
}

/// A character: it knows the files of its animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Character {
    /// e.g. `meshes/actors/character/characters/defaultmale.hkx`
    pub path: &'static str,
    /// `hkbCharacterStringData`, with the paths of the animations. e.g. `#0029`
    pub string_data: &'static str,
    /// Its project in `animationdatasinglefile.txt`: for `MD` and `RD`. e.g. `DefaultMale~1`
    pub anim_data_key: &'static str,
}

/// The entries of each [`BehaviorEntry::base_dir`]: to look into each directory only once.
///
/// e.g. `[bear]`, `[dog, wolf]`: both are in `actors/canine`
pub fn directories() -> impl Iterator<Item = &'static [BehaviorEntry]> {
    ENTRIES.chunk_by(|a, b| a.base_dir == b.base_dir)
}

impl BehaviorEntry {
    /// By the name in FNIS. e.g. `wolf`
    #[must_use]
    pub fn get(behavior_object: &str) -> Option<&'static Self> {
        ENTRIES.iter().find(|entry| entry.behavior_object == behavior_object)
    }

    /// The directory of the master behavior in [`Self::base_dir`]: the behaviors of the mods are there too.
    ///
    /// e.g. `behaviors`, `behaviors wolf`
    #[must_use]
    pub fn behaviors_dir(&self) -> &'static str {
        self.master.path.rsplit('/').nth(1).unwrap_or_default()
    }

    /// Is it `character`, but not the 1st person?
    #[must_use]
    #[inline]
    pub fn is_3rd_person_character(&self) -> bool {
        self.behavior_object == "character"
    }

    /// Is it `character` or `character/_1stperson`? Only their files have no behavior object in the name.
    ///
    /// e.g. `FNIS_XPMSE_List.txt`, but `FNIS_XPMSE_wolf_List.txt`
    #[must_use]
    #[inline]
    pub fn is_humanoid(&self) -> bool {
        matches!(self.behavior_object, "character" | "character/_1stperson")
    }
}

/// All that FNIS 7.6 knows, with the creature pack. Sorted by [`BehaviorEntry::base_dir`]: see [`directories`].
#[rustfmt::skip]
pub static ENTRIES: &[BehaviorEntry] = &[
    BehaviorEntry {
        behavior_object: "chicken",
        base_dir: "actors/ambient/chicken",
        characters: &[
            Character { path: "meshes/actors/ambient/chicken/characters/chickencharater.hkx", string_data: "#0024", anim_data_key: "ChickenProject~1" },
        ],
        master: Behavior::known("meshes/actors/ambient/chicken/behaviors/chickenbehavior.hkx"),
        master_root: "#0332",
    },
    BehaviorEntry {
        behavior_object: "hare",
        base_dir: "actors/ambient/hare",
        characters: &[
            Character { path: "meshes/actors/ambient/hare/characters/harecharater.hkx", string_data: "#0024", anim_data_key: "HareProject~1" },
        ],
        master: Behavior::known("meshes/actors/ambient/hare/behaviors/harebehavior.hkx"),
        master_root: "#0309",
    },
    BehaviorEntry {
        behavior_object: "atronachflame",
        base_dir: "actors/atronachflame",
        characters: &[
            Character { path: "meshes/actors/atronachflame/characters/atronachflame.hkx", string_data: "#0024", anim_data_key: "AtronachFlame~1" },
        ],
        master: Behavior::known("meshes/actors/atronachflame/behaviors/atronachflamebehavior.hkx"),
        master_root: "#0438",
    },
    BehaviorEntry {
        behavior_object: "atronachfrost",
        base_dir: "actors/atronachfrost",
        characters: &[
            Character { path: "meshes/actors/atronachfrost/characters/atronachfrostcharacter.hkx", string_data: "#0024", anim_data_key: "AtronachFrostProject~1" },
        ],
        master: Behavior::known("meshes/actors/atronachfrost/behaviors/atronachfrostbehavior.hkx"),
        master_root: "#0451",
    },
    BehaviorEntry {
        behavior_object: "atronachstorm",
        base_dir: "actors/atronachstorm",
        characters: &[
            Character { path: "meshes/actors/atronachstorm/characters/atronachstormcharacter.hkx", string_data: "#0024", anim_data_key: "AtronachStormProject~1" },
        ],
        master: Behavior::known("meshes/actors/atronachstorm/behaviors/atronachstormbehavior.hkx"),
        master_root: "#0384",
    },
    BehaviorEntry {
        behavior_object: "bear",
        base_dir: "actors/bear",
        characters: &[
            Character { path: "meshes/actors/bear/characters/bearcharacter.hkx", string_data: "#0029", anim_data_key: "BearProject~1" },
        ],
        master: Behavior::known("meshes/actors/bear/behaviors/bearbehavior.hkx"),
        master_root: "#0151",
    },
    BehaviorEntry {
        behavior_object: "dog",
        base_dir: "actors/canine",
        characters: &[
            Character { path: "meshes/actors/canine/characters dog/dog.hkx", string_data: "#0029", anim_data_key: "DogProject~1" },
        ],
        master: Behavior::known("meshes/actors/canine/behaviors/dogbehavior.hkx"),
        master_root: "#0144",
    },
    BehaviorEntry {
        behavior_object: "wolf",
        base_dir: "actors/canine",
        characters: &[
            Character { path: "meshes/actors/canine/characters wolf/wolf.hkx", string_data: "#0029", anim_data_key: "WolfProject~1" },
        ],
        master: Behavior::known("meshes/actors/canine/behaviors wolf/wolfbehavior.hkx"),
        master_root: "#0169",
    },
    // `master_root`: not the root generator (`#2521`), as for all others. FNIS adds the states of mods to this one.
    BehaviorEntry {
        behavior_object: "character",
        base_dir: "actors/character",
        characters: &[
            Character { path: "meshes/actors/character/characters/defaultmale.hkx", string_data: "#0029", anim_data_key: "DefaultMale~1" },
            Character { path: "meshes/actors/character/characters female/defaultfemale.hkx", string_data: "#0029", anim_data_key: "DefaultFemale~1" },
        ],
        master: Behavior::known("meshes/actors/character/behaviors/0_master.hkx"),
        master_root: "#0340",
    },
    BehaviorEntry {
        behavior_object: "character/_1stperson",
        base_dir: "actors/character/_1stperson",
        characters: &[
            Character { path: "meshes/actors/character/_1stperson/characters/firstperson.hkx", string_data: "#0029", anim_data_key: "FirstPerson~1" },
        ],
        master: Behavior::known("meshes/actors/character/_1stperson/behaviors/0_master.hkx"),
        master_root: "#0167",
    },
    BehaviorEntry {
        behavior_object: "chaurus",
        base_dir: "actors/chaurus",
        characters: &[
            Character { path: "meshes/actors/chaurus/characters/chaurus.hkx", string_data: "#0024", anim_data_key: "ChaurusProject~1" },
        ],
        master: Behavior::known("meshes/actors/chaurus/behaviors/chaurusbehavior.hkx"),
        master_root: "#0509",
    },
    BehaviorEntry {
        behavior_object: "cow",
        base_dir: "actors/cow",
        characters: &[
            Character { path: "meshes/actors/cow/characters/h_cowcharater.hkx", string_data: "#0029", anim_data_key: "HighlandCowProject~1" },
        ],
        master: Behavior::known("meshes/actors/cow/behaviors/h-cowbehavior.hkx"),
        master_root: "#0152",
    },
    BehaviorEntry {
        behavior_object: "deer",
        base_dir: "actors/deer",
        characters: &[
            Character { path: "meshes/actors/deer/characters/deercharater.hkx", string_data: "#0029", anim_data_key: "DeerProject~1" },
        ],
        master: Behavior::known("meshes/actors/deer/behaviors/deerbehavior.hkx"),
        master_root: "#0145",
    },
    BehaviorEntry {
        behavior_object: "chaurusflyer",
        base_dir: "actors/dlc01/chaurusflyer",
        characters: &[
            Character { path: "meshes/actors/dlc01/chaurusflyer/characters/chaurusflyercharacter.hkx", string_data: "#0024", anim_data_key: "ChaurusFlyer~1" },
        ],
        master: Behavior::known("meshes/actors/dlc01/chaurusflyer/behaviors/chaurusflyerbehavior.hkx"),
        master_root: "#0406",
    },
    BehaviorEntry {
        behavior_object: "vampirebrute",
        base_dir: "actors/dlc01/vampirebrute",
        characters: &[
            Character { path: "meshes/actors/dlc01/vampirebrute/characters/vampirebrutecharacter.hkx", string_data: "#0024", anim_data_key: "VampireBruteProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc01/vampirebrute/behaviors/vampirebrutebehavior.hkx"),
        master_root: "#0527",
    },
    BehaviorEntry {
        behavior_object: "benthiclurker",
        base_dir: "actors/dlc02/benthiclurker",
        characters: &[
            Character { path: "meshes/actors/dlc02/benthiclurker/characters/benthiclurkercharacter.hkx", string_data: "#0024", anim_data_key: "BenthicLurkerProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/benthiclurker/behaviors/benthiclurkerbehavior.hkx"),
        master_root: "#0733",
    },
    BehaviorEntry {
        behavior_object: "boarriekling",
        base_dir: "actors/dlc02/boarriekling",
        characters: &[
            Character { path: "meshes/actors/dlc02/boarriekling/characters/boar.hkx", string_data: "#0024", anim_data_key: "BoarProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/boarriekling/behaviors/boarbehavior.hkx"),
        master_root: "#0584",
    },
    BehaviorEntry {
        behavior_object: "dwarvenballistacenturion",
        base_dir: "actors/dlc02/dwarvenballistacenturion",
        characters: &[
            Character { path: "meshes/actors/dlc02/dwarvenballistacenturion/characters/ballistacenturion.hkx", string_data: "#0029", anim_data_key: "BallistaCenturion~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/dwarvenballistacenturion/behaviors/bcbehavior.hkx"),
        master_root: "#0492",
    },
    BehaviorEntry {
        behavior_object: "hmdaedra",
        base_dir: "actors/dlc02/hmdaedra",
        characters: &[
            Character { path: "meshes/actors/dlc02/hmdaedra/characters/hmdaedracharacter.hkx", string_data: "#0024", anim_data_key: "HMDaedra~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/hmdaedra/behaviors/hmdaedra.hkx"),
        master_root: "#0504",
    },
    BehaviorEntry {
        behavior_object: "netch",
        base_dir: "actors/dlc02/netch",
        characters: &[
            Character { path: "meshes/actors/dlc02/netch/characters/netchcharacter.hkx", string_data: "#0024", anim_data_key: "NetchProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/netch/behaviors/netchbehavior.hkx"),
        master_root: "#0279",
    },
    BehaviorEntry {
        behavior_object: "riekling",
        base_dir: "actors/dlc02/riekling",
        characters: &[
            Character { path: "meshes/actors/dlc02/riekling/characters/rieklingcharacter.hkx", string_data: "#0029", anim_data_key: "RieklingProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/riekling/behaviors/rieklingbehavior.hkx"),
        master_root: "#0769",
    },
    BehaviorEntry {
        behavior_object: "scrib",
        base_dir: "actors/dlc02/scrib",
        characters: &[
            Character { path: "meshes/actors/dlc02/scrib/characters/scrib.hkx", string_data: "#0024", anim_data_key: "ScribProject~1" },
        ],
        master: Behavior::known("meshes/actors/dlc02/scrib/behaviors/scribbehavior.hkx"),
        master_root: "#0605",
    },
    BehaviorEntry {
        behavior_object: "dragon",
        base_dir: "actors/dragon",
        characters: &[
            Character { path: "meshes/actors/dragon/characters/dragontest.hkx", string_data: "#0024", anim_data_key: "DragonProject~1" },
        ],
        master: Behavior::known("meshes/actors/dragon/behaviors/dragonbehavior.hkx"),
        master_root: "#1610",
    },
    BehaviorEntry {
        behavior_object: "dragonpriest",
        base_dir: "actors/dragonpriest",
        characters: &[
            Character { path: "meshes/actors/dragonpriest/characters/dragon_priest.hkx", string_data: "#0029", anim_data_key: "Dragon_Priest~1" },
        ],
        master: Behavior::known("meshes/actors/dragonpriest/behaviors/dragon_priest.hkx"),
        master_root: "#0796",
    },
    BehaviorEntry {
        behavior_object: "draugr",
        base_dir: "actors/draugr",
        characters: &[
            Character { path: "meshes/actors/draugr/characters/draugr.hkx", string_data: "#0024", anim_data_key: "DraugrProject~1" },
            Character { path: "meshes/actors/draugr/characterskeleton/draugr_skeleton.hkx", string_data: "#0024", anim_data_key: "DraugrSkeletonProject~1" },
        ],
        master: Behavior::known("meshes/actors/draugr/behaviors/draugrbehavior.hkx"),
        master_root: "#2026",
    },
    BehaviorEntry {
        behavior_object: "dwarvenspherecenturion",
        base_dir: "actors/dwarvenspherecenturion",
        characters: &[
            Character { path: "meshes/actors/dwarvenspherecenturion/characters/spherecenturion.hkx", string_data: "#0024", anim_data_key: "SphereCenturion~1" },
        ],
        master: Behavior::known("meshes/actors/dwarvenspherecenturion/behaviors/scbehavior.hkx"),
        master_root: "#0797",
    },
    BehaviorEntry {
        behavior_object: "dwarvenspider",
        base_dir: "actors/dwarvenspider",
        characters: &[
            Character { path: "meshes/actors/dwarvenspider/characters/dwarvenspidercenturion.hkx", string_data: "#0029", anim_data_key: "DwarvenSpiderCenturionProject~1" },
        ],
        master: Behavior::known("meshes/actors/dwarvenspider/behaviors/dwarvenspiderbehavior.hkx"),
        master_root: "#0404",
    },
    BehaviorEntry {
        behavior_object: "dwarvensteamcenturion",
        base_dir: "actors/dwarvensteamcenturion",
        characters: &[
            Character { path: "meshes/actors/dwarvensteamcenturion/characters/dwarvensteam.hkx", string_data: "#0024", anim_data_key: "SteamProject~1" },
        ],
        master: Behavior::known("meshes/actors/dwarvensteamcenturion/behaviors/steambehavior.hkx"),
        master_root: "#0552",
    },
    BehaviorEntry {
        behavior_object: "falmer",
        base_dir: "actors/falmer",
        characters: &[
            Character { path: "meshes/actors/falmer/characters/falmer.hkx", string_data: "#0029", anim_data_key: "FalmerProject~1" },
        ],
        master: Behavior::known("meshes/actors/falmer/behaviors/falmerbehavior.hkx"),
        master_root: "#1314",
    },
    BehaviorEntry {
        behavior_object: "frostbitespider",
        base_dir: "actors/frostbitespider",
        characters: &[
            Character { path: "meshes/actors/frostbitespider/characters/frostbitespidercharacter.hkx", string_data: "#0024", anim_data_key: "FrostbiteSpiderProject~1" },
        ],
        master: Behavior::known("meshes/actors/frostbitespider/behaviors/frostbitespiderbehavior.hkx"),
        master_root: "#0412",
    },
    BehaviorEntry {
        behavior_object: "giant",
        base_dir: "actors/giant",
        characters: &[
            Character { path: "meshes/actors/giant/characters/giantcharacter.hkx", string_data: "#0024", anim_data_key: "GiantProject~1" },
        ],
        master: Behavior::known("meshes/actors/giant/behaviors/giantbehavior.hkx"),
        master_root: "#0822",
    },
    BehaviorEntry {
        behavior_object: "goat",
        base_dir: "actors/goat",
        characters: &[
            Character { path: "meshes/actors/goat/characters/goatcharater.hkx", string_data: "#0029", anim_data_key: "GoatProject~1" },
        ],
        master: Behavior::known("meshes/actors/goat/behaviors/goatbehavior.hkx"),
        master_root: "#0140",
    },
    BehaviorEntry {
        behavior_object: "hagraven",
        base_dir: "actors/hagraven",
        characters: &[
            Character { path: "meshes/actors/hagraven/characters/hagravencharacter.hkx", string_data: "#0029", anim_data_key: "HagravenProject~1" },
        ],
        master: Behavior::known("meshes/actors/hagraven/behaviors/havgravenbehavior.hkx"),
        master_root: "#0634",
    },
    BehaviorEntry {
        behavior_object: "horker",
        base_dir: "actors/horker",
        characters: &[
            Character { path: "meshes/actors/horker/characters/horker.hkx", string_data: "#0029", anim_data_key: "HorkerProject~1" },
        ],
        master: Behavior::known("meshes/actors/horker/behaviors/horkerbehavior.hkx"),
        master_root: "#0161",
    },
    BehaviorEntry {
        behavior_object: "horse",
        base_dir: "actors/horse",
        characters: &[
            Character { path: "meshes/actors/horse/characters/horse.hkx", string_data: "#0029", anim_data_key: "HorseProject~1" },
        ],
        master: Behavior::known("meshes/actors/horse/behaviors/horsebehavior.hkx"),
        master_root: "#0537",
    },
    BehaviorEntry {
        behavior_object: "icewraith",
        base_dir: "actors/icewraith",
        characters: &[
            Character { path: "meshes/actors/icewraith/characters/icewraithcharacter.hkx", string_data: "#0024", anim_data_key: "IceWraithProject~1" },
        ],
        master: Behavior::known("meshes/actors/icewraith/behaviors/icewraithbehavior.hkx"),
        master_root: "#0266",
    },
    BehaviorEntry {
        behavior_object: "mammoth",
        base_dir: "actors/mammoth",
        characters: &[
            Character { path: "meshes/actors/mammoth/characters/mammothcharacter.hkx", string_data: "#0029", anim_data_key: "MammothProject~1" },
        ],
        master: Behavior::known("meshes/actors/mammoth/behaviors/mammothbehavior.hkx"),
        master_root: "#0155",
    },
    BehaviorEntry {
        behavior_object: "mudcrab",
        base_dir: "actors/mudcrab",
        characters: &[
            Character { path: "meshes/actors/mudcrab/characters/mudcrabcharacter.hkx", string_data: "#0024", anim_data_key: "MudcrabProject~1" },
        ],
        master: Behavior::known("meshes/actors/mudcrab/behaviors/mudcrabbehavior.hkx"),
        master_root: "#0495",
    },
    BehaviorEntry {
        behavior_object: "sabrecat",
        base_dir: "actors/sabrecat",
        characters: &[
            Character { path: "meshes/actors/sabrecat/characters/sabrecat.hkx", string_data: "#0029", anim_data_key: "SabreCatProject~1" },
        ],
        master: Behavior::known("meshes/actors/sabrecat/behaviors/sabrecatbehavior.hkx"),
        master_root: "#0140",
    },
    BehaviorEntry {
        behavior_object: "skeever",
        base_dir: "actors/skeever",
        characters: &[
            Character { path: "meshes/actors/skeever/characters/skeevercharacter.hkx", string_data: "#0029", anim_data_key: "SkeeverProject~1" },
        ],
        master: Behavior::known("meshes/actors/skeever/behaviors/skeeverbehavior.hkx"),
        master_root: "#0132",
    },
    BehaviorEntry {
        behavior_object: "slaughterfish",
        base_dir: "actors/slaughterfish",
        characters: &[
            Character { path: "meshes/actors/slaughterfish/characters/slaughterfish.hkx", string_data: "#0024", anim_data_key: "SlaughterfishProject~1" },
        ],
        master: Behavior::known("meshes/actors/slaughterfish/behaviors/slaughterfishbehavior.hkx"),
        master_root: "#0286",
    },
    BehaviorEntry {
        behavior_object: "spriggan",
        base_dir: "actors/spriggan",
        characters: &[
            Character { path: "meshes/actors/spriggan/characters/spriggan.hkx", string_data: "#0024", anim_data_key: "Spriggan~1" },
        ],
        master: Behavior::known("meshes/actors/spriggan/behaviors/sprigganbehavior.hkx"),
        master_root: "#0635",
    },
    BehaviorEntry {
        behavior_object: "troll",
        base_dir: "actors/troll",
        characters: &[
            Character { path: "meshes/actors/troll/characters/troll.hkx", string_data: "#0029", anim_data_key: "TrollProject~1" },
        ],
        master: Behavior::known("meshes/actors/troll/behaviors/trollbehavior.hkx"),
        master_root: "#0724",
    },
    BehaviorEntry {
        behavior_object: "vampirelord",
        base_dir: "actors/vampirelord",
        characters: &[
            Character { path: "meshes/actors/vampirelord/characters/vampirelord.hkx", string_data: "#0029", anim_data_key: "VampireLord~1" },
        ],
        master: Behavior::known("meshes/actors/vampirelord/behaviors/vampirelord.hkx"),
        master_root: "#1114",
    },
    BehaviorEntry {
        behavior_object: "werewolfbeast",
        base_dir: "actors/werewolfbeast",
        characters: &[
            Character { path: "meshes/actors/werewolfbeast/characters/werewolf.hkx", string_data: "#0029", anim_data_key: "WerewolfBeastProject~1" },
        ],
        master: Behavior::known("meshes/actors/werewolfbeast/behaviors/werewolfbehavior.hkx"),
        master_root: "#1207",
    },
    BehaviorEntry {
        behavior_object: "wisp",
        base_dir: "actors/wisp",
        characters: &[
            Character { path: "meshes/actors/wisp/characters/wispcharacter.hkx", string_data: "#0024", anim_data_key: "WispProject~1" },
        ],
        master: Behavior::known("meshes/actors/wisp/behaviors/wispbehavior.hkx"),
        master_root: "#0410",
    },
    BehaviorEntry {
        behavior_object: "witchlight",
        base_dir: "actors/witchlight",
        characters: &[
            Character { path: "meshes/actors/witchlight/characters/witchlightcharacter.hkx", string_data: "#0024", anim_data_key: "WitchlightProject~1" },
        ],
        master: Behavior::known("meshes/actors/witchlight/behaviors/witchlightbehavior.hkx"),
        master_root: "#0154",
    },
    BehaviorEntry {
        behavior_object: "tail",
        base_dir: "auxbones/tail",
        characters: &[
            Character { path: "meshes/auxbones/tail/characters/tailcharacter.hkx", string_data: "#0024", anim_data_key: "TailProject~1" },
        ],
        master: Behavior::known("meshes/auxbones/tail/behaviors/tailbehavior.hkx"),
        master_root: "#0506",
    },
    BehaviorEntry {
        behavior_object: "caveworm",
        base_dir: "dlc01/plants/caveworm",
        characters: &[
            Character { path: "meshes/dlc01/plants/caveworm/characters/character01.hkx", string_data: "#0024", anim_data_key: "Caveworm~1" },
        ],
        master: Behavior::known("meshes/dlc01/plants/caveworm/behaviors/behavior00.hkx"),
        master_root: "#0073",
    },
    BehaviorEntry {
        behavior_object: "cavewormgroup",
        base_dir: "dlc01/plants/cavewormgroup",
        characters: &[
            Character { path: "meshes/dlc01/plants/cavewormgroup/characters/character01.hkx", string_data: "#0024", anim_data_key: "Caveworm3Group~1" },
        ],
        master: Behavior::known("meshes/dlc01/plants/cavewormgroup/behaviors/behavior00.hkx"),
        master_root: "#0073",
    },
    BehaviorEntry {
        behavior_object: "cavewormsmall",
        base_dir: "dlc01/plants/cavewormsmall",
        characters: &[
            Character { path: "meshes/dlc01/plants/cavewormsmall/characters/character01.hkx", string_data: "#0024", anim_data_key: "CavewormSmall~1" },
        ],
        master: Behavior::known("meshes/dlc01/plants/cavewormsmall/behaviors/behavior00.hkx"),
        master_root: "#0073",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_is_there_once() {
        for entry in ENTRIES {
            let found = BehaviorEntry::get(entry.behavior_object).unwrap();
            assert!(std::ptr::eq(found, entry), "{}", entry.behavior_object);
        }
    }

    #[test]
    fn all_files_of_an_entry_are_in_its_directory() {
        for entry in ENTRIES {
            let dir = format!("meshes/{}/", entry.base_dir);
            let paths = entry.characters.iter().map(|character| character.path).chain([entry.master.path]);
            assert!(paths.into_iter().all(|path| path.starts_with(&dir)), "{}", entry.behavior_object);
            assert!(!entry.characters.is_empty(), "{}", entry.behavior_object);
        }
    }

    #[test]
    fn each_directory_comes_once() {
        assert!(ENTRIES.is_sorted_by_key(|entry| (entry.base_dir, entry.behavior_object)));

        let names = |entries: &[BehaviorEntry]| entries.iter().map(|entry| entry.behavior_object).collect::<Vec<_>>();
        let shared: Vec<_> = directories().filter(|entries| entries.len() > 1).map(names).collect();
        assert_eq!(shared, [["dog", "wolf"]]);
    }

    #[test]
    fn the_directory_of_behaviors() {
        assert_eq!(BehaviorEntry::get("character").unwrap().behaviors_dir(), "behaviors");
        assert_eq!(BehaviorEntry::get("wolf").unwrap().behaviors_dir(), "behaviors wolf");
    }
}
