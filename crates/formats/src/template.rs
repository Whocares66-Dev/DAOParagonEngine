//! The toolset's templates: a creature (`.utc`), an item (`.uti`), a placeable (`.utp`), a store (`.utm`) and a trigger
//! (`.utt`), read through typed views of their fields, and any field of any of them by its label through the generic
//! access ([`crate::gff3::Struct`], which every view hands out).
//!
//! Sources: the game's files; DAOLib's reading (`src/dao/core/TemplateView.h` and the views generated from the
//! install's templates, `src/dao/core/generated/Gff3Schema.h`, at daa5266; Paragon's use of them through the shim's
//! `dl_template_*`); and the exe's own readers, which say what a field means and what it takes where the template
//! lacks it: `CCObject::ReadFields` (0x0069AAD0), `CCCreature::ReadFields` (0x006C06F0), `CAppearance::ReadFromGff3`,
//! `CCCreatureStats::LoadFromTemplate` (0x0071F520) and `LoadTemplateAbilityList` (0x0071ECD0), `CCItem::ReadFields`
//! (0x007572D0), `ReadEntryFields` (0x00753710) and `LoadFromListEntry` (0x00753800), `CCPlaceable::ReadFields`
//! (0x00750370), `Store::ReadFields` (0x007EBDD0), `CCTrigger::ReadFields` (0x007993C0) and
//! `ScriptVariableTable::ReadFromGff3` (0x00704240); the field reads themselves are `CResGFF::ReadField*`
//! (DAODecomp `src/Resources/CResGFF.cpp`).
//!
//! # The files
//!
//! Every template of the install is GFF version 3.2 ([`crate::gff3`]), none GFF4: of the readable archives' copies
//! 7,304 `.utc`, 3,015 `.uti`, 5,201 `.utp`, 2,087 `.utt` and 127 `.utm`, each typed by its first four letters
//! (`"UTC "`). The install has no other kind of template (`.utw`, `.uts`, `.ute`, `.utd` are the earlier games' and
//! absent); its areas (`.are`) and characters (`.bic`) are GFF3 too, and are not templates.
//!
//! # Reading
//!
//! The exe reads a template's field by its label and only as the type it asks for (`CResGFF::ReadFieldBYTE` 0x00A36E90
//! wants a Byte, `ReadFieldINT` 0x00A37050 an Int, `ReadFieldCExoString` 0x00A371F0 a String, `ReadFieldCResRef`
//! 0x00A37130 a ResRef, each finding the first field of the label, `FindFieldIndex` 0x00A36AD0): a field of another
//! type is as good as absent, and it then takes its default. So does a view here: each field is read as the type the
//! exe reads it as (the install's templates all have it so), and is `None` where the template lacks it or holds it as
//! another type. The doc of each field says what the exe takes then: most often the value the object already has,
//! which for an object made from a template alone is its class's own (`keeps the object's`).
//!
//! Text is the file's 8-bit bytes made a `String` (a byte that is not UTF-8 replaced): the templates' names and tags
//! are ASCII. A localised string is given whole ([`gff3::LocString`]); the exe keeps its string id and its first
//! string alone (`ReadFieldCExoLocString` 0x00A37300).

use crate::bytes::ReadError;
use crate::gff3;

/// The kinds of template the install has, by the file's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `.utc`, `"UTC "`.
    Creature,
    /// `.uti`, `"UTI "`.
    Item,
    /// `.utp`, `"UTP "`.
    Placeable,
    /// `.utm`, `"UTM "`.
    Store,
    /// `.utt`, `"UTT "`.
    Trigger,
}

impl Kind {
    /// The kind a GFF3's type names (`"UTC"`, its trailing space dropped); none for another type.
    pub fn of(file_type: &str) -> Option<Self> {
        Some(match file_type {
            "UTC" => Self::Creature,
            "UTI" => Self::Item,
            "UTP" => Self::Placeable,
            "UTM" => Self::Store,
            "UTT" => Self::Trigger,
            _ => return None,
        })
    }

    /// The files' extension, without its dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Creature => "utc",
            Self::Item => "uti",
            Self::Placeable => "utp",
            Self::Store => "utm",
            Self::Trigger => "utt",
        }
    }
}

/// A template file: its GFF3 and its kind. The views take its top struct.
#[derive(Clone, Debug)]
pub struct Template<'a> {
    file: gff3::File<'a>,
}

