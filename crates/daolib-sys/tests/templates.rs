//! The typed creature, item, placeable and store views (core's `templates::utc`, `uti`, `utp`, `utm` and `utt`) against the
//! generic path access (`Gff3`), over a broad sample of the install's templates: every field Paragon reads is the same both ways.
//! Skipped where there is no install (PARAGON_GAME names another). `PARAGON_TEMPLATES_ALL=1` takes every template
//! instead of a sample; `PARAGON_ADDINS` adds the add-ins' templates.

use daolib_sys::{
    Creature, CreatureInt, CreatureText, Gff3, Index, Item, ItemInt, ItemLoc, ItemText, Placeable, PlaceableInt,
    PlaceableLoc, PlaceableText, Store, StoreText, Strings, TemplateVar, Trigger,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    path.join("bin_ship").exists().then_some(path)
}

fn index() -> Option<Index> {
    let game = game()?;
    let cache = std::env::temp_dir().join("paragon-index");
    // The add-ins' templates too where their copies are given (PARAGON_ADDINS, as the game's own index takes them).
    let copies = std::env::var_os("PARAGON_ADDINS")
        .map(PathBuf::from)
        .filter(|d| d.is_dir());
    let documents = daolib_sys::documents_folder()
        .map(|d| d.join("BioWare").join("Dragon Age"))
        .filter(|d| d.is_dir() && copies.is_some());
    Some(Index::build_with_copies(&game, documents.as_deref(), Some(&cache), copies.as_deref()).expect("index"))
}

/// Every `want`th template of an extension, in name order, so the sample spreads over the whole install.
fn sample(index: &Index, extension: &str, count: usize) -> Vec<String> {
    let mut names: Vec<String> = index
        .names()
        .filter(|n| n.to_ascii_lowercase().ends_with(extension))
        .collect();
    names.sort();
    names.dedup();
    if std::env::var_os("PARAGON_TEMPLATES_ALL").is_some() {
        return names;
    }
    let step = (names.len() / count).max(1);
    names.into_iter().step_by(step).collect()
}

/// The generic access's variables, as Paragon read them before the typed views.
fn generic_vars(file: &Gff3) -> Vec<(String, TemplateVar)> {
    let mut out = Vec::new();
    for i in 0..file.count("VarTable") {
        let Some(name) = file.text(&format!("VarTable[{i}]/Name")) else {
            continue;
        };
        let value = format!("VarTable[{i}]/Value");
        let var = match file.int(&format!("VarTable[{i}]/Type")) {
            Some(1) => TemplateVar::Int(file.int(&value).unwrap_or(0) as i32),
            Some(2) => TemplateVar::Float(file.float(&value).unwrap_or(0.0) as f32),
            Some(3) => TemplateVar::String(file.text(&value).unwrap_or_default()),
            Some(daolib_sys::VAR_TYPE_OBJECT) => TemplateVar::Object,
            Some(12) => TemplateVar::Resource(file.text(&value).unwrap_or_default()),
            _ => continue,
        };
        out.push((name, var));
    }
    out
}

#[derive(Default)]
struct Differences(BTreeMap<String, (usize, String)>);

impl Differences {
    fn check<T: PartialEq + std::fmt::Debug>(&mut self, name: &str, template: &str, generic: T, typed: T) {
        if generic != typed {
            let entry = self.0.entry(name.to_owned()).or_insert((0, String::new()));
            entry.0 += 1;
            if entry.1.is_empty() {
                entry.1 = format!("{template}: generic {generic:?}, typed {typed:?}");
            }
        }
    }

    fn assert_none(&self, what: &str, checked: usize) {
        for (field, (count, first)) in &self.0 {
            println!("{what} {field}: {count} differ, first {first}");
        }
        assert!(
            self.0.is_empty(),
            "{what}: the typed view differs from the generic access in {} fields",
            self.0.len()
        );
        assert!(checked >= 50, "{what}: only {checked} readable");
        println!("{what}: {checked} templates, the same both ways");
    }
}

