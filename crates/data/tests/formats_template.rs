//! The oracle for paragon-formats' template views: every creature, item, placeable, store and trigger template of the
//! install read both ways, by DAOLib's typed views (through daolib-sys, `templates::utc` and the rest) and by
//! `paragon_formats::template`, and every field Paragon reads compared. Skipped where there is no install
//! (PARAGON_GAME names another).
//!
//! Both read a field only as the type it is held as, and give none for one the template lacks, so the two compare
//! value for value. DAOLib's reading hands text back cut at 255 bytes and drops a list entry's field it does not
//! offer; those are compared as it gives them. Where the exe's rule differs from DAOLib's by design the test states the
//! exe's and counts the variables where it shows instead of failing: a string or resource variable's Value is read
//! by the exe as a String alone (`ScriptVariableTable::ReadFromGff3` 0x00704240), where DAOLib takes a ResRef too, and
//! a float's as a Float alone, where DAOLib takes a Double too.

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::{
    Creature as TheirCreature, CreatureInt, CreatureText, Index, Item as TheirItem, ItemEntry, ItemInt, ItemLoc,
    ItemText, Placeable as TheirPlaceable, PlaceableInt, PlaceableLoc, PlaceableText, Store as TheirStore, StoreText,
    TemplateVar, Trigger as TheirTrigger,
};
use paragon_formats::gff3;
use paragon_formats::template::{AbilityList, InventoryEntry, Template, VarEntry, Variable};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// A text as DAOLib's reading hands it back: cut at a NUL, 255 bytes at most.
fn as_theirs(text: Option<String>) -> Option<String> {
    text.map(|t| {
        let bytes = t.as_bytes();
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len()).min(255);
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    })
}

/// A localised string's id as DAOLib's reading gives it: none where it names no string.
fn strref(loc: Option<gff3::LocString<'_>>) -> Option<u32> {
    loc.map(|l| l.strref).filter(|r| *r != gff3::NO_STRREF)
}

/// Pairs of DAOLib's value and the new reader's, by name; the error names the first that differs.
fn same<T: PartialEq + std::fmt::Debug>(pairs: &[(&str, T, T)]) -> Result<(), String> {
    match pairs.iter().find(|(_, a, b)| a != b) {
        Some((name, a, b)) => Err(format!("{name}: {a:?} against {b:?}")),
        None => Ok(()),
    }
}

/// What a comparison counted.
#[derive(Default)]
struct Tally {
    files: usize,
    /// Variables whose Value the exe reads otherwise than DAOLib, by design.
    by_exe_rule: usize,
}

