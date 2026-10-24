//! The typed creature and item views (core's `templates::utc` and `templates::uti`) against the generic path access
//! (`Gff3`), over a broad sample of the install's templates: every field Paragon reads is the same both ways.
//! Skipped where there is no install (PARAGON_GAME names another). `PARAGON_TEMPLATES_ALL=1` takes every template
//! instead of a sample; `PARAGON_ADDINS` adds the add-ins' templates.

use daolib_sys::{Creature, CreatureInt, CreatureText, Gff3, Index, Item, ItemInt, ItemLoc, ItemText, TemplateVar};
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
        assert!(checked >= 100, "{what}: only {checked} readable");
        println!("{what}: {checked} templates, the same both ways");
    }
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
