use super::*;
use crate::gff3::test_file::Builder;

/// A creature template: its own fields, its look with a part, an equipped and a carried item, a talent, a skill
/// with no number, and three variables.
fn creature() -> Vec<u8> {
    let mut b = Builder::new(*b"UTC ");
    let top = b.add_typed(0xFFFF_FFFF);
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
    let look = b.add();
    b.child(top, "Appearance Data", look);
    b.byte(look, "Gender", 1);
    b.int(look, "Appearance_Type", 1);
    b.text(look, "HeadMorph", "hm_alistair");
    let part = b.add_typed(3);
    b.byte(part, "PartVariation", 2);
    b.list(look, "PartList", &[part]);
    let worn = b.add_typed(1);
    b.resref(worn, "TemplateResRef", "gen_im_arm_cht_lgt_rlr");
    b.int(worn, "SetNumber", 0);
    b.byte(worn, "Droppable", 1);
    let carried = b.add();
    b.resref(carried, "TemplateResRef", "gen_it_pot_heal");
    b.int(carried, "StackSize", 3);
    b.list(top, "Equip_ItemList", &[worn]);
    b.list(top, "ItemList", &[carried]);
    let talent = b.add();
    b.int(talent, "TalentNumber", 3000);
    b.list(top, "TalentList", &[talent]);
    let skill = b.add();
    b.list(top, "SkillList", &[skill]);
    let whole = b.add();
    b.text(whole, "Name", "COUNT");
    b.byte(whole, "Type", 1);
    b.int(whole, "Value", 4);
    let real = b.add();
    b.text(real, "Name", "SPEED");
    b.byte(real, "Type", 2);
    let resource = b.add();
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
    let mut b = Builder::new(*b"UTM ");
    let top = b.add_typed(0xFFFF_FFFF);
    b.int(top, "MarkUp", 150);
    b.int(top, "MarkDown", 50);
    let (first, second) = (b.add(), b.add_typed(1));
    let (a, c, d) = (b.add(), b.add_typed(1), b.add_typed(2));
    b.resref(a, "InventoryRes", "gen_it_a");
    b.byte(a, "Infinite", 1);
    b.resref(c, "TemplateResRef", "gen_it_c");
    b.resref(c, "InventoryRes", "gen_it_not");
    b.int(d, "StackSize", 5);
    b.list(first, "ItemList", &[a]);
    b.list(second, "ItemList", &[c, u32::MAX as usize, d]);
    b.list(top, "StoreList", &[first, u32::MAX as usize, second]);
    let (none, some) = (b.add(), b.add());
    b.int(some, "BaseItem", 3);
    b.list(top, "WillNotBuy", &[none, u32::MAX as usize, some]);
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
    let mut b = Builder::new(*b"UTI ");
    let top = b.add_typed(0xFFFF_FFFF);
    b.int(top, "BaseItem", 1);
    b.text(top, "Icon", "i_sword.dds");
    b.byte(top, "ModelVariation", 2);
    b.loc(top, "LocalizedName", 99);
    let property = b.add();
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

    let mut b = Builder::new(*b"UTP ");
    let top = b.add_typed(0xFFFF_FFFF);
    b.dword(top, "Appearance", 66);
    b.short(top, "Health", -5);
    b.byte(top, "Type", 4);
    let slot = b.add_typed(2);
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

    let mut b = Builder::new(*b"UTT ");
    let top = b.add_typed(0xFFFF_FFFF);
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
    let mut b = Builder::new(*b"UTP ");
    let top = b.add_typed(0xFFFF_FFFF);
    let entries: Vec<usize> = [4u8, 5, 7, 3]
        .into_iter()
        .map(|kind| {
            let e = b.add();
            b.byte(e, "Type", kind);
            b.int(e, "Value", 9);
            e
        })
        .collect();
    let untyped = b.add();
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

/// A ResRef field is read whole, past the 32 bytes the exe's ResRef holds (Set 0x00A29E70): an intentional improvement
/// over vanilla (`docs/DIFFERENCES.md`).
#[test]
fn a_long_resref_is_read_whole() {
    let mut b = Builder::new(*b"UTC ");
    let top = b.add_typed(u32::MAX);
    let name = "dialog_1234567890123456789012345_suffix";
    b.resref(top, "DialogResRef", name);
    let bytes = b.bytes();
    let template = Template::parse(&bytes).unwrap();
    assert_eq!(template.creature().dialog_res_ref().as_deref(), Some(name));
}
