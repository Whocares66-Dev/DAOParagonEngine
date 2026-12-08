use crate::gff3;

use super::variables::var_table;
use super::{InventoryEntry, VarEntry, byte, dword, int, list_entries, loc, resref, short, text};

view!(
    /// A creature template's top struct (`.utc`).
    Creature
);
view!(
    /// A creature's `Appearance Data` struct (`CAppearance::ReadFromGff3`).
    AppearanceData
);
view!(
    /// An entry of `Appearance Data`'s `PartList`: its struct id names the head part.
    PartEntry
);

fields!(Creature<'a> {
    /// LocName. Keeps the object's name (`CCObject::ReadFields`).
    loc_name: loc("LocName") -> gff3::LocString<'a>;
    /// Description. No read of it was found in the creature's readers.
    description: loc("Description") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's; read again by `CCCreature::ReadFields` with the object's as its default.
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present (`CCObject::ReadFields`).
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript. Taken only where present and not empty; else the object's (`CCObject::ReadFields`).
    event_script: resref("EventScript") -> String;
    /// Conversation. Keeps the object's (`CCObject::ReadFields`); `DialogResRef` read after it replaces it where
    /// present.
    conversation: resref("Conversation") -> String;
    /// DialogResRef: the creature's conversation where present, lowered (`CCCreature::ReadFields`).
    dialog_res_ref: resref("DialogResRef") -> String;
    /// SoundSet. Read only where the field is a ResRef and not empty, its extension cut at the last '.'; else the
    /// creature's (`CCCreature::ReadFields`).
    sound_set: resref("SoundSet") -> String;
    /// GroupId. Keeps the object's (`CCObject::ReadFields`, `CCCreature::ReadFields`).
    group_id: dword("GroupId") -> u32;
    /// TeamId. Keeps the object's (`CCObject::ReadFields`).
    team_id: int("TeamId") -> i32;
    /// Plot, tested against 0. Keeps the object's (`CCObject::ReadFields`).
    plot: byte("Plot") -> u8;
    /// Immortal. Keeps the object's (`CCObject::ReadFields`).
    immortal: byte("Immortal") -> u8;
    /// IsPlotGiver, tested against 0. Keeps the creature's.
    is_plot_giver: byte("IsPlotGiver") -> u8;
    /// IsSelectable, tested against 0 (the object interactive). Keeps the creature's.
    is_selectable: byte("IsSelectable") -> u8;
    /// NoPermDeath. Keeps the creature's.
    no_perm_death: byte("NoPermDeath") -> u8;
    /// CharType: 1 for a hero (`SetIsPlayerCharacter`). Keeps the creature's.
    char_type: byte("CharType") -> u8;
    /// Rank. Keeps the creature's.
    rank: int("Rank") -> i32;
    /// TreasureCategory. Keeps the creature's.
    treasure_category: int("TreasureCategory") -> i32;
    /// Combatant. Keeps the creature's.
    combatant: int("Combatant") -> i32;
    /// Race. Keeps the creature's racial type.
    race: int("Race") -> i32;
    /// Package. Keeps the creature's.
    package: int("Package") -> i32;
    /// PackageAI. Keeps the creature's.
    package_ai: int("PackageAI") -> i32;
    /// PerceptionClass, a row of the perception table. Keeps the creature's (`CCCreatureStats::LoadFromTemplate`).
    perception_class: byte("PerceptionClass") -> u8;
    /// Health. No read of it was found in the creature's readers: its stats come from the template's PropertyList
    /// (`CreatureProperties::ResetToDefaultsFromTemplate`).
    health: short("Health") -> i16;
    /// MaxHealth. As Health.
    max_health: short("MaxHealth") -> i16;
});

impl<'a> Creature<'a> {
    /// Appearance Data; none where the template has no such struct (the exe then reads every field of it as absent).
    pub fn appearance_data(&self) -> Option<AppearanceData<'a>> {
        self.0.child("Appearance Data").map(AppearanceData)
    }

    /// Equip_ItemList: the items it wears, each entry's struct id its INVENTORY_SLOT_* (`LoadEquipItemList`
    /// 0x006BCC30). An entry that names no struct of the file is left out.
    pub fn equip_item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0
            .list("Equip_ItemList")
            .into_iter()
            .map(InventoryEntry::of)
            .collect()
    }

    /// ItemList: the items it carries (`ItemLocation::LoadItemsFromTemplate` 0x00761EC0).
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry::of).collect()
    }

    /// The numbers of a list of one kind of ability, in the list's order, an entry without the number as none: the
    /// exe takes -1 for one and adds no ability for -1 (`LoadTemplateAbilityList` 0x0071ECD0).
    pub fn abilities(&self, list: AbilityList) -> Vec<Option<i32>> {
        let (label, number) = list.labels();
        list_entries(&self.0, label).map(|entry| entry.i32(number)).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

/// A creature's lists of abilities, numbered as `LoadTemplateAbilityList` (0x0071ECD0) takes its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityList {
    /// 1: TalentList's TalentNumbers.
    Talents = 1,
    /// 2: SpellList's SpellNumbers.
    Spells = 2,
    /// 3: SkillList's SkillIDs.
    Skills = 3,
}

impl AbilityList {
    /// The list's label and its entries' number's.
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Talents => ("TalentList", "TalentNumber"),
            Self::Spells => ("SpellList", "SpellNumber"),
            Self::Skills => ("SkillList", "SkillID"),
        }
    }
}

fields!(AppearanceData<'a> {
    /// Gender. Keeps the creature's.
    gender: byte("Gender") -> u8;
    /// Appearance_Type, a row of the appearance table. Keeps the creature's.
    appearance_type: int("Appearance_Type") -> i32;
    /// BodyTintMask. Keeps the creature's.
    body_tint_mask: int("BodyTintMask") -> i32;
    /// BodyTint. Keeps the creature's.
    body_tint: int("BodyTint") -> i32;
    /// SkinTint. Keeps the creature's.
    skin_tint: int("SkinTint") -> i32;
    /// TattooTint. Keeps the creature's.
    tattoo_tint: int("TattooTint") -> i32;
    /// EyesColor. Keeps the creature's.
    eyes_color: int("EyesColor") -> i32;
    /// HairColor. Keeps the creature's.
    hair_color: int("HairColor") -> i32;
    /// Tattoo. Keeps the creature's.
    tattoo: byte("Tattoo") -> u8;
    /// HeadMorph, a morph's name. Keeps the creature's.
    head_morph: text("HeadMorph") -> String;
});

impl<'a> AppearanceData<'a> {
    /// PartList, every entry the file has; the exe reads the first six alone, each entry's struct id the part
    /// (`CAppearance::ReadFromGff3`).
    pub fn part_list(&self) -> Vec<PartEntry<'a>> {
        self.0.list("PartList").into_iter().map(PartEntry).collect()
    }
}

impl PartEntry<'_> {
    /// The struct's id: the head part.
    pub fn id(&self) -> u32 {
        self.0.id()
    }
}

fields!(PartEntry<'a> {
    /// PartVariation. Keeps the part's (`CAppearance::ReadFromGff3`).
    part_variation: byte("PartVariation") -> u8;
});