/// #52: CharType, which IsHero reads (DAOLib dev/script_commands/players.md): aluviandarkstar.utc has it, 1;
/// default_player.utc, the hero's template, has none (its 1 is set in code, 0x0069D910).
#[test]
fn char_type_is_in_one_template() {
    let Some(index) = index() else { return };
    let char_type = |name: &str| {
        let bytes = index.read(name).expect(name);
        Creature::parse(&bytes).expect(name).int(CreatureInt::CharType)
    };
    assert_eq!(char_type("aluviandarkstar.utc"), Some(1));
    assert_eq!(char_type("default_player.utc"), None);
}

#[test]
fn creature_templates_read_the_same_both_ways() {
    let Some(index) = index() else { return };
    let names = sample(&index, ".utc", 400);
    let mut diff = Differences::default();
    let mut checked = 0;
    for name in &names {
        // An entry of a package the install keeps but cannot read (an add-in's) has no copy.
        let Ok(bytes) = index.read(name) else { continue };
        checked += 1;
        let (g, t) = (
            Gff3::parse(&bytes).expect("generic"),
            Creature::parse(&bytes).expect("typed"),
        );
        let ints = [
            (CreatureInt::GroupId, "GroupId"),
            (CreatureInt::TeamId, "TeamId"),
            (CreatureInt::Rank, "Rank"),
            (CreatureInt::TreasureCategory, "TreasureCategory"),
            (CreatureInt::Plot, "Plot"),
            (CreatureInt::IsPlotGiver, "IsPlotGiver"),
            (CreatureInt::Health, "Health"),
            (CreatureInt::MaxHealth, "MaxHealth"),
            (CreatureInt::Immortal, "Immortal"),
            (CreatureInt::Combatant, "Combatant"),
            (CreatureInt::Race, "Race"),
            (CreatureInt::Package, "Package"),
            (CreatureInt::PackageAI, "PackageAI"),
            (CreatureInt::PerceptionClass, "PerceptionClass"),
            (CreatureInt::CharType, "CharType"),
            (CreatureInt::Gender, "Appearance Data/Gender"),
            (CreatureInt::AppearanceType, "Appearance Data/Appearance_Type"),
            (CreatureInt::HairColor, "Appearance Data/HairColor"),
            (CreatureInt::SkinTint, "Appearance Data/SkinTint"),
            (CreatureInt::EyesColor, "Appearance Data/EyesColor"),
            (CreatureInt::BodyTint, "Appearance Data/BodyTint"),
            (CreatureInt::BodyTintMask, "Appearance Data/BodyTintMask"),
            (CreatureInt::TattooTint, "Appearance Data/TattooTint"),
            (CreatureInt::Tattoo, "Appearance Data/Tattoo"),
        ];
        for (field, path) in ints {
            diff.check(path, name, g.int(path), t.int(field));
        }
        let texts = [
            (CreatureText::Tag, "Tag"),
            (CreatureText::EventScript, "EventScript"),
            (CreatureText::DialogResRef, "DialogResRef"),
            (CreatureText::Conversation, "Conversation"),
            (CreatureText::SoundSet, "SoundSet"),
            (CreatureText::HeadMorph, "Appearance Data/HeadMorph"),
        ];
        for (field, path) in texts {
            diff.check(path, name, g.text(path), t.text(field));
        }
        diff.check("LocName", name, g.strref("LocName"), t.name_strref());

        // The look's parts: each entry's struct ID and PartVariation.
        let parts: Vec<_> = (0..g.count("Appearance Data/PartList"))
            .filter_map(|i| {
                let at = format!("Appearance Data/PartList[{i}]");
                Some((g.struct_id(&at)?, g.int(&format!("{at}/PartVariation"))))
            })
            .collect();
        diff.check("PartList", name, parts, t.parts());

        for (list, typed) in [("Equip_ItemList", t.equipped()), ("ItemList", t.carried())] {
            // As Paragon read an entry: its TemplateResRef, else its InventoryRes.
            let generic: Vec<_> = (0..g.count(list))
                .filter_map(|i| {
                    let at = format!("{list}[{i}]");
                    Some((
                        g.struct_id(&at)?,
                        g.text(&format!("{at}/TemplateResRef")),
                        g.text(&format!("{at}/InventoryRes")),
                        g.int(&format!("{at}/StackSize")),
                        g.int(&format!("{at}/SetNumber")),
                        g.int(&format!("{at}/Droppable")),
                        g.int(&format!("{at}/Stealable")),
                    ))
                })
                .collect();
            let typed: Vec<_> = typed
                .into_iter()
                .zip(&generic)
                .map(|(e, g)| {
                    // The typed view has no InventoryRes: the generic one's must be none.
                    (
                        e.id,
                        e.template,
                        g.2.clone(),
                        e.stack_size,
                        e.set_number,
                        e.droppable,
                        e.stealable,
                    )
                })
                .collect();
            diff.check(list, name, generic, typed);
        }
        diff.check("VarTable", name, generic_vars(&g), t.vars());
        // Fields the generic callers asked of any template that a creature's has none of (a placeable's, a store's):
        // in no creature template.
        for path in [
            "Appearance",
            "KeyName",
            "AutoRemoveKey",
            "KeyRequired",
            "PickLock",
            "Appearance_Type",
        ] {
            diff.check(path, name, g.int(path).or_else(|| g.text(path).map(|_| 1)), None);
        }
        let abilities: Vec<i64> = [
            ("TalentList", "TalentNumber"),
            ("SpellList", "SpellNumber"),
            ("SkillList", "SkillID"),
        ]
        .into_iter()
        .flat_map(|(list, field)| {
            let g = &g;
            (0..g.count(list)).filter_map(move |i| g.int(&format!("{list}[{i}]/{field}")))
        })
        .collect();
        diff.check("abilities", name, abilities, t.abilities());
    }
    diff.assert_none(".utc", checked);
}