/// A template's variables both ways: DAOLib's (named, of the types it takes) against the new reader's of the same
/// entries.
fn same_vars(theirs: &[(String, TemplateVar)], ours: &[VarEntry<'_>], tally: &mut Tally) -> Result<(), String> {
    let ours: Vec<(&VarEntry<'_>, String, Variable)> = ours
        .iter()
        .filter_map(|e| {
            let value = e.value().filter(|v| !matches!(v, Variable::Other(_)))?;
            Some((e, e.name()?, value))
        })
        .collect();
    if theirs.len() != ours.len() {
        return Err(format!("{} variables against {}", theirs.len(), ours.len()));
    }
    for ((name, value), (entry, our_name, our_value)) in theirs.iter().zip(&ours) {
        if Some(name.clone()) != as_theirs(Some(our_name.clone())) {
            return Err(format!("variable {name}: the name differs"));
        }
        let agrees = match (value, our_value) {
            (TemplateVar::Int(a), Variable::Int(b)) => a == b,
            (TemplateVar::Float(a), Variable::Float(b)) => a.to_bits() == b.to_bits(),
            (TemplateVar::String(a), Variable::String(b)) | (TemplateVar::Resource(a), Variable::Resource(b)) => {
                Some(a.clone()) == as_theirs(Some(b.clone()))
            }
            (TemplateVar::Object, Variable::Object) => true,
            _ => return Err(format!("variable {name}: the type differs")),
        };
        if agrees {
            continue;
        }
        // The exe reads a string or resource's Value as a String alone, a float's as a Float alone.
        let held = entry.fields().field("Value").and_then(|f| gff3::Type::of(f.kind));
        let exe_rule = matches!(
            (our_value, held),
            (Variable::String(_) | Variable::Resource(_), Some(gff3::Type::ResRef))
                | (Variable::Float(_), Some(gff3::Type::Double))
        );
        if !exe_rule {
            return Err(format!("variable {name}: the value differs"));
        }
        tally.by_exe_rule += 1;
    }
    Ok(())
}

/// A list of items both ways: the struct ids, templates and the fields DAOLib offers for the list (`set_number` an
/// equipped item's, `droppable` and `stealable` a creature's).
fn same_items(theirs: &[ItemEntry], ours: &[InventoryEntry<'_>], creature: bool, equipped: bool) -> Result<(), String> {
    if theirs.len() != ours.len() {
        return Err(format!("{} items against {}", theirs.len(), ours.len()));
    }
    for (i, (t, o)) in theirs.iter().zip(ours).enumerate() {
        let int = |v: Option<i32>, offered: bool| if offered { v.map(i64::from) } else { None };
        let byte = |v: Option<u8>| if creature { v.map(i64::from) } else { None };
        let ours = ItemEntry {
            id: o.id(),
            template: as_theirs(o.template_res_ref()),
            stack_size: int(o.stack_size(), true),
            set_number: int(o.set_number(), equipped),
            droppable: byte(o.droppable()),
            stealable: byte(o.stealable()),
        };
        if *t != ours {
            return Err(format!("item {i}: {t:?} against {ours:?}"));
        }
    }
    Ok(())
}

fn same_creature(bytes: &[u8], t: &Template<'_>, tally: &mut Tally) -> Result<(), String> {
    let theirs = TheirCreature::parse(bytes).map_err(|e| format!("DAOLib refuses it: {e}"))?;
    let c = t.creature();
    let look = c.appearance_data();
    let i = |v: Option<i32>| v.map(i64::from);
    let s = |v: Option<i16>| v.map(i64::from);
    let b = |v: Option<u8>| v.map(i64::from);
    use CreatureInt as N;
    same(&[
        ("GroupId", theirs.int(N::GroupId), c.group_id().map(i64::from)),
        ("TeamId", theirs.int(N::TeamId), i(c.team_id())),
        ("Rank", theirs.int(N::Rank), i(c.rank())),
        (
            "TreasureCategory",
            theirs.int(N::TreasureCategory),
            i(c.treasure_category()),
        ),
        ("Plot", theirs.int(N::Plot), b(c.plot())),
        ("IsPlotGiver", theirs.int(N::IsPlotGiver), b(c.is_plot_giver())),
        ("Health", theirs.int(N::Health), s(c.health())),
        ("MaxHealth", theirs.int(N::MaxHealth), s(c.max_health())),
        ("Immortal", theirs.int(N::Immortal), b(c.immortal())),
        ("Combatant", theirs.int(N::Combatant), i(c.combatant())),
        ("Race", theirs.int(N::Race), i(c.race())),
        ("Package", theirs.int(N::Package), i(c.package())),
        ("PackageAI", theirs.int(N::PackageAI), i(c.package_ai())),
        (
            "PerceptionClass",
            theirs.int(N::PerceptionClass),
            b(c.perception_class()),
        ),
        ("CharType", theirs.int(N::CharType), b(c.char_type())),
        (
            "Gender",
            theirs.int(N::Gender),
            b(look.as_ref().and_then(|l| l.gender())),
        ),
        (
            "Appearance_Type",
            theirs.int(N::AppearanceType),
            i(look.as_ref().and_then(|l| l.appearance_type())),
        ),
        (
            "HairColor",
            theirs.int(N::HairColor),
            i(look.as_ref().and_then(|l| l.hair_color())),
        ),
        (
            "SkinTint",
            theirs.int(N::SkinTint),
            i(look.as_ref().and_then(|l| l.skin_tint())),
        ),
        (
            "EyesColor",
            theirs.int(N::EyesColor),
            i(look.as_ref().and_then(|l| l.eyes_color())),
        ),
        (
            "BodyTint",
            theirs.int(N::BodyTint),
            i(look.as_ref().and_then(|l| l.body_tint())),
        ),
        (
            "BodyTintMask",
            theirs.int(N::BodyTintMask),
            i(look.as_ref().and_then(|l| l.body_tint_mask())),
        ),
        (
            "TattooTint",
            theirs.int(N::TattooTint),
            i(look.as_ref().and_then(|l| l.tattoo_tint())),
        ),
        (
            "Tattoo",
            theirs.int(N::Tattoo),
            b(look.as_ref().and_then(|l| l.tattoo())),
        ),
    ])?;
    same(&[
        ("Tag", theirs.text(CreatureText::Tag), as_theirs(c.tag())),
        (
            "EventScript",
            theirs.text(CreatureText::EventScript),
            as_theirs(c.event_script()),
        ),
        (
            "DialogResRef",
            theirs.text(CreatureText::DialogResRef),
            as_theirs(c.dialog_res_ref()),
        ),
        (
            "Conversation",
            theirs.text(CreatureText::Conversation),
            as_theirs(c.conversation()),
        ),
        (
            "SoundSet",
            theirs.text(CreatureText::SoundSet),
            as_theirs(c.sound_set()),
        ),
        (
            "HeadMorph",
            theirs.text(CreatureText::HeadMorph),
            as_theirs(look.as_ref().and_then(|l| l.head_morph())),
        ),
    ])?;
    same(&[("LocName", theirs.name_strref(), strref(c.loc_name()))])?;
    let parts: Vec<(u32, Option<i64>)> = look.map_or_else(Vec::new, |l| {
        l.part_list().iter().map(|p| (p.id(), b(p.part_variation()))).collect()
    });
    same(&[("PartList", theirs.parts(), parts)])?;
    same_items(&theirs.equipped(), &c.equip_item_list(), true, true).map_err(|e| format!("Equip_ItemList: {e}"))?;
    same_items(&theirs.carried(), &c.item_list(), true, false).map_err(|e| format!("ItemList: {e}"))?;
    for (kind, list) in [
        (1, AbilityList::Talents),
        (2, AbilityList::Spells),
        (3, AbilityList::Skills),
    ] {
        let ours: Vec<i64> = c.abilities(list).into_iter().flatten().map(i64::from).collect();
        same(&[("an ability list", theirs.ability_list(kind), ours)])?;
    }
    same_vars(&theirs.vars(), &c.var_table(), tally)
}

fn same_item(bytes: &[u8], t: &Template<'_>, tally: &mut Tally) -> Result<(), String> {
    let theirs = TheirItem::parse(bytes).map_err(|e| format!("DAOLib refuses it: {e}"))?;
    let item = t.item();
    let i = |v: Option<i32>| v.map(i64::from);
    let b = |v: Option<u8>| v.map(i64::from);
    use ItemInt as N;
    same(&[
        ("BaseItem", theirs.int(N::BaseItem), i(item.base_item())),
        ("Material", theirs.int(N::Material), i(item.material())),
        (
            "MaterialProgress",
            theirs.int(N::MaterialProgress),
            i(item.material_progress()),
        ),
        ("Cost", theirs.int(N::Cost), i(item.cost())),
        ("Plot", theirs.int(N::Plot), b(item.plot())),
        ("Unique", theirs.int(N::Unique), b(item.unique())),
        ("Damaged", theirs.int(N::Damaged), b(item.damaged())),
        ("Heraldry", theirs.int(N::Heraldry), b(item.heraldry())),
        ("AbilityID", theirs.int(N::AbilityID), i(item.ability_id())),
        (
            "CraftingRecipeID",
            theirs.int(N::CraftingRecipeID),
            i(item.crafting_recipe_id()),
        ),
        (
            "ModelVariation",
            theirs.int(N::ModelVariation),
            b(item.model_variation()),
        ),
        ("InvSubgroup", theirs.int(N::InvSubgroup), i(item.inv_subgroup())),
    ])?;
    same(&[
        ("Tag", theirs.text(ItemText::Tag), as_theirs(item.tag())),
        ("Icon", theirs.text(ItemText::Icon), as_theirs(item.icon())),
        ("Script", theirs.text(ItemText::Script), as_theirs(item.script())),
    ])?;
    same(&[
        (
            "LocalizedName",
            theirs.strref(ItemLoc::LocalizedName),
            strref(item.localized_name()),
        ),
        (
            "Description",
            theirs.strref(ItemLoc::Description),
            strref(item.description()),
        ),
    ])?;
    let properties: Vec<(Option<i64>, Option<i64>)> = item
        .properties_list()
        .iter()
        .map(|p| (i(p.property_id()), i(p.property_power())))
        .collect();
    same(&[("PropertiesList", theirs.properties(), properties)])?;
    same_vars(&theirs.vars(), &item.var_table(), tally)
}

fn same_placeable(bytes: &[u8], t: &Template<'_>, tally: &mut Tally) -> Result<(), String> {
    let theirs = TheirPlaceable::parse(bytes).map_err(|e| format!("DAOLib refuses it: {e}"))?;
    let p = t.placeable();
    let i = |v: Option<i32>| v.map(i64::from);
    let s = |v: Option<i16>| v.map(i64::from);
    let b = |v: Option<u8>| v.map(i64::from);
    use PlaceableInt as N;
    same(&[
        ("GroupId", theirs.int(N::GroupId), p.group_id().map(i64::from)),
        ("TeamId", theirs.int(N::TeamId), i(p.team_id())),
        ("Rank", theirs.int(N::Rank), i(p.rank())),
        (
            "TreasureCategory",
            theirs.int(N::TreasureCategory),
            i(p.treasure_category()),
        ),
        ("Plot", theirs.int(N::Plot), b(p.plot())),
        ("Health", theirs.int(N::Health), s(p.health())),
        ("MaxHealth", theirs.int(N::MaxHealth), s(p.max_health())),
        ("Appearance", theirs.int(N::Appearance), p.appearance().map(i64::from)),
        ("AutoRemoveKey", theirs.int(N::AutoRemoveKey), b(p.auto_remove_key())),
        ("KeyRequired", theirs.int(N::KeyRequired), b(p.key_required())),
        ("PickLock", theirs.int(N::PickLock), i(p.pick_lock())),
        ("Locked", theirs.int(N::Locked), b(p.locked())),
        ("Useable", theirs.int(N::Useable), b(p.useable())),
        ("HasInventory", theirs.int(N::HasInventory), b(p.has_inventory())),
        ("IsBodyBag", theirs.int(N::IsBodyBag), b(p.is_body_bag())),
        ("Type", theirs.int(N::Type), b(p.placeable_type())),
        ("TrapFlag", theirs.int(N::TrapFlag), b(p.trap_flag())),
    ])?;
    same(&[
        ("Tag", theirs.text(PlaceableText::Tag), as_theirs(p.tag())),
        (
            "EventScript",
            theirs.text(PlaceableText::EventScript),
            as_theirs(p.event_script()),
        ),
        (
            "Conversation",
            theirs.text(PlaceableText::Conversation),
            as_theirs(p.conversation()),
        ),
        ("KeyName", theirs.text(PlaceableText::KeyName), as_theirs(p.key_name())),
    ])?;
    same(&[
        ("LocName", theirs.strref(PlaceableLoc::LocName), strref(p.loc_name())),
        (
            "Description",
            theirs.strref(PlaceableLoc::Description),
            strref(p.description()),
        ),
        (
            "LocPopupText",
            theirs.strref(PlaceableLoc::PopupText),
            strref(p.loc_popup_text()),
        ),
    ])?;
    same_items(&theirs.items(), &p.item_list(), false, false).map_err(|e| format!("ItemList: {e}"))?;
    same_vars(&theirs.vars(), &p.var_table(), tally)
}

fn same_store(bytes: &[u8], t: &Template<'_>, tally: &mut Tally) -> Result<(), String> {
    let theirs = TheirStore::parse(bytes).map_err(|e| format!("DAOLib refuses it: {e}"))?;
    let s = t.store();
    let i = |v: Option<i32>| v.map(i64::from);
    same(&[
        ("MarkUp", theirs.mark_up(), i(s.mark_up())),
        ("MarkDown", theirs.mark_down(), i(s.mark_down())),
    ])?;
    same(&[
        ("Tag", theirs.text(StoreText::Tag), as_theirs(s.tag())),
        (
            "EventScript",
            theirs.text(StoreText::EventScript),
            as_theirs(s.event_script()),
        ),
    ])?;
    same(&[("LocName", theirs.name_strref(), strref(s.loc_name()))])?;
    let stock: Vec<(Option<String>, Option<i64>, Option<i64>)> = s
        .stock()
        .iter()
        .map(|e| {
            (
                as_theirs(e.inventory_res()),
                i(e.stack_size()),
                e.infinite().map(i64::from),
            )
        })
        .collect();
    let their_stock: Vec<(Option<String>, Option<i64>, Option<i64>)> = theirs
        .stock()
        .into_iter()
        .map(|e| (e.inventory_res, e.stack_size, e.infinite))
        .collect();
    same(&[("the stock", their_stock, stock)])?;
    let zero = |v: Vec<Option<i32>>| v.into_iter().map(|b| i64::from(b.unwrap_or(0))).collect::<Vec<_>>();
    same(&[
        ("WillNotBuy", theirs.will_not_buy(), zero(s.will_not_buy())),
        ("WillOnlyBuy", theirs.will_only_buy(), zero(s.will_only_buy())),
    ])?;
    same_vars(&theirs.vars(), &s.var_table(), tally)
}

fn same_trigger(bytes: &[u8], t: &Template<'_>, tally: &mut Tally) -> Result<(), String> {
    let theirs = TheirTrigger::parse(bytes).map_err(|e| format!("DAOLib refuses it: {e}"))?;
    let g = t.trigger();
    same(&[("GroupId", theirs.group_id(), g.group_id().map(i64::from))])?;
    same(&[
        ("Tag", theirs.tag(), as_theirs(g.tag())),
        ("EventScript", theirs.event_script(), as_theirs(g.event_script())),
    ])?;
    same_vars(&theirs.vars(), &g.var_table(), tally)
}

/// Every template of the install shall read through paragon-formats' views as through DAOLib's: every field Paragon
/// reads of a creature, an item, a placeable, a store and a trigger the same, their lists and variables with them.
#[test]
fn the_installs_templates_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let mut wrong = Vec::new();
    type Compare = fn(&[u8], &Template<'_>, &mut Tally) -> Result<(), String>;
    let kinds: [(&str, Compare); 5] = [
        ("utc", same_creature),
        ("uti", same_item),
        ("utp", same_placeable),
        ("utm", same_store),
        ("utt", same_trigger),
    ];
    for (extension, compare) in kinds {
        for name in names(&index, extension) {
            let Ok(bytes) = index.read(&name) else { continue };
            tally.files += 1;
            let result = match Template::parse(&bytes) {
                Ok(t) => compare(&bytes, &t, &mut tally),
                // DAOLib's typed views refuse what is no GFF3 as this does.
                Err(e) => match TheirTrigger::parse(&bytes) {
                    Err(_) => Ok(()),
                    Ok(_) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
                },
            };
            if let Err(what) = result {
                wrong.push(format!("{name}: {what}"));
            }
        }
    }
    println!(
        "{} templates compared; {} variables read by the exe's rule where DAOLib reads them otherwise",
        tally.files, tally.by_exe_rule
    );
    assert!(
        wrong.is_empty(),
        "{} of {} templates differ, the first: {:#?}",
        wrong.len(),
        tally.files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.files > 0, "the install has templates");
}