impl<'a> Template<'a> {
    /// The template in `bytes`. An error for bytes that are no GFF3 (the exe's template reader is GFF3's).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ReadError> {
        gff3::File::parse(bytes).map(|file| Self { file })
    }

    /// The kind its type names; none for a GFF3 of another type, whose top struct the views still read.
    pub fn kind(&self) -> Option<Kind> {
        Kind::of(self.file.file_type())
    }

    pub fn file(&self) -> &gff3::File<'a> {
        &self.file
    }

    /// The top struct, every field by its label.
    pub fn root(&self) -> gff3::Struct<'a> {
        self.file.root()
    }

    pub fn creature(&self) -> Creature<'a> {
        Creature(self.root())
    }

    pub fn item(&self) -> Item<'a> {
        Item(self.root())
    }

    pub fn placeable(&self) -> Placeable<'a> {
        Placeable(self.root())
    }

    pub fn store(&self) -> Store<'a> {
        Store(self.root())
    }

    pub fn trigger(&self) -> Trigger<'a> {
        Trigger(self.root())
    }
}

fn byte(s: &gff3::Struct<'_>, label: &str) -> Option<u8> {
    s.u8(label)
}

fn short(s: &gff3::Struct<'_>, label: &str) -> Option<i16> {
    s.i16(label)
}

fn int(s: &gff3::Struct<'_>, label: &str) -> Option<i32> {
    s.i32(label)
}

fn dword(s: &gff3::Struct<'_>, label: &str) -> Option<u32> {
    s.u32(label)
}

fn float(s: &gff3::Struct<'_>, label: &str) -> Option<f32> {
    s.f32(label)
}

