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
    fn new(file_type: [u8; 4]) -> Self {
        Self {
            file_type,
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
    let mut b = Builder::new(*b"UTC ");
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
    let mut b = Builder::new(*b"UTM ");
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
    b.list(second, "ItemList", &[c, u32::MAX as usize, d]);
    b.list(top, "StoreList", &[first, u32::MAX as usize, second]);
    let (none, some) = (b.add(0), b.add(0));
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

    let mut b = Builder::new(*b"UTP ");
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

    let mut b = Builder::new(*b"UTT ");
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
    let mut b = Builder::new(*b"UTP ");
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

/// ReadFieldCResRef 0x00A37130 constructs a ResRef via Set 0x00A29E70, which copies at most 32 bytes.
#[test]
fn geometry_proof_template_dialog_uses_the_resref_buffer() {
    let mut b = Builder::new(*b"UTC ");
    let top = b.add(u32::MAX);
    let name = "dialog_1234567890123456789012345";
    b.resref(top, "DialogResRef", &format!("{name}_suffix"));
    let bytes = b.bytes();
    let template = Template::parse(&bytes).unwrap();
    assert_eq!(template.creature().dialog_res_ref().as_deref(), Some(name));
}