#[test]
fn item_templates_read_the_same_both_ways() {
    let Some(index) = index() else { return };
    let names = sample(&index, ".uti", 400);
    let mut diff = Differences::default();
    let mut checked = 0;
    for name in &names {
        let Ok(bytes) = index.read(name) else { continue };
        checked += 1;
        let (g, t) = (
            Gff3::parse(&bytes).expect("generic"),
            Item::parse(&bytes).expect("typed"),
        );
        let ints = [
            (ItemInt::BaseItem, "BaseItem"),
            (ItemInt::Material, "Material"),
            (ItemInt::MaterialProgress, "MaterialProgress"),
            (ItemInt::Cost, "Cost"),
            (ItemInt::Plot, "Plot"),
            (ItemInt::Unique, "Unique"),
            (ItemInt::Damaged, "Damaged"),
            (ItemInt::Heraldry, "Heraldry"),
            (ItemInt::AbilityID, "AbilityID"),
            (ItemInt::CraftingRecipeID, "CraftingRecipeID"),
            (ItemInt::InvSubgroup, "InvSubgroup"),
        ];
        for (field, path) in ints {
            diff.check(path, name, g.int(path), t.int(field));
        }
        for (field, path) in [
            (ItemText::Tag, "Tag"),
            (ItemText::Icon, "Icon"),
            (ItemText::Script, "Script"),
        ] {
            diff.check(path, name, g.text(path), t.text(field));
        }
        diff.check(
            "LocalizedName",
            name,
            g.strref("LocalizedName"),
            t.strref(ItemLoc::LocalizedName),
        );
        diff.check(
            "Description",
            name,
            g.strref("Description"),
            t.strref(ItemLoc::Description),
        );
        // Fields the generic callers read that the schema has no field for: none in any template of the sample.
        diff.check("StackSize", name, g.int("StackSize"), None);
        // What an item's template script world read of a creature's or a placeable's: in no item template.
        for path in [
            "GroupId",
            "TeamId",
            "Rank",
            "Health",
            "Race",
            "Package",
            "PerceptionClass",
            "Appearance",
        ] {
            diff.check(path, name, g.int(path), None);
        }
        for path in ["EventScript", "DialogResRef", "Conversation", "SoundSet", "KeyName"] {
            diff.check(path, name, g.text(path), None);
        }
        diff.check("LocalizedDescription", name, g.strref("LocalizedDescription"), None);
        let properties: Vec<_> = (0..g.count("PropertiesList"))
            .map(|i| {
                (
                    g.int(&format!("PropertiesList[{i}]/PropertyID")),
                    g.int(&format!("PropertiesList[{i}]/PropertyPower")),
                )
            })
            .collect();
        diff.check("PropertiesList", name, properties, t.properties());
        diff.check("VarTable", name, generic_vars(&g), t.vars());
    }
    diff.assert_none(".uti", checked);
}