/// A String field's text (`ReadFieldCExoString`).
fn text(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.string(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

/// A ResRef field's text (`ReadFieldCResRef`).
fn resref(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.resref(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

fn loc<'a>(s: &gff3::Struct<'a>, label: &str) -> Option<gff3::LocString<'a>> {
    s.loc(label)
}

/// A view's field accessors: each `name: read("Label") -> Type`, its doc saying what the exe takes where it is none.
macro_rules! fields {
    ($view:ident<$lt:lifetime> { $( $(#[$doc:meta])* $name:ident: $read:ident($label:literal) -> $ty:ty; )* }) => {
        impl<$lt> $view<$lt> {
            $( $(#[$doc])* pub fn $name(&self) -> Option<$ty> { $read(&self.0, $label) } )*
        }
    };
}

/// A view: a struct of a template read by its fields' labels, and the struct itself for any other field.
macro_rules! view {
    ($(#[$doc:meta])* $view:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        pub struct $view<'a>(gff3::Struct<'a>);

        impl<'a> $view<'a> {
            /// A struct read as this view.
            pub fn of(s: gff3::Struct<'a>) -> Self {
                Self(s)
            }

            /// The struct, every field by its label.
            pub fn fields(&self) -> &gff3::Struct<'a> {
                &self.0
            }
        }
    };
}

view!(
    /// A creature template's top struct (`.utc`).
    Creature
);
view!(
    /// A creature's `Appearance Data` struct (`CAppearance::ReadFromGff3`).
    AppearanceData
);
view!(
    /// An item template's top struct (`.uti`).
    Item
);
view!(
    /// A placeable template's top struct (`.utp`).
    Placeable
);
view!(
    /// A store template's top struct (`.utm`).
    Store
);
view!(
    /// A trigger template's top struct (`.utt`).
    Trigger
);
view!(
    /// An entry of a list of items: a creature's `Equip_ItemList` or `ItemList`, a placeable's `ItemList`, a store
    /// panel's `ItemList` (`CCItem::LoadFromListEntry` 0x00753800, `ReadEntryFields` 0x00753710).
    InventoryEntry
);
view!(
    /// An entry of `Appearance Data`'s `PartList`: its struct id names the head part.
    PartEntry
);
view!(
    /// An entry of an item's `PropertiesList`.
    PropertyEntry
);
view!(
    /// A panel of a store's `StoreList`.
    StorePanel
);
view!(
    /// An entry of a template's `VarTable`: a script variable the object starts with
    /// (`ScriptVariableTable::ReadFromGff3` 0x00704240).
    VarEntry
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
        self.0.list("Equip_ItemList").into_iter().map(InventoryEntry).collect()
    }

    /// ItemList: the items it carries (`ItemLocation::LoadItemsFromTemplate` 0x00761EC0).
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry).collect()
    }

    /// The numbers of a list of one kind of ability, in the list's order, an entry without the number as none: the
    /// exe takes -1 for one and adds no ability for -1 (`LoadTemplateAbilityList` 0x0071ECD0).
    pub fn abilities(&self, list: AbilityList) -> Vec<Option<i32>> {
        let (label, number) = list.labels();
        self.0.list(label).iter().map(|e| e.i32(number)).collect()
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

impl InventoryEntry<'_> {
    /// The struct's id: an equipped item's INVENTORY_SLOT_*.
    pub fn id(&self) -> u32 {
        self.0.id()
    }

    /// The item's template as `LoadFromListEntry` (0x00753800) takes it: TemplateResRef where the entry has one,
    /// else InventoryRes (a store's stock names it so); none where it has neither, and the item is then made of no
    /// template.
    pub fn resource(&self) -> Option<String> {
        self.template_res_ref().or_else(|| self.inventory_res())
    }
}

fields!(InventoryEntry<'a> {
    /// TemplateResRef: the item's template.
    template_res_ref: resref("TemplateResRef") -> String;
    /// InventoryRes: the item's template in a store's stock.
    inventory_res: resref("InventoryRes") -> String;
    /// StackSize. Keeps the item template's (`ReadEntryFields`).
    stack_size: int("StackSize") -> i32;
    /// Droppable, tested against 0. Keeps the item template's.
    droppable: byte("Droppable") -> u8;
    /// Stealable, tested against 0. Keeps the item template's.
    stealable: byte("Stealable") -> u8;
    /// Infinite: a store's stock that never runs out, tested against 0. Keeps the item template's.
    infinite: byte("Infinite") -> u8;
    /// SetNumber: the weapon set an equipped item is in. The exe takes -1 (`LoadEquipItemList` 0x006BCC30).
    set_number: int("SetNumber") -> i32;
});

fields!(Item<'a> {
    /// LocalizedName. Keeps the item's name, `"<CCItem>"` until then (`CCItem::ReadFields`).
    localized_name: loc("LocalizedName") -> gff3::LocString<'a>;
    /// Description. Keeps the item's.
    description: loc("Description") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's (`CCObject::ReadFields`).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present (`CCObject::ReadFields`).
    template_res_ref: resref("TemplateResRef") -> String;
    /// Script. No read of it was found in the item's readers (its events go to `EventScript`).
    script: resref("Script") -> String;
    /// Icon, its extension cut at the last '.'. The exe takes "" and keeps the item's icon for an empty one
    /// (`CCItem::ReadFields`).
    icon: text("Icon") -> String;
    /// BaseItem, a row of the base items table. Keeps the item's; an item whose row the table lacks is not made
    /// (`CCItem::ReadFields` returns 0).
    base_item: int("BaseItem") -> i32;
    /// Plot, tested against 0. Keeps the object's (`CCObject::ReadFields`).
    plot: byte("Plot") -> u8;
    /// Cost: the item's base cost. Keeps the item's cost.
    cost: int("Cost") -> i32;
    /// Material. Keeps the item's.
    material: int("Material") -> i32;
    /// MaterialProgress. Keeps the item's.
    material_progress: int("MaterialProgress") -> i32;
    /// ModelVariation. Keeps the item's.
    model_variation: byte("ModelVariation") -> u8;
    /// Heraldry. Keeps the item's.
    heraldry: byte("Heraldry") -> u8;
    /// TintOverride. Keeps the item's.
    tint_override: int("TintOverride") -> i32;
    /// AbilityID. Keeps the item's; one below 0 is taken as 200000, no ability.
    ability_id: int("AbilityID") -> i32;
    /// CraftingRecipeID. Keeps the item's.
    crafting_recipe_id: int("CraftingRecipeID") -> i32;
    /// OnHitEffectID. The exe takes 200000, none; with an OnHitPower above 0 it adds a property of its own.
    on_hit_effect_id: int("OnHitEffectID") -> i32;
    /// OnHitPower. The exe takes 0.
    on_hit_power: int("OnHitPower") -> i32;
    /// InvSubgroup. Keeps the item's.
    inv_subgroup: int("InvSubgroup") -> i32;
    /// Damaged, tested against 0. The exe takes 0.
    damaged: byte("Damaged") -> u8;
    /// Unique. The exe takes 0.
    unique: byte("Unique") -> u8;
    /// BodyTintMask. Keeps the item's (0, no override).
    body_tint_mask: int("BodyTintMask") -> i32;
    /// BodyTint. Keeps the item's.
    body_tint: int("BodyTint") -> i32;
});

impl<'a> Item<'a> {
    /// PropertiesList, in the file's order.
    pub fn properties_list(&self) -> Vec<PropertyEntry<'a>> {
        self.0.list("PropertiesList").into_iter().map(PropertyEntry).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

fields!(PropertyEntry<'a> {
    /// PropertyID. The exe takes -1, and adds no property where this or the power is -1 (`CCItem::ReadFields`).
    property_id: int("PropertyID") -> i32;
    /// PropertyPower. The exe takes -1.
    property_power: int("PropertyPower") -> i32;
});

fields!(Placeable<'a> {
    /// LocName. Keeps the object's name (`CCObject::ReadFields`).
    loc_name: loc("LocName") -> gff3::LocString<'a>;
    /// Description. No read of it was found in the placeable's readers.
    description: loc("Description") -> gff3::LocString<'a>;
    /// LocPopupText. Keeps the placeable's (`CCPlaceable::ReadFields`).
    loc_popup_text: loc("LocPopupText") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's (`CCObject::ReadFields`).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present.
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// Conversation. Keeps the object's.
    conversation: resref("Conversation") -> String;
    /// KeyName: the tag of the key that opens it. Keeps the placeable's.
    key_name: text("KeyName") -> String;
    /// GroupId. Keeps the object's.
    group_id: dword("GroupId") -> u32;
    /// TeamId. Keeps the object's.
    team_id: int("TeamId") -> i32;
    /// Plot, tested against 0. Keeps the object's.
    plot: byte("Plot") -> u8;
    /// Rank. Keeps the placeable's.
    rank: int("Rank") -> i32;
    /// TreasureCategory. Keeps the placeable's.
    treasure_category: int("TreasureCategory") -> i32;
    /// Health. Keeps the placeable's.
    health: short("Health") -> i16;
    /// MaxHealth. Keeps the placeable's.
    max_health: short("MaxHealth") -> i16;
    /// Appearance, a row of the placeable types table, which the exe keeps as 16 bits. Keeps the placeable's.
    appearance: dword("Appearance") -> u32;
    /// AutoRemoveKey. Keeps the placeable's.
    auto_remove_key: byte("AutoRemoveKey") -> u8;
    /// KeyRequired. Keeps the placeable's.
    key_required: byte("KeyRequired") -> u8;
    /// PickLock. Keeps the placeable's.
    pick_lock: int("PickLock") -> i32;
    /// Locked. No read of it was found in `CCPlaceable::ReadFields`.
    locked: byte("Locked") -> u8;
    /// Useable, tested against 0 (the object interactive). Keeps the placeable's.
    useable: byte("Useable") -> u8;
    /// HasInventory. No read of it was found in `CCPlaceable::ReadFields`.
    has_inventory: byte("HasInventory") -> u8;
    /// IsBodyBag. Keeps the placeable's.
    is_body_bag: byte("IsBodyBag") -> u8;
    /// Type. No read of it was found in `CCPlaceable::ReadFields` (the exe takes the base type from the placeable
    /// types table's row).
    placeable_type: byte("Type") -> u8;
    /// TrapFlag: the placeable has a trap. Keeps the placeable's.
    trap_flag: byte("TrapFlag") -> u8;
});

impl<'a> Placeable<'a> {
    /// ItemList: what it holds, each entry's struct id its slot (`ItemLocation::LoadItemsFromTemplate`).
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

fields!(Store<'a> {
    /// LocName. Keeps the object's name (`CCObject::ReadFields`).
    loc_name: loc("LocName") -> gff3::LocString<'a>;
    /// Tag. Keeps the object's.
    tag: text("Tag") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// MarkUp. Keeps the store's (`Store::ReadFields`).
    mark_up: int("MarkUp") -> i32;
    /// MarkDown. Keeps the store's.
    mark_down: int("MarkDown") -> i32;
});

impl<'a> Store<'a> {
    /// The BaseItem of each WillNotBuy entry, none for an entry without one: the exe takes 0 and keeps every entry
    /// (`Store::ReadFields`).
    pub fn will_not_buy(&self) -> Vec<Option<i32>> {
        self.0.list("WillNotBuy").iter().map(|e| e.i32("BaseItem")).collect()
    }

    /// The BaseItem of each WillOnlyBuy entry, as WillNotBuy's.
    pub fn will_only_buy(&self) -> Vec<Option<i32>> {
        self.0.list("WillOnlyBuy").iter().map(|e| e.i32("BaseItem")).collect()
    }

    /// StoreList: its panels, in order.
    pub fn store_list(&self) -> Vec<StorePanel<'a>> {
        self.0.list("StoreList").into_iter().map(StorePanel).collect()
    }

    /// Every panel's items, the panels' in their order: the stock as `Store::ReadFields` loads it.
    pub fn stock(&self) -> Vec<InventoryEntry<'a>> {
        self.store_list().iter().flat_map(StorePanel::item_list).collect()
    }

    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

impl<'a> StorePanel<'a> {
    /// The panel's ItemList.
    pub fn item_list(&self) -> Vec<InventoryEntry<'a>> {
        self.0.list("ItemList").into_iter().map(InventoryEntry).collect()
    }
}

fields!(Trigger<'a> {
    /// Tag. The exe takes "" (`CCTrigger::ReadFields`, after `CCObject::ReadFields` kept the object's).
    tag: text("Tag") -> String;
    /// TemplateResRef. Taken only where present.
    template_res_ref: resref("TemplateResRef") -> String;
    /// EventScript. Taken only where present and not empty.
    event_script: resref("EventScript") -> String;
    /// GroupId. Keeps the object's.
    group_id: dword("GroupId") -> u32;
});

impl<'a> Trigger<'a> {
    /// VarTable.
    pub fn var_table(&self) -> Vec<VarEntry<'a>> {
        var_table(&self.0)
    }
}

fn var_table<'a>(s: &gff3::Struct<'a>) -> Vec<VarEntry<'a>> {
    s.list("VarTable").into_iter().map(VarEntry).collect()
}

/// A variable's type as a template's VarTable numbers it (`ScriptVariableTable::ReadFromGff3`'s switch).
const VAR_INT: u8 = 1;
const VAR_FLOAT: u8 = 2;
const VAR_STRING: u8 = 3;
const VAR_OBJECT: u8 = 4;
const VAR_LOCATION: u8 = 5;
const VAR_PLAYER: u8 = 6;
const VAR_EVENT: u8 = 8;
const VAR_COMMAND: u8 = 9;
const VAR_EFFECT: u8 = 10;
const VAR_ITEM_PROPERTY: u8 = 11;
const VAR_RESOURCE: u8 = 12;