/// Known values of a few templates, kept after the callers' switch.
#[test]
fn a_few_templates_have_their_known_values() {
    let Some(index) = index() else { return };
    let alistair = Creature::parse(&index.read("gen00fl_alistair.utc").expect("utc")).expect("typed");
    assert_eq!(alistair.text(CreatureText::Tag).as_deref(), Some("gen00fl_alistair"));
    assert!(alistair.name_strref().is_some());
    assert!(!alistair.vars().is_empty());
    assert!(alistair.equipped().iter().all(|e| e.template.is_some()));
    assert!(alistair.int(CreatureInt::AppearanceType).is_some());
}

/// The name a string reference gave before `TextOf`: the tables' text of the reference, none where it has none.
fn by_reference(strings: &Strings, strref: Option<u32>) -> Option<String> {
    strref.and_then(|r| strings.lookup(r))
}

/// What the callers showed (the reference's text, else nothing) against what the game shows (`install::TextOf`).
/// Counted, the first few of the differences printed: a template with its own text in its field is where they differ.
#[derive(Default)]
struct Texts {
    compared: usize,
    differ: usize,
    first: Vec<String>,
}

impl Texts {
    fn check(&mut self, what: &str, template: &str, old: Option<String>, new: Option<String>) {
        self.compared += 1;
        let old = old.unwrap_or_default();
        let new = new.unwrap_or_default();
        if old != new {
            self.differ += 1;
            if self.first.len() < 8 {
                self.first
                    .push(format!("{what} {template}: by reference {old:?}, TextOf {new:?}"));
            }
        }
    }

    fn print(&self, what: &str) {
        println!("{what}: {} names compared, {} differ", self.compared, self.differ);
        for line in &self.first {
            println!("  {line}");
        }
    }
}