/// A script variable as the exe sets it from a template.
#[derive(Clone, Debug, PartialEq)]
pub enum Variable {
    /// Type 1: Value as an Int, 0 where none.
    Int(i32),
    /// Type 2: Value as a Float, 0.0 where none.
    Float(f32),
    /// Type 3: Value as a String, "" where none.
    String(String),
    /// Type 4: an object variable, always set to OBJECT_INVALID (-1), whatever its Value.
    Object,
    /// Type 12: a resource, its Value as a String (not a ResRef), "" where none.
    Resource(String),
    /// Types 5 (a location), 6 (a player, a Dword), 8 (an event), 9 (a command), 10 (an effect) and 11 (an item
    /// property): values of their own the exe reads from Value, which this reader does not; the game's templates
    /// have none of them.
    Other(u8),
}

fields!(VarEntry<'a> {
    /// Name. The exe takes "".
    name: text("Name") -> String;
    /// Type. The exe takes 0, which sets no variable.
    var_type: byte("Type") -> u8;
});

impl VarEntry<'_> {
    /// The variable as `ScriptVariableTable::ReadFromGff3` (0x00704240) sets it: by its Type, its Value read as that
    /// type asks with the exe's defaults. None for a Type the exe sets nothing for (none, 0, 7, 13 and up).
    pub fn value(&self) -> Option<Variable> {
        let s = &self.0;
        Some(match self.var_type()? {
            VAR_INT => Variable::Int(int(s, "Value").unwrap_or(0)),
            VAR_FLOAT => Variable::Float(float(s, "Value").unwrap_or(0.0)),
            VAR_STRING => Variable::String(text(s, "Value").unwrap_or_default()),
            VAR_OBJECT => Variable::Object,
            VAR_RESOURCE => Variable::Resource(text(s, "Value").unwrap_or_default()),
            kind @ (VAR_LOCATION | VAR_PLAYER | VAR_EVENT | VAR_COMMAND | VAR_EFFECT | VAR_ITEM_PROPERTY) => {
                Variable::Other(kind)
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff3::Type;

    /// A GFF3 V3.2 made in a test: structs of fields, the field data, and the list indices.
    struct Builder {
        file_type: [u8; 4],
        structs: Vec<(u32, Vec<u32>)>,
        fields: Vec<(u32, String, u32)>,
        data: Vec<u8>,
        lists: Vec<u8>,
    }

    impl Builder {
        fn new(file_type: &[u8; 4]) -> Self {
            Self {
                file_type: *file_type,
                structs: Vec::new(),
                fields: Vec::new(),
                data: Vec::new(),
                lists: Vec::new(),
            }
        }

        /// Adds a struct of an id and gives its index; the first is the top struct.
        fn add(&mut self, id: u32) -> usize {
            self.structs.push((id, Vec::new()));
            self.structs.len() - 1
        }

        fn field(&mut self, s: usize, label: &str, kind: Type, word: u32) {
            self.fields.push((kind as u32, label.to_owned(), word));
            let index = (self.fields.len() - 1) as u32;
            self.structs[s].1.push(index);
        }

        fn byte(&mut self, s: usize, label: &str, v: u8) {
            self.field(s, label, Type::Byte, u32::from(v));
        }

        fn short(&mut self, s: usize, label: &str, v: i16) {
            self.field(s, label, Type::Short, u32::from(v as u16));
        }

        fn int(&mut self, s: usize, label: &str, v: i32) {
            self.field(s, label, Type::Int, v as u32);
        }

        fn dword(&mut self, s: usize, label: &str, v: u32) {
            self.field(s, label, Type::Dword, v);
        }

        fn text(&mut self, s: usize, label: &str, v: &str) {
            let at = self.data.len() as u32;
            self.data.extend_from_slice(&(v.len() as u32).to_le_bytes());
            self.data.extend_from_slice(v.as_bytes());
            self.field(s, label, Type::String, at);
        }

        fn resref(&mut self, s: usize, label: &str, v: &str) {
            let at = self.data.len() as u32;
            self.data.push(v.len() as u8);
            self.data.extend_from_slice(v.as_bytes());
            self.field(s, label, Type::ResRef, at);
        }

        /// A localised string of a string id and no strings of its own.
        fn loc(&mut self, s: usize, label: &str, strref: u32) {
            let at = self.data.len() as u32;
            for word in [8, strref, 0] {
                self.data.extend_from_slice(&word.to_le_bytes());
            }
            self.field(s, label, Type::LocString, at);
        }

        fn child(&mut self, s: usize, label: &str, child: usize) {
            self.field(s, label, Type::Struct, child as u32);
        }

        fn list(&mut self, s: usize, label: &str, entries: &[usize]) {
            let at = self.lists.len() as u32;
            self.lists.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for entry in entries {
                self.lists.extend_from_slice(&(*entry as u32).to_le_bytes());
            }
            self.field(s, label, Type::List, at);
        }

        fn bytes(&self) -> Vec<u8> {
            const HEADER: usize = 56;
            let mut labels: Vec<&str> = Vec::new();
            let mut field_bytes = Vec::new();
            for (kind, label, word) in &self.fields {
                let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
                    labels.push(label);
                    labels.len() - 1
                });
                for w in [*kind, index as u32, *word] {
                    field_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let mut label_bytes = Vec::new();
            for label in labels {
                let mut padded = [0u8; 16];
                padded[..label.len()].copy_from_slice(label.as_bytes());
                label_bytes.extend_from_slice(&padded);
            }
            let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
            for (id, of) in &self.structs {
                let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
                if of.len() != 1 {
                    for index in of {
                        indices.extend_from_slice(&index.to_le_bytes());
                    }
                }
                for w in [*id, word, of.len() as u32] {
                    struct_bytes.extend_from_slice(&w.to_le_bytes());
                }
            }
            let parts: [(&[u8], usize); 6] = [
                (&struct_bytes, 12),
                (&field_bytes, 12),
                (&label_bytes, 16),
                (&self.data, 1),
                (&indices, 1),
                (&self.lists, 1),
            ];
            let mut out = self.file_type.to_vec();
            out.extend_from_slice(b"V3.2");
            let mut at = HEADER;
            for (part, entry) in &parts {
                out.extend_from_slice(&(at as u32).to_le_bytes());
                out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
                at += part.len();
            }
            for (part, _) in &parts {
                out.extend_from_slice(part);
            }
            out
        }
    }

    /// A creature template: its own fields, its look with a part, an equipped and a carried item, a talent, a skill
    /// with no number, and three variables.
    fn creature() -> Vec<u8> {
        let mut b = Builder::new(b"UTC ");
        let top = b.add(0xFFFF_FFFF);
        b.loc(top, "LocName", 12345);
        b.text(top, "Tag", "gen00fl_alistair");
        b.resref(top, "EventScript", "gen00fl_alistair");
        b.resref(top, "DialogResRef", "gen00fl_alistair");
        b.dword(top, "GroupId", 7);
        b.int(top, "TeamId", -1);
        b.byte(top, "Plot", 1);
        b.byte(top, "IsPlotGiver", 0);
        b.short(top, "MaxHealth", 140);
        b.int(top, "Race", 3);
        b.byte(top, "CharType", 1);
        // Rank written as a Byte where the exe reads an Int: as good as absent.
        b.byte(top, "Rank", 2);
        let look = b.add(0);
        b.child(top, "Appearance Data", look);
        b.byte(look, "Gender", 1);
        b.int(look, "Appearance_Type", 1);
        b.text(look, "HeadMorph", "hm_alistair");
        let part = b.add(3);
        b.byte(part, "PartVariation", 2);
        b.list(look, "PartList", &[part]);
        let worn = b.add(1);
        b.resref(worn, "TemplateResRef", "gen_im_arm_cht_lgt_rlr");
        b.int(worn, "SetNumber", 0);
        b.byte(worn, "Droppable", 1);
        let carried = b.add(0);
        b.resref(carried, "TemplateResRef", "gen_it_pot_heal");
        b.int(carried, "StackSize", 3);
        b.list(top, "Equip_ItemList", &[worn]);
        b.list(top, "ItemList", &[carried]);
        let talent = b.add(0);
        b.int(talent, "TalentNumber", 3000);
        b.list(top, "TalentList", &[talent]);
        let skill = b.add(0);
        b.list(top, "SkillList", &[skill]);
        let whole = b.add(0);
        b.text(whole, "Name", "COUNT");
        b.byte(whole, "Type", 1);
        b.int(whole, "Value", 4);
        let real = b.add(0);
        b.text(real, "Name", "SPEED");
        b.byte(real, "Type", 2);
        let resource = b.add(0);
        b.text(resource, "Name", "SCRIPT");
        b.byte(resource, "Type", 12);
        b.resref(resource, "Value", "as_a_resref");
        b.list(top, "VarTable", &[whole, real, resource]);
        b.bytes()
    }

    /// A creature's fields shall be read as the types the exe reads them as, a field the template lacks or holds as
    /// another type being none, and its look, items and abilities with their struct ids.
    #[test]
    fn a_creatures_fields_are_read_as_the_exe_reads_them_and_another_type_is_none() {
        let bytes = creature();
        let t = Template::parse(&bytes).unwrap();
        assert_eq!(t.kind(), Some(Kind::Creature));
        let c = t.creature();
        assert_eq!(c.loc_name().map(|l| l.strref), Some(12345));
        assert_eq!(
            (
                c.tag().as_deref(),
                c.event_script().as_deref(),
                c.dialog_res_ref().as_deref()
            ),
            (
                Some("gen00fl_alistair"),
                Some("gen00fl_alistair"),
                Some("gen00fl_alistair")
            )
        );
        assert_eq!(
            (c.group_id(), c.team_id(), c.plot(), c.is_plot_giver()),
            (Some(7), Some(-1), Some(1), Some(0))
        );
        assert_eq!(
            (c.max_health(), c.health(), c.race(), c.char_type()),
            (Some(140), None, Some(3), Some(1))
        );
        assert_eq!((c.rank(), c.fields().int("Rank")), (None, Some(2)));
        assert_eq!(c.conversation(), None);
        let look = c.appearance_data().unwrap();
        assert_eq!(
            (
                look.gender(),
                look.appearance_type(),
                look.head_morph().as_deref(),
                look.hair_color()
            ),
            (Some(1), Some(1), Some("hm_alistair"), None)
        );
        let parts: Vec<_> = look.part_list().iter().map(|p| (p.id(), p.part_variation())).collect();
        assert_eq!(parts, [(3, Some(2))]);
        let worn = c.equip_item_list();
        assert_eq!(
            worn.iter()
                .map(|e| (e.id(), e.resource(), e.set_number(), e.droppable(), e.stack_size()))
                .collect::<Vec<_>>(),
            [(1, Some("gen_im_arm_cht_lgt_rlr".to_owned()), Some(0), Some(1), None)]
        );
        assert_eq!(
            c.item_list()
                .iter()
                .map(super::InventoryEntry::stack_size)
                .collect::<Vec<_>>(),
            [Some(3)]
        );
        assert_eq!(c.abilities(AbilityList::Talents), [Some(3000)]);
        assert_eq!(c.abilities(AbilityList::Skills), [None]);
        assert!(c.abilities(AbilityList::Spells).is_empty());
    }

    /// A variable shall be set by its type, its value read as that type asks and the exe's default where it is none:
    /// a float with no value is 0.0, and a resource held as a ResRef is "", as the exe reads a resource as a String.
    #[test]
    fn a_variable_is_set_by_its_type_with_the_exes_defaults() {
        let bytes = creature();
        let t = Template::parse(&bytes).unwrap();
        let vars: Vec<_> = t.creature().var_table().iter().map(|v| (v.name(), v.value())).collect();
        assert_eq!(
            vars,
            [
                (Some("COUNT".to_owned()), Some(Variable::Int(4))),
                (Some("SPEED".to_owned()), Some(Variable::Float(0.0))),
                (Some("SCRIPT".to_owned()), Some(Variable::Resource(String::new()))),
            ]
        );
    }

    /// An item's entry shall name its template by TemplateResRef or else InventoryRes, a store's stock shall be its
    /// panels' items in order, and an entry of WillNotBuy without a base item shall be kept as none.
    #[test]
    fn a_stores_stock_is_its_panels_items_in_order_and_an_entry_names_its_template_either_way() {
        let mut b = Builder::new(b"UTM ");
        let top = b.add(0xFFFF_FFFF);
        b.int(top, "MarkUp", 150);
        b.int(top, "MarkDown", 50);
        let (first, second) = (b.add(0), b.add(1));
        let (a, c, d) = (b.add(0), b.add(1), b.add(2));
        b.resref(a, "InventoryRes", "gen_it_a");
        b.byte(a, "Infinite", 1);
        b.resref(c, "TemplateResRef", "gen_it_c");
        b.resref(c, "InventoryRes", "gen_it_not");
        b.int(d, "StackSize", 5);
        b.list(first, "ItemList", &[a]);
        b.list(second, "ItemList", &[c, d]);
        b.list(top, "StoreList", &[first, second]);
        let (none, some) = (b.add(0), b.add(0));
        b.int(some, "BaseItem", 3);
        b.list(top, "WillNotBuy", &[none, some]);
        let bytes = b.bytes();
        let t = Template::parse(&bytes).unwrap();
        assert_eq!(t.kind(), Some(Kind::Store));
        let s = t.store();
        assert_eq!((s.mark_up(), s.mark_down()), (Some(150), Some(50)));
        assert_eq!(
            s.stock()
                .iter()
                .map(|e| (e.resource(), e.infinite(), e.stack_size()))
                .collect::<Vec<_>>(),
            [
                (Some("gen_it_a".to_owned()), Some(1), None),
                (Some("gen_it_c".to_owned()), None, None),
                (None, None, Some(5))
            ]
        );
        assert_eq!(s.will_not_buy(), [None, Some(3)]);
        assert!(s.will_only_buy().is_empty());
    }

    /// An item, a placeable and a trigger shall give their fields as the file has them, and the kind shall follow the
    /// file's type, none for a type that is no template.
    #[test]
    fn an_item_a_placeable_and_a_trigger_give_their_fields() {
        let mut b = Builder::new(b"UTI ");
        let top = b.add(0xFFFF_FFFF);
        b.int(top, "BaseItem", 1);
        b.text(top, "Icon", "i_sword.dds");
        b.byte(top, "ModelVariation", 2);
        b.loc(top, "LocalizedName", 99);
        let property = b.add(0);
        b.int(property, "PropertyID", 1009);
        b.int(property, "PropertyPower", 3);
        b.list(top, "PropertiesList", &[property]);
        let bytes = b.bytes();
        let t = Template::parse(&bytes).unwrap();
        let item = t.item();
        assert_eq!(
            (
                item.base_item(),
                item.icon().as_deref(),
                item.model_variation(),
                item.cost()
            ),
            (Some(1), Some("i_sword.dds"), Some(2), None)
        );
        assert_eq!(item.localized_name().map(|l| l.strref), Some(99));
        assert_eq!(
            item.properties_list()
                .iter()
                .map(|p| (p.property_id(), p.property_power()))
                .collect::<Vec<_>>(),
            [(Some(1009), Some(3))]
        );

        let mut b = Builder::new(b"UTP ");
        let top = b.add(0xFFFF_FFFF);
        b.dword(top, "Appearance", 66);
        b.short(top, "Health", -5);
        b.byte(top, "Type", 4);
        let slot = b.add(2);
        b.resref(slot, "TemplateResRef", "gen_it_gold");
        b.list(top, "ItemList", &[slot]);
        let bytes = b.bytes();
        let t = Template::parse(&bytes).unwrap();
        assert_eq!(t.kind(), Some(Kind::Placeable));
        let p = t.placeable();
        assert_eq!(
            (p.appearance(), p.health(), p.placeable_type(), p.locked()),
            (Some(66), Some(-5), Some(4), None)
        );
        assert_eq!(p.item_list().iter().map(InventoryEntry::id).collect::<Vec<_>>(), [2]);

        let mut b = Builder::new(b"UTT ");
        let top = b.add(0xFFFF_FFFF);
        b.text(top, "Tag", "trg_ambush");
        b.dword(top, "GroupId", 0);
        let bytes = b.bytes();
        let t = Template::parse(&bytes).unwrap();
        let g = t.trigger();
        assert_eq!(
            (g.tag().as_deref(), g.group_id(), g.event_script()),
            (Some("trg_ambush"), Some(0), None)
        );

        assert_eq!(Kind::of("ARE"), None);
        assert_eq!(Kind::Trigger.extension(), "utt");
    }

    /// A variable's type shall choose how its value is read: an object is always OBJECT_INVALID whatever its value,
    /// a type of a value of its own is named, and a type the exe sets nothing for gives none.
    #[test]
    fn a_variables_type_chooses_its_value() {
        let mut b = Builder::new(b"UTP ");
        let top = b.add(0xFFFF_FFFF);
        let entries: Vec<usize> = [4u8, 5, 7, 3]
            .into_iter()
            .map(|kind| {
                let e = b.add(0);
                b.byte(e, "Type", kind);
                b.int(e, "Value", 9);
                e
            })
            .collect();
        let untyped = b.add(0);
        b.text(untyped, "Name", "NO_TYPE");
        let mut all = entries;
        all.push(untyped);
        b.list(top, "VarTable", &all);
        let bytes = b.bytes();
        let t = Template::parse(&bytes).unwrap();
        let values: Vec<_> = t.placeable().var_table().iter().map(VarEntry::value).collect();
        assert_eq!(
            values,
            [
                Some(Variable::Object),
                Some(Variable::Other(5)),
                None,
                Some(Variable::String(String::new())),
                None
            ]
        );
    }

    /// The reader shall refuse bytes that are no GFF3, and a template cut short anywhere shall be refused or read
    /// without panicking, every view of it with it.
    #[test]
    fn bytes_that_are_no_gff3_are_refused_and_a_template_cut_short_does_not_panic() {
        assert!(Template::parse(b"GFF V4.0PC  CONV").is_err());
        let good = creature();
        for cut in 0..good.len() {
            if let Ok(t) = Template::parse(&good[..cut]) {
                let c = t.creature();
                let _ = (c.tag(), c.loc_name(), c.appearance_data().map(|a| a.part_list().len()));
                let _ = c.var_table().iter().map(VarEntry::value).count();
                let _ = c.equip_item_list().iter().map(InventoryEntry::resource).count();
            }
        }
    }
}