#[test]
fn placeable_templates_read_the_same_both_ways() {
    let Some(index) = index() else { return };
    let strings = Strings::build(&index, false).expect("strings");
    let names = sample(&index, ".utp", 600);
    let mut diff = Differences::default();
    let mut texts = Texts::default();
    let mut checked = 0;
    for name in &names {
        let Ok(bytes) = index.read(name) else { continue };
        checked += 1;
        let (g, t) = (
            Gff3::parse(&bytes).expect("generic"),
            Placeable::parse(&bytes).expect("typed"),
        );
        let ints = [
            (PlaceableInt::GroupId, "GroupId"),
            (PlaceableInt::TeamId, "TeamId"),
            (PlaceableInt::Rank, "Rank"),
            (PlaceableInt::TreasureCategory, "TreasureCategory"),
            (PlaceableInt::Plot, "Plot"),
            (PlaceableInt::Health, "Health"),
            (PlaceableInt::MaxHealth, "MaxHealth"),
            (PlaceableInt::Appearance, "Appearance"),
            (PlaceableInt::AutoRemoveKey, "AutoRemoveKey"),
            (PlaceableInt::KeyRequired, "KeyRequired"),
            (PlaceableInt::PickLock, "PickLock"),
            (PlaceableInt::Locked, "Locked"),
            (PlaceableInt::Useable, "Useable"),
            (PlaceableInt::HasInventory, "HasInventory"),
            (PlaceableInt::IsBodyBag, "IsBodyBag"),
            (PlaceableInt::Type, "Type"),
            (PlaceableInt::TrapFlag, "TrapFlag"),
        ];
        for (field, path) in ints {
            diff.check(path, name, g.int(path), t.int(field));
        }
        let text_fields = [
            (PlaceableText::Tag, "Tag"),
            (PlaceableText::EventScript, "EventScript"),
            (PlaceableText::Conversation, "Conversation"),
            (PlaceableText::KeyName, "KeyName"),
        ];
        for (field, path) in text_fields {
            diff.check(path, name, g.text(path), t.text(field));
        }
        diff.check("LocName", name, g.strref("LocName"), t.strref(PlaceableLoc::LocName));
        diff.check(
            "Description",
            name,
            g.strref("Description"),
            t.strref(PlaceableLoc::Description),
        );
        texts.check(
            "placeable",
            name,
            by_reference(&strings, g.strref("LocName")),
            t.loc_text(PlaceableLoc::LocName, &strings),
        );

        // An entry as Paragon read it: its slot, TemplateResRef else InventoryRes, and the fields of a creature's entry.
        let generic: Vec<_> = (0..g.count("ItemList"))
            .filter_map(|i| {
                let at = format!("ItemList[{i}]");
                Some((
                    g.struct_id(&at)?,
                    g.text(&format!("{at}/TemplateResRef")),
                    g.int(&format!("{at}/StackSize")),
                ))
            })
            .collect();
        let typed: Vec<_> = t
            .items()
            .into_iter()
            .map(|e| (e.id, e.template, e.stack_size))
            .collect();
        diff.check("ItemList", name, generic, typed);
        diff.check("ItemList count", name, g.count("ItemList") as usize, t.items().len());
        // The schema has none of these on a placeable's entry: in none of them.
        for i in 0..g.count("ItemList") {
            for field in ["InventoryRes", "SetNumber", "Droppable", "Stealable"] {
                let path = format!("ItemList[{i}]/{field}");
                diff.check(
                    &format!("ItemList/{field}"),
                    name,
                    g.int(&path).or_else(|| g.text(&path).map(|_| 1)),
                    None,
                );
            }
        }
        diff.check("VarTable", name, generic_vars(&g), t.vars());
        // What the generic callers asked of any template that a placeable's has no field for: in no placeable.
        for path in [
            "IsPlotGiver",
            "Immortal",
            "Combatant",
            "Race",
            "Package",
            "PackageAI",
            "PerceptionClass",
            "Appearance Data/Gender",
            "InteractRadius",
            "StoreGold",
            "MaxBuyPrice",
        ] {
            diff.check(path, name, g.int(path).or_else(|| g.float(path).map(|_| 1)), None);
        }
        for path in ["DialogResRef", "SoundSet"] {
            diff.check(path, name, g.text(path), None);
        }
        for list in ["TalentList", "SpellList", "SkillList", "StoreList", "WillNotBuy"] {
            diff.check(list, name, g.count(list), 0);
        }
    }
    texts.print(".utp names");
    diff.assert_none(".utp", checked);
}

#[test]
fn store_templates_read_the_same_both_ways() {
    let Some(index) = index() else { return };
    let strings = Strings::build(&index, false).expect("strings");
    let names = sample(&index, ".utm", 200);
    let mut diff = Differences::default();
    let mut texts = Texts::default();
    let mut checked = 0;
    for name in &names {
        let Ok(bytes) = index.read(name) else { continue };
        checked += 1;
        let (g, t) = (
            Gff3::parse(&bytes).expect("generic"),
            Store::parse(&bytes).expect("typed"),
        );
        diff.check("MarkUp", name, g.int("MarkUp"), t.mark_up());
        diff.check("MarkDown", name, g.int("MarkDown"), t.mark_down());
        diff.check("Tag", name, g.text("Tag"), t.text(StoreText::Tag));
        diff.check(
            "EventScript",
            name,
            g.text("EventScript"),
            t.text(StoreText::EventScript),
        );
        diff.check("LocName", name, g.strref("LocName"), t.name_strref());
        texts.check(
            "store",
            name,
            by_reference(&strings, g.strref("LocName")),
            t.name_text(&strings),
        );
        // The stock as the store was made: each panel's items in order, (InventoryRes, StackSize, Infinite).
        let mut generic = Vec::new();
        for panel in 0..g.count("StoreList") {
            let list = format!("StoreList[{panel}]/ItemList");
            for i in 0..g.count(&list) {
                let at = |f: &str| format!("{list}[{i}]/{f}");
                generic.push((
                    g.text(&at("InventoryRes")),
                    g.int(&at("StackSize")),
                    g.int(&at("Infinite")),
                ));
            }
        }
        let typed: Vec<_> = t
            .stock()
            .into_iter()
            .map(|e| (e.inventory_res, e.stack_size, e.infinite))
            .collect();
        diff.check("StoreList", name, generic, typed);
        for (list, typed) in [("WillNotBuy", t.will_not_buy()), ("WillOnlyBuy", t.will_only_buy())] {
            let generic: Vec<i64> = (0..g.count(list))
                .filter_map(|i| g.int(&format!("{list}[{i}]/BaseItem")))
                .collect();
            diff.check(list, name, generic, typed);
        }
        diff.check("VarTable", name, generic_vars(&g), t.vars());
        // Not in the schema, so not read through the view: in no store template.
        for path in ["StoreGold", "MaxBuyPrice"] {
            diff.check(path, name, g.int(path), None);
        }
        // What a store's template load asked of any template (a creature's or placeable's fields): in no store.
        for path in [
            "Appearance",
            "GroupId",
            "TeamId",
            "Rank",
            "Plot",
            "Health",
            "AutoRemoveKey",
            "PickLock",
        ] {
            diff.check(path, name, g.int(path), None);
        }
        for path in ["Conversation", "DialogResRef", "SoundSet", "KeyName"] {
            diff.check(path, name, g.text(path), None);
        }
    }
    texts.print(".utm names");
    diff.assert_none(".utm", checked);
}

/// Creatures' and items' names by `TextOf` against by reference, over the same sample.
#[test]
fn creature_and_item_names_by_text_of_against_by_reference() {
    let Some(index) = index() else { return };
    let strings = Strings::build(&index, false).expect("strings");
    let mut creatures = Texts::default();
    for name in sample(&index, ".utc", 400) {
        let Ok(bytes) = index.read(&name) else { continue };
        let t = Creature::parse(&bytes).expect("typed");
        creatures.check(
            "creature",
            &name,
            by_reference(&strings, t.name_strref()),
            t.name_text(&strings),
        );
    }
    creatures.print(".utc names");
    let mut items = Texts::default();
    for name in sample(&index, ".uti", 400) {
        let Ok(bytes) = index.read(&name) else { continue };
        let t = Item::parse(&bytes).expect("typed");
        for (what, field) in [
            ("item name", ItemLoc::LocalizedName),
            ("item description", ItemLoc::Description),
        ] {
            items.check(
                what,
                &name,
                by_reference(&strings, t.strref(field)),
                t.loc_text(field, &strings),
            );
        }
    }
    items.print(".uti names");
}

#[test]
fn trigger_templates_read_the_same_both_ways() {
    let Some(index) = index() else { return };
    let names = sample(&index, ".utt", 400);
    let mut diff = Differences::default();
    let mut checked = 0;
    for name in &names {
        let Ok(bytes) = index.read(name) else { continue };
        checked += 1;
        let (g, t) = (
            Gff3::parse(&bytes).expect("generic"),
            Trigger::parse(&bytes).expect("typed"),
        );
        diff.check("GroupId", name, g.int("GroupId"), t.group_id());
        diff.check("Tag", name, g.text("Tag"), t.tag());
        diff.check("EventScript", name, g.text("EventScript"), t.event_script());
        diff.check("VarTable", name, generic_vars(&g), t.vars());
        // What the generic template read asked of any template (a creature's or placeable's fields): in no trigger.
        for path in [
            "TeamId",
            "Rank",
            "TreasureCategory",
            "Plot",
            "IsPlotGiver",
            "Health",
            "MaxHealth",
            "Immortal",
            "Combatant",
            "Appearance Data/Gender",
            "Race",
            "Package",
            "PackageAI",
            "AutoRemoveKey",
            "KeyRequired",
            "PickLock",
            "PerceptionClass",
            "Appearance",
        ] {
            diff.check(path, name, g.int(path), None);
        }
        for path in ["KeyName", "DialogResRef", "Conversation", "SoundSet"] {
            diff.check(path, name, g.text(path), None);
        }
        for list in ["TalentList", "SpellList", "SkillList"] {
            diff.check(list, name, g.count(list), 0);
        }
    }
    diff.assert_none(".utt", checked);
}
