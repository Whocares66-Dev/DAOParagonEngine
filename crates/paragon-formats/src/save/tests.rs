//! The saved game's contracts, each over a save built here: a small GFF4 writer lays out a tree of structs (each its
//! own template, every list of structs a generic list of references, as the reader takes any of them alike).

use super::labels as l;
use super::*;
use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT, Type};

/// A field's value as the test writes it.
enum V {
    U8(u8),
    S8(i8),
    U16(u16),
    U32(u32),
    S32(i32),
    F32(f32),
    Vec3([f32; 3]),
    Quat([f32; 4]),
    Str(&'static str),
    /// A talk-table string: its id, and its own text where it has one (the text word 0 where not).
    Tlk(u32, Option<&'static str>),
    /// A slot of the type left as the game's writer leaves an unset field: every byte 0xFF.
    Unset(Type),
    Child(Node),
    Structs(Vec<Node>),
    NullList,
    U32s(Vec<u32>),
    U8s(Vec<u8>),
    Strs(Vec<&'static str>),
    Vec3s(Vec<[f32; 3]>),
}

/// A struct: its template's label and its fields.
struct Node {
    label: [u8; 4],
    fields: Vec<(u32, V)>,
}

fn n(label: [u8; 4], fields: Vec<(u32, V)>) -> Node {
    Node { label, fields }
}

/// The bytes a value takes in its struct: a Vector3 its sixteen, as the engine's unset test reads it.
fn slot_size(v: &V) -> usize {
    match v {
        V::U8(_) | V::S8(_) => 1,
        V::U16(_) => 2,
        V::Vec3(_) | V::Quat(_) => 16,
        V::Tlk(..) => 8,
        V::Unset(t) => crate::gff4::primitive_size(*t as u16),
        _ => 4,
    }
}

/// A template as written: its label, its fields (label, type, flags, offset) and its size.
type Shape = ([u8; 4], Vec<(u32, u16, u16, u32)>, u32);

#[derive(Default)]
struct Writer {
    templates: Vec<Shape>,
    data: Vec<u8>,
}

impl Writer {
    fn alloc(&mut self, len: usize) -> usize {
        let at = self.data.len();
        self.data.resize(at + len, 0);
        at
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.data[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn word(&mut self, at: usize, value: u32) {
        self.put(at, &value.to_le_bytes());
    }

    /// A count, then room for its elements; the place of the count.
    fn counted(&mut self, count: usize, stride: usize) -> usize {
        let at = self.alloc(4 + count * stride);
        self.word(at, count as u32);
        at
    }

    fn string(&mut self, text: &str) -> u32 {
        let units: Vec<u16> = text.encode_utf16().collect();
        let at = self.counted(units.len(), 2);
        for (i, unit) in units.iter().enumerate() {
            self.put(at + 4 + 2 * i, &unit.to_le_bytes());
        }
        at as u32
    }

    /// The struct written at the end of the data: its template's index and its place.
    fn node(&mut self, node: &Node) -> (usize, u32) {
        let template = self.templates.len();
        self.templates.push((node.label, Vec::new(), 0));
        let size: usize = node.fields.iter().map(|(_, v)| slot_size(v)).sum();
        let at = self.alloc(size);
        let mut offset = 0;
        let mut fields = Vec::new();
        for (label, v) in &node.fields {
            let (kind, flags) = self.value(at + offset, v);
            fields.push((*label, kind, flags, offset as u32));
            offset += slot_size(v);
        }
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        fields.sort_by_key(|f| f.0);
        self.templates[template].1 = fields;
        self.templates[template].2 = size as u32;
        (template, at as u32)
    }

    /// The value written into its slot (and the data after), and its field's type and flags.
    fn value(&mut self, slot: usize, v: &V) -> (u16, u16) {
        let t = |t: Type| t as u16;
        match v {
            V::U8(x) => {
                self.put(slot, &[*x]);
                (t(Type::U8), 0)
            }
            V::S8(x) => {
                self.put(slot, &x.to_le_bytes());
                (t(Type::S8), 0)
            }
            V::U16(x) => {
                self.put(slot, &x.to_le_bytes());
                (t(Type::U16), 0)
            }
            V::U32(x) => {
                self.word(slot, *x);
                (t(Type::U32), 0)
            }
            V::S32(x) => {
                self.put(slot, &x.to_le_bytes());
                (t(Type::S32), 0)
            }
            V::F32(x) => {
                self.put(slot, &x.to_le_bytes());
                (t(Type::F32), 0)
            }
            V::Vec3(f) => {
                for (i, x) in f.iter().enumerate() {
                    self.put(slot + 4 * i, &x.to_le_bytes());
                }
                (t(Type::Vector3), 0)
            }
            V::Quat(f) => {
                for (i, x) in f.iter().enumerate() {
                    self.put(slot + 4 * i, &x.to_le_bytes());
                }
                (t(Type::Quaternion), 0)
            }
            V::Str(text) => {
                let at = self.string(text);
                self.word(slot, at);
                (t(Type::String), 0)
            }
            V::Tlk(id, text) => {
                let at = text.map_or(0, |text| self.string(text));
                self.word(slot, *id);
                self.word(slot + 4, at);
                (t(Type::TlkString), 0)
            }
            V::Unset(kind) => {
                self.put(slot, &vec![0xFF; slot_size(v)]);
                (t(*kind), 0)
            }
            V::Child(node) => {
                let (template, at) = self.node(node);
                self.word(slot, at);
                (template as u16, STRUCT | REFERENCE)
            }
            V::Structs(nodes) => {
                let list = self.counted(nodes.len(), 8);
                for (i, node) in nodes.iter().enumerate() {
                    let (template, at) = self.node(node);
                    self.word(list + 4 + 8 * i, template as u32 | (u32::from(STRUCT) << 16));
                    self.word(list + 8 + 8 * i, at);
                }
                self.word(slot, list as u32);
                (GENERIC, LIST | REFERENCE)
            }
            V::NullList => {
                self.word(slot, u32::MAX);
                (t(Type::S32), LIST)
            }
            V::U32s(values) => {
                let list = self.counted(values.len(), 4);
                for (i, value) in values.iter().enumerate() {
                    self.word(list + 4 + 4 * i, *value);
                }
                self.word(slot, list as u32);
                (t(Type::U32), LIST)
            }
            V::U8s(values) => {
                let list = self.counted(values.len(), 1);
                self.put(list + 4, values);
                self.word(slot, list as u32);
                (t(Type::U8), LIST)
            }
            V::Strs(texts) => {
                let list = self.counted(texts.len(), 4);
                for (i, text) in texts.iter().enumerate() {
                    let at = self.string(text);
                    self.word(list + 4 + 4 * i, at);
                }
                self.word(slot, list as u32);
                (t(Type::String), LIST)
            }
            V::Vec3s(points) => {
                let list = self.counted(points.len(), 16);
                for (i, point) in points.iter().enumerate() {
                    for (j, x) in point.iter().enumerate() {
                        self.put(list + 4 + 16 * i + 4 * j, &x.to_le_bytes());
                    }
                }
                self.word(slot, list as u32);
                (t(Type::Vector3), LIST)
            }
        }
    }
}

/// A GFF4 V4.0 file for the PC of a type, its top struct `top`.
fn gff(file_type: [u8; 4], top: &Node) -> Vec<u8> {
    let mut w = Writer::default();
    w.node(top);
    let mut fields_at = 28 + 16 * w.templates.len();
    let data_at = fields_at + 12 * w.templates.iter().map(|s| s.1.len()).sum::<usize>();
    let mut out = b"GFF V4.0PC  ".to_vec();
    out.extend_from_slice(&file_type);
    out.extend_from_slice(b"V0.1");
    out.extend_from_slice(&(w.templates.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_at as u32).to_le_bytes());
    for (label, fields, size) in &w.templates {
        out.extend_from_slice(label);
        out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
        out.extend_from_slice(&(fields_at as u32).to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        fields_at += 12 * fields.len();
    }
    for (_, fields, _) in &w.templates {
        for (label, kind, flags, offset) in fields {
            out.extend_from_slice(&label.to_le_bytes());
            out.extend_from_slice(&(u32::from(*kind) | (u32::from(*flags) << 16)).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        }
    }
    out.extend_from_slice(&w.data);
    out
}

/// A save whose top struct has these fields.
fn save(fields: Vec<(u32, V)>) -> Save {
    Save::parse(&gff(*b"SAVE", &n(*b"SAVE", fields))).expect("a save")
}

/// A save with one area holding these fields beside its tag.
fn area(mut fields: Vec<(u32, V)>) -> area::SavedArea {
    fields.insert(0, (l::TAG, V::Str("ar_test")));
    let mut s = save(vec![(l::AREA_LIST, V::Structs(vec![n(*b"ARE1", fields)]))]);
    s.areas.remove(0)
}

/// A save whose hero's struct has these fields.
fn hero(fields: Vec<(u32, V)>) -> creature::SavedCreature {
    let player = n(*b"PLYR", vec![(l::PLAYER_CHAR_CHAR, V::Child(n(*b"CRP1", fields)))]);
    save(vec![(l::PLAYERCHAR, V::Child(player))]).hero.expect("a hero")
}

/// A party with these fields.
fn party(fields: Vec<(u32, V)>) -> party::SavedParty {
    save(vec![(l::PARTY_LIST, V::Child(n(*b"PRTY", fields)))])
        .party
        .expect("a party")
}

/// The one item of a placeable whose item has these fields.
fn item(fields: Vec<(u32, V)>) -> item::SavedItem {
    let placeable = n(*b"PLC1", vec![(l::ITEMS, V::Structs(vec![n(*b"ITL1", fields)]))]);
    area(vec![(l::AREA_PLACEABLES, V::Structs(vec![placeable]))]).placeables[0].items[0].clone()
}

/// A save shall be a GFF4 of type SAVE with a struct, and anything else shall be refused with an error, not a panic:
/// bytes cut short, a GFF4 of another type, a file with no template.
#[test]
fn a_save_is_a_gff4_of_type_save_and_anything_else_is_refused() {
    let good = gff(*b"SAVE", &n(*b"SAVE", vec![]));
    // GetStorySoFarStruct (0x006431B0) finds no record in a save without the story field.
    assert_eq!(Save::parse(&good).unwrap().story, Some(StorySoFar::default()));
    assert!(Save::parse(&good[..20]).is_err());
    assert!(Save::parse(&gff(*b"SVMT", &n(*b"SVMT", vec![]))).is_err());
    let mut no_template = good[..28].to_vec();
    no_template[20..24].copy_from_slice(&0u32.to_le_bytes());
    no_template[24..28].copy_from_slice(&28u32.to_le_bytes());
    assert!(Save::parse(&no_template).is_err());
    assert!(meta::Meta::parse(&good).is_err(), "a save is not its metadata");
}

/// A field the creature's struct lacks shall be none, so the creature keeps its template's value, while a field that
/// is there and holds 0 shall be some 0; an id shall be read from a field of either signedness at its width.
#[test]
fn a_creatures_absent_field_is_none_and_a_present_zero_is_some() {
    let c = hero(vec![
        (l::OBJECT_ACTIVE, V::U8(0)),
        (l::MONEY, V::S32(0)),
        (l::OBJECT_ID, V::S32(-1)),
        (l::GROUP_ID, V::U32(7)),
        (l::PARTY_MEMBERS, V::S8(7)),
        (l::POSITION, V::Vec3([1.0, 2.0, 3.0])),
        (l::ORIENTATION, V::Quat([0.0, 0.0, 0.5, 1.0])),
        (l::PLAYER_MORPH, V::U8s(vec![0x47, 0x46, 0x46])),
    ]);
    assert_eq!(
        (c.position, c.orientation),
        (Some([1.0, 2.0, 3.0]), Some([0.0, 0.0, 0.5, 1.0]))
    );
    assert_eq!(c.morph, b"GFF");
    assert_eq!((c.active, c.money), (Some(false), Some(0)));
    assert_eq!(
        (c.immortal, c.plot, c.team, c.template.as_deref()),
        (None, None, None, None)
    );
    assert_eq!(c.id, Some(NO_OBJECT));
    assert_eq!(c.group, Some(7));
    assert!(c.in_party());
    assert_eq!(
        (c.equipment, c.backpack),
        (None, None),
        "an inventory list the struct lacks"
    );
}

/// Where the creature's load asks IsFieldUnset (importance, roam radius, pool name, no-permanent-death, time since
/// death), a slot of 0xFF bytes shall be none as an absent field is; elsewhere such a slot is the value it holds.
#[test]
fn a_creatures_unset_field_is_none_where_its_loader_asks() {
    let c = hero(vec![
        (l::OBJECT_IMPORTANCE, V::Unset(Type::S32)),
        (l::CREATURE_ROAM_RADIUS, V::Unset(Type::F32)),
        (l::CREATURE_POOL_NAME, V::Unset(Type::String)),
        (l::CREATURE_NO_PERM_DEATH, V::Unset(Type::U8)),
        (l::CREATURE_TIME_SINCE_DEATH, V::S32(1500)),
        (l::BODYBAG_ID, V::Unset(Type::U32)),
    ]);
    assert_eq!(
        (c.importance, c.roam_radius, c.pool_name, c.no_perm_death),
        (None, None, None, None)
    );
    assert_eq!(c.time_since_death, Some(1500));
    assert_eq!(
        c.body_bag_id,
        Some(NO_OBJECT),
        "the body bag's loader reads the raw word"
    );
}

/// The row a creature was saved looping (SavegameObjectLoopingAnimation 16256) shall be read for the hero, a member of
/// the party's pool and an area's creature alike, as `CCObject::LoadFromStruct` (0x00698ED0) reads it for each of their
/// loads; a struct without the field shall give none (#571).
#[test]
fn the_looping_animation_is_read_for_the_hero_the_pool_and_an_area() {
    const SITTING: u32 = 912;
    const PAUSE: u32 = 1;
    let looping = |row| vec![(l::OBJECT_LOOPING_ANIMATION, V::U32(row))];
    assert_eq!(hero(looping(SITTING)).looping_animation, Some(SITTING), "the hero");
    let pool = party(vec![(
        l::PARTY_POOL_MEMBERS,
        V::Structs(vec![n(*b"CRL1", looping(PAUSE)), n(*b"CRL1", looping(SITTING))]),
    )]);
    assert_eq!(
        pool.pool.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
        [Some(PAUSE), Some(SITTING)],
        "the pool"
    );
    let area = area(vec![(
        l::AREA_CREATURES,
        V::Structs(vec![n(*b"CRE1", looping(SITTING))]),
    )]);
    assert_eq!(area.creatures[0].looping_animation, Some(SITTING), "an area's creature");
    assert_eq!(hero(vec![]).looping_animation, None, "no such field");
}

/// The hero's name shall be its string reference and, only where the field's text word is not 0, its own text.
#[test]
fn a_name_has_its_own_text_only_where_its_text_word_is_not_zero() {
    let typed = hero(vec![(l::OBJECT_NAME, V::Tlk(NO_OBJECT, Some("Lyna")))]);
    assert_eq!(
        (typed.name_strref, typed.name.as_deref()),
        (Some(NO_OBJECT), Some("Lyna"))
    );
    let bare = hero(vec![(l::OBJECT_NAME, V::Tlk(1234, None))]);
    assert_eq!((bare.name_strref, bare.name), (Some(1234), None));
}

/// A creature's stats shall be read from its stats struct, the quick bars' slots each with its bar, and a creature
/// whose struct has no stats shall say so, its lists empty: the template keeps its stats.
#[test]
fn the_stats_and_quick_bars_are_read_and_their_absence_kept() {
    let stats = n(
        *b"CPS1",
        vec![
            (l::TALENT_LIST, V::U32s(vec![10, 11])),
            (
                l::STAT_LIST,
                V::Structs(vec![n(
                    *b"DPLT",
                    vec![
                        (l::STAT_PROPERTY_INDEX, V::U16(1)),
                        (l::STAT_PROPERTY_BASE, V::F32(100.0)),
                        (l::STAT_PROPERTY_CURRENT, V::F32(40.0)),
                    ],
                )]),
            ),
            (
                l::QUICKSLOTS2,
                V::Structs(vec![n(
                    *b"CQS1",
                    vec![(l::QUICKSLOT_ABILITY, V::U32(200)), (l::QUICKSLOT_NUMBER, V::S8(3))],
                )]),
            ),
            (l::AUTO_LEVEL_UP, V::S8(2)),
        ],
    );
    let c = hero(vec![(l::CREATURE_STATS, V::Child(stats))]);
    assert!(c.has_stats && c.has_quickbar);
    assert_eq!(c.talents, [10, 11]);
    assert_eq!(
        (
            c.stats[0].property,
            c.stats[0].base,
            c.stats[0].current,
            c.stats[0].modifier
        ),
        (1, Some(100.0), Some(40.0), None)
    );
    assert_eq!(
        (c.quickslots[0].ability, c.quickslots[0].number, c.quickslots[0].bar),
        (200, Some(3), 2)
    );
    assert_eq!((c.auto_level_up, c.current_quickbar), (Some(2), None));
    let none = hero(vec![]);
    assert!(!none.has_stats && none.stats.is_empty() && none.quickslots.is_empty());
}

/// The tactics shall be read only where SavegameTacticsHasTable is not 0, as the creature's load reads them.
#[test]
fn tactics_are_read_only_where_the_creature_has_a_table() {
    let table = || {
        n(
            *b"PTT1",
            vec![
                (l::TACTICS_ENABLED, V::U8(1)),
                (
                    l::TACTICS_LIST,
                    V::Structs(vec![n(*b"PTE1", vec![(l::TACTIC_ENTRY_COMMAND, V::S32(5))])]),
                ),
            ],
        )
    };
    let on = hero(vec![
        (l::TACTICS_HAS_TABLE, V::U8(1)),
        (l::TACTICS_TABLE, V::Child(table())),
    ]);
    let tactics = on.tactics.expect("tactics");
    assert!(tactics.enabled);
    assert_eq!(tactics.entries[0].command, 5);
    assert_eq!(
        tactics.entries[0].condition_object, NO_OBJECT,
        "an object the row lacks is -1"
    );
    let off = hero(vec![
        (l::TACTICS_HAS_TABLE, V::U8(0)),
        (l::TACTICS_TABLE, V::Child(table())),
    ]);
    assert!(off.tactics.is_none());
}

/// A script variable shall be typed by its element's template, and an element of another template shall be no
/// variable.
#[test]
fn variables_are_typed_by_their_template() {
    let var = |label: &[u8; 4], name, value| {
        n(
            *label,
            vec![
                (l::SCRIPT_VAR_TABLE_NAME, V::Str(name)),
                (l::SCRIPT_VAR_TABLE_VALUE, value),
            ],
        )
    };
    let c = hero(vec![(
        l::SCRIPT_VAR_TABLE,
        V::Structs(vec![
            var(b"SVI1", "i", V::S32(-4)),
            var(b"SVF1", "f", V::F32(0.5)),
            var(b"SVS1", "s", V::Str("text")),
            var(b"SVO1", "o", V::U32(77)),
            var(b"SVR1", "r", V::Str("res")),
            var(b"XXXX", "x", V::S32(1)),
        ]),
    )]);
    let values: Vec<_> = c.vars.iter().map(|v| (v.name.as_str(), v.value.clone())).collect();
    assert_eq!(
        values,
        [
            ("i", variables::VarValue::Int(-4)),
            ("f", variables::VarValue::Float(0.5)),
            ("s", variables::VarValue::Text("text".into())),
            ("o", variables::VarValue::Object(77)),
            ("r", variables::VarValue::Resource("res".into())),
        ]
    );
}

/// An item's property lists shall be read only where its ability is present; its stack shall be the file's, 0
/// included, and its material present or absent, 0 included; its infinite flag none where unset.
#[test]
fn an_items_lists_need_its_ability_and_its_stack_and_material_are_raw() {
    let with = item(vec![
        (l::ITEM_ABILITY_ID, V::S32(0)),
        (l::ITEM_PROPERTIES, V::U32s(vec![3, 4])),
        (l::ITEM_STACK_SIZE, V::S32(0)),
        (l::ITEM_MATERIAL_TYPE, V::S32(0)),
        (l::ITEM_INFINITE, V::Unset(Type::U8)),
        (l::LABEL_16237, V::U8(26)),
    ]);
    assert_eq!((with.ability, with.properties.as_slice()), (Some(0), &[3, 4][..]));
    assert_eq!(
        (with.stack, with.material, with.infinite, with.heraldry),
        (Some(0), Some(0), None, Some(26))
    );
    assert!(!with.has_property_lists);
    let empty = item(vec![
        (l::ITEM_ABILITY_ID, V::S32(0)),
        (l::ITEM_PROPERTIES, V::NullList),
        (l::ITEM_PROPERTY_POWERS, V::NullList),
    ]);
    assert!(empty.has_property_lists && empty.properties.is_empty() && empty.powers.is_empty());
    let without = item(vec![(l::ITEM_PROPERTIES, V::U32s(vec![3, 4]))]);
    assert!(without.ability.is_none() && without.properties.is_empty());
    assert_eq!(without.material, None);
}

/// A party flag shall be true for the byte 1 alone and none where absent; the selected character -1 and the picker's
/// status 2 where absent; the run flag, the backpack's sort and the quick bar's expansion none where unset.
#[test]
fn the_partys_flags_and_defaults_are_the_loaders() {
    let p = party(vec![
        (l::PARTY_HOLD_POSITIONS, V::U8(1)),
        (l::PARTY_QUICKBAR_LOCKED, V::U8(2)),
        (l::PARTY_RUN_IN_DRIVE_MODE, V::Unset(Type::U8)),
        (l::PARTY_BACKPACK_SORT, V::Unset(Type::U8)),
        (l::QBAR_EXPANSION_VALUE, V::F32(12.0)),
    ]);
    assert_eq!(
        (p.hold_positions, p.quickbar_locked, p.auto_level_default),
        (Some(true), Some(false), None)
    );
    assert_eq!(
        (p.run_in_drive_mode, p.backpack_sort, p.quickbar_expand),
        (None, None, Some(12.0))
    );
    assert_eq!(
        (p.selected, p.picker_gui_status, p.leader, p.id),
        (NO_OBJECT, 2, None, 0)
    );
    assert!(p.backpack.is_none());
}

/// An approval's description shall be listed only where its field is present and not unset.
#[test]
fn an_approvals_description_needs_a_set_field() {
    let approval = |id: i32, desc: Option<V>| {
        let mut fields = vec![
            (l::PARTY_APPROVAL_ID, V::S32(id)),
            (l::PARTY_APPROVAL_LEVEL, V::S32(id * 10)),
        ];
        fields.extend(desc.map(|d| (l::PARTY_APPROVAL_DESC, d)));
        n(*b"APRV", fields)
    };
    let p = party(vec![(
        l::PARTY_APPROVAL_LIST,
        V::Structs(vec![
            approval(1, Some(V::Tlk(555, None))),
            approval(2, Some(V::Unset(Type::TlkString))),
            approval(3, None),
        ]),
    )]);
    assert_eq!(p.approval, [(1, 10), (2, 20), (3, 30)]);
    assert_eq!(p.approval_desc, [(1, 555)]);
}

/// An area's ObjectID shall be 0 where absent, which the engine takes, and an area of -1 shall be ignored; an area
/// shall be found by its tag whatever its case.
#[test]
fn an_area_is_used_unless_its_id_is_minus_one_and_found_whatever_the_case() {
    let a = area(vec![]);
    assert_eq!((a.id, a.used()), (0, true));
    let ignored = save(vec![(
        l::AREA_LIST,
        V::Structs(vec![
            n(
                *b"ARE1",
                vec![(l::TAG, V::Str("ar_one")), (l::OBJECT_ID, V::U32(NO_OBJECT))],
            ),
            n(*b"ARE1", vec![(l::TAG, V::Str("ar_two")), (l::OBJECT_ID, V::U32(9))]),
        ]),
    )]);
    assert!(ignored.area("ar_one").is_none());
    assert_eq!(ignored.area("AR_TWO").map(|a| a.id), Some(9));
    assert_eq!(ignored.area_tags().collect::<Vec<_>>(), ["ar_one", "ar_two"]);
}

/// A waypoint's map note shall be read only where its flag is not 0; its text a string reference where that field is
/// present and not unset, else the plain string.
#[test]
fn a_waypoints_map_note_needs_its_flag_and_falls_back_to_its_string() {
    let waypoint = |fields| n(*b"WPT1", fields);
    let a = area(vec![(
        l::AREA_WAYPOINTS,
        V::Structs(vec![
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(0)),
                (l::WAYPOINT_MAP_NOTE_ENABLED, V::U8(1)),
            ]),
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(1)),
                (l::WAYPOINT_MAP_NOTE_LOC_TEXT, V::Unset(Type::TlkString)),
                (l::WAYPOINT_MAP_NOTE_TEXT, V::Str("camp")),
            ]),
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(1)),
                (l::WAYPOINT_MAP_NOTE_LOC_TEXT, V::Tlk(42, None)),
            ]),
        ]),
    )]);
    assert!(a.waypoints[0].map_note.is_none());
    let note = a.waypoints[1].map_note.as_ref().expect("a note");
    assert_eq!(
        (note.text, note.text_string.as_str(), note.enabled),
        (None, "camp", false)
    );
    assert_eq!(a.waypoints[2].map_note.as_ref().and_then(|m| m.text), Some(42));
}

/// A waypoint's map note shall carry the text of 16714's own beside its string reference, as `CCWayPoint::Load`
/// (0x007C4520) reads the `LocString` whole, and shall pass the plain string (16712) over where 16714 is set.
#[test]
fn a_waypoints_map_note_keeps_the_text_of_its_fields_own() {
    let waypoint = |fields| n(*b"WPT1", fields);
    let a = area(vec![(
        l::AREA_WAYPOINTS,
        V::Structs(vec![
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(1)),
                (l::WAYPOINT_MAP_NOTE_LOC_TEXT, V::Tlk(42, Some("Old Camp"))),
                (l::WAYPOINT_MAP_NOTE_TEXT, V::Str("passed over")),
            ]),
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(1)),
                (l::WAYPOINT_MAP_NOTE_LOC_TEXT, V::Tlk(NO_STRREF, Some("Cave"))),
            ]),
            waypoint(vec![
                (l::WAYPOINT_MAP_NOTE, V::U8(1)),
                (l::WAYPOINT_MAP_NOTE_LOC_TEXT, V::Tlk(42, None)),
                (l::WAYPOINT_MAP_NOTE_TEXT, V::Str("passed over")),
            ]),
        ]),
    )]);
    let notes: Vec<_> = a
        .waypoints
        .iter()
        .map(|w| w.map_note.as_ref().expect("a note"))
        .map(|note| (note.text, note.text_string.as_str()))
        .collect();
    assert_eq!(
        notes,
        [(Some(42), "Old Camp"), (Some(NO_STRREF), "Cave"), (Some(42), "")]
    );
}

/// A journal entry's title and text and the journal's story text shall each carry the text of the field's own beside
/// its string reference (`Journal::ReadFromSave` 0x006F7290 reads each with `GetTlkString`), "" where the field has
/// none or the struct lacks the field.
#[test]
fn the_journal_keeps_the_text_of_its_strings_own() {
    let quest = |fields: Vec<(u32, V)>| n(*b"QEST", fields);
    let journal = n(
        *b"JRNL",
        vec![
            (
                l::JOURNAL_ACTIVE_LIST,
                V::Structs(vec![
                    quest(vec![
                        (l::JOURNAL_RES_REF, V::Str("plot_a")),
                        (l::JOURNAL_TITLE, V::Tlk(NO_STRREF, Some("plot_a"))),
                        (l::JOURNAL_TEXT, V::Tlk(200, Some("Find the cave"))),
                    ]),
                    quest(vec![
                        (l::JOURNAL_RES_REF, V::Str("plot_b")),
                        (l::JOURNAL_TITLE, V::Tlk(100, None)),
                    ]),
                ]),
            ),
            (l::JOURNAL_STORY_TEXT, V::Tlk(300, Some("So it began"))),
        ],
    );
    let campaign = n(*b"CAMP", vec![(l::JOURNAL, V::Child(journal))]);
    let c = save(vec![(l::CAMPAIGN, V::Child(campaign))]).campaign;
    let strings: Vec<_> = c
        .journal_active
        .iter()
        .map(|q| (q.title, q.title_string.as_str(), q.text, q.text_string.as_str()))
        .collect();
    assert_eq!(
        strings,
        [
            (Some(NO_STRREF), "plot_a", Some(200), "Find the cave"),
            (Some(100), "", None, "")
        ]
    );
    assert_eq!(
        (c.journal_story_text, c.journal_story_text_string.as_str()),
        (Some(300), "So it began")
    );
}

/// CCSoundObject::LoadFromSaveStruct (0x007C2BE0) reads the sound's own coordinates and activity.
#[test]
fn sound_position_and_activity_come_from_the_sound_fields() {
    let sound = n(
        *b"SND1",
        vec![
            (l::POSITION, V::Vec3([7.0, 8.0, 9.0])),
            (l::SOUND_X_POSITION, V::F32(3.0)),
            (l::SOUND_W_ORIENTATION, V::F32(0.8)),
            (l::SOUND_ACTIVE, V::S32(1)),
        ],
    );
    let a = area(vec![(l::AREA_SOUNDS, V::Structs(vec![sound]))]);
    let sound = &a.sound_objects[0];
    assert_eq!(sound.position, [3.0, 0.0, 0.0]);
    assert_eq!(sound.orientation, [0.0, 0.0, 0.0, 0.8]);
    assert!(sound.active);
    assert_eq!(sound.id, NO_OBJECT);
}

/// CCSoundObject::LoadFromSaveStruct (0x007C2BE0) replaces the object tag even with an empty sound
/// tag. It passes a zero float fallback to all four orientation reads, including W.
#[test]
fn sound_tag_and_orientation_use_the_sound_fields_even_when_empty() {
    let sound = n(
        *b"SND1",
        vec![(l::SOUND_TAG, V::Str("")), (l::OBJECT_TAG, V::Str("snd_wind"))],
    );
    let a = area(vec![(l::AREA_SOUNDS, V::Structs(vec![sound]))]);
    let sound = &a.sound_objects[0];
    assert_eq!((sound.tag.as_str(), sound.orientation), ("", [0.0; 4]));
}

/// CCAreaOfEffectObject::ReadFields (0x007E5060) uses the loaded ability ID as the default flags.
#[test]
fn absent_area_of_effect_flags_take_the_ability() {
    let aoe = n(*b"AOE1", vec![(l::AOE_ABILITY_ID, V::S32(17))]);
    let a = area(vec![(l::AREA_AO_ES, V::Structs(vec![aoe]))]);
    assert_eq!(
        (a.aoe_objects[0].flags, a.aoe_objects[0].flags_loaded()),
        (None, Some(17))
    );
}

/// A trigger shall keep its template's label and its class field apart, its outline as saved, and music only where it
/// has a music field.
#[test]
fn a_triggers_class_outline_and_music_are_read() {
    let a = area(vec![(
        l::AREA_TRIGGERS,
        V::Structs(vec![
            n(
                *b"TRAM",
                vec![
                    (l::AREA_TRIGGER_TYPE, V::S32(5)),
                    (
                        l::AREA_TRIGGER_GEOMETRY,
                        V::Vec3s(vec![[1.0, 2.0, 0.0], [3.0, 4.0, 0.0]]),
                    ),
                    (l::AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE, V::S32(2)),
                ],
            ),
            n(*b"TRGR", vec![]),
        ]),
    )]);
    let music = &a.triggers[0];
    assert_eq!((music.kind.as_str(), music.trigger_type), ("TRAM", Some(5)));
    assert_eq!(music.geometry, [[1.0, 2.0, 0.0], [3.0, 4.0, 0.0]]);
    assert_eq!(music.music.and_then(|m| m.enter_state), Some(2));
    assert!(a.triggers[1].music.is_none() && a.triggers[1].trigger_type.is_none());
}

/// An effect shall keep the priority its struct stores and answer 999 for duration type 6 whatever it stores
/// (`CGameEffect::GetAnimationPriority` 0x00A65380, CGameEffect.cpp:88), 0 where it stores none; its flags none where
/// unset.
#[test]
fn an_effects_priority_and_flags_follow_its_loader() {
    let effect = |fields| n(*b"GME1", fields);
    let c = hero(vec![(
        l::EFFECT_LIST,
        V::Structs(vec![
            effect(vec![
                (l::EFFECT_PRIORITY, V::S32(5)),
                (l::EFFECT_DURATION_TYPE, V::S32(6)),
            ]),
            effect(vec![
                (l::EFFECT_DURATION_TYPE, V::S32(6)),
                (l::EFFECT_FLAGS, V::Unset(Type::S32)),
            ]),
            effect(vec![(l::EFFECT_FLAGS, V::S32(3))]),
        ]),
    )]);
    let priorities: Vec<_> = c.effects.iter().map(effect::SavedEffect::priority).collect();
    assert_eq!(priorities, [999, 999, 0]);
    let stored: Vec<_> = c.effects.iter().map(|e| e.saved_priority).collect();
    assert_eq!(stored, [Some(5), None, None]);
    assert_eq!((c.effects[1].flags, c.effects[2].flags), (None, Some(3)));
    assert_eq!(c.effects[2].creator, NO_OBJECT);
}

/// The game state shall give the world timer, the effect counter (none where unset: the load takes 1) and the event
/// queue in order, a script event with its own struct.
#[test]
fn the_game_state_gives_the_clock_the_counter_and_the_queue() {
    let event = |label: &[u8; 4], id, script: Option<Node>| {
        let mut fields = vec![(l::EVENT_ID, V::S32(id)), (l::EVENT_DAY, V::S32(3))];
        fields.extend(script.map(|s| (l::EVENT_SCRIPT, V::Child(s))));
        n(*label, fields)
    };
    let script = n(
        *b"SCE1",
        vec![
            (l::SCRIPT_EVENT_SCRIPT_NAME, V::Str("gen00pt_x")),
            (l::SCRIPT_EVENT_TYPE, V::S32(1001)),
        ],
    );
    let state = n(
        *b"GMST",
        vec![
            (l::EFFECT_STARTING_ID, V::S32(812)),
            (
                l::WORLD_TIMER,
                V::Child(n(
                    *b"WTMR",
                    vec![(l::WORLD_TIMER_DAY, V::S32(3)), (l::WORLD_TIMER_TIME, V::S32(5000))],
                )),
            ),
            (
                l::AI_MASTER,
                V::Child(n(
                    *b"AIMR",
                    vec![(
                        l::EVENT_QUEUE,
                        V::Structs(vec![event(b"EBAS", 7, None), event(b"ESCR", 10, Some(script))]),
                    )],
                )),
            ),
        ],
    );
    let s = save(vec![(l::GAME_STATE, V::Child(state))]);
    assert_eq!((s.world_timer, s.next_effect_id), ((3, 5000), Some(812)));
    assert_eq!(
        s.events.iter().map(|e| (e.kind.as_str(), e.id)).collect::<Vec<_>>(),
        [("EBAS", 7), ("ESCR", 10)]
    );
    assert_eq!(s.events[0].caller, NO_OBJECT);
    let payload = s.events[1].script.as_ref().expect("a script event");
    assert_eq!((payload.script.as_str(), payload.kind), ("gen00pt_x", 1001));
    let unset = save(vec![(
        l::GAME_STATE,
        V::Child(n(*b"GMST", vec![(l::EFFECT_STARTING_ID, V::Unset(Type::S32))])),
    )]);
    assert_eq!(unset.next_effect_id, None);
}

/// The version shall read -1 for a field it lacks, and a save shall be supported only with a save version of 0 or
/// more and a build of 8183 or more.
#[test]
fn the_version_is_minus_one_where_absent_and_supported_from_build_8183() {
    let version = |fields| save(vec![(l::VERSION, V::Child(n(*b"VERS", fields)))]).version;
    let none = version(vec![]);
    assert_eq!((none.build, none.save_version, none.supported()), (-1, -1, false));
    let good = version(vec![
        (l::BUILD_NUMBER, V::S32(8183)),
        (l::SAVE_VERSION_INTERNAL, V::S32(0)),
    ]);
    assert!(good.supported());
    assert!(
        !version(vec![
            (l::BUILD_NUMBER, V::S32(8182)),
            (l::SAVE_VERSION_INTERNAL, V::S32(1))
        ])
        .supported()
    );
}

/// The add-ins shall be a list of structs, each a uid and ten names, or in an older save a list of strings, each
/// the uid and every name.
#[test]
fn add_ins_are_structs_or_an_older_list_of_strings() {
    let s = save(vec![(
        l::ADDINS_LIST,
        V::Structs(vec![n(
            *b"ADIN",
            vec![
                (l::STRUCT_SAVEGAME_ADDIN_UID, V::Str("DAO_PRC_X")),
                (l::STRUCT_SAVEGAME_ADDIN_ENUS + 1, V::Str("French")),
            ],
        )]),
    )]);
    // Keep the ten raw ADIN fields for write_add_ins. LoadAddInNames (0x00647280) falls back
    // to the UID for display only after it selects one locale.
    let s_add_ins = s.add_ins.as_deref().expect("field 16006 present");
    assert_eq!(s_add_ins[0].uid, "DAO_PRC_X");
    assert_eq!(s_add_ins[0].names.len(), 10);
    assert_eq!(
        (s_add_ins[0].names[0].as_str(), s_add_ins[0].names[1].as_str()),
        ("", "French")
    );
    let older = save(vec![(l::ADDINS_LIST, V::Strs(vec!["DAO_PRC_Y"]))]);
    let older_add_ins = older.add_ins.as_deref().expect("field 16006 present");
    assert_eq!(older_add_ins[0].uid, "DAO_PRC_Y");
    assert_eq!(older_add_ins[0].names, vec!["DAO_PRC_Y".to_owned(); 10]);
    let absent = save(vec![]);
    assert_eq!(absent.add_ins, None);
}

/// The player's map legend shall be read only with its zoom, and the time played shall be 0 where unset; the
/// objects' last id shall be the group 0 pool's wherever it stands in the list, the last entry in the pool's range
/// winning (`WorldDatabase::ReadFromSave` 0x004D5D00, `IdPool::Load` 0x004D5CD0), and 0 with none.
#[test]
fn the_players_legend_needs_its_zoom_and_the_object_pool_is_group_0() {
    let player = |fields| save(vec![(l::PLAYERCHAR, V::Child(n(*b"PLYR", fields)))]);
    let no_zoom = player(vec![
        (l::PLAYER_MAP_LEGEND, V::U8(1)),
        (l::PLAYER_TIME_PLAYED, V::Unset(Type::S32)),
    ]);
    assert_eq!(
        (no_zoom.map_zoom, no_zoom.map_legend, no_zoom.seconds_played),
        (None, None, 0)
    );
    let zoom = player(vec![
        (l::PLAYER_MAP_ZOOM, V::F32(2.0)),
        (l::PLAYER_MAP_LEGEND, V::U8(1)),
        (l::PLAYER_TIME_PLAYED, V::S32(60)),
    ]);
    assert_eq!(
        (zoom.map_zoom, zoom.map_legend, zoom.seconds_played),
        (Some(2.0), Some(true), 60)
    );
    assert!(zoom.hero.is_none());
    let pool = |group, last| {
        n(
            *b"WDBE",
            vec![
                (l::WORLD_DBI_DGROUP, V::U32(group)),
                (l::WORLD_DB_LAST_ID, V::U32(last)),
            ],
        )
    };
    let pools = save(vec![(l::WORLD_DATABASE, V::Structs(vec![pool(0, 500), pool(1, 500)]))]);
    assert_eq!(
        (pools.id_pools.clone(), pools.last_object_id()),
        (vec![(0, 500), (1, 500)], 500)
    );
    // An original's order: group 1 first, then 0, then 2.
    let as_saved = save(vec![(
        l::WORLD_DATABASE,
        V::Structs(vec![pool(1, 0x3FFF_FFFF), pool(0, 500), pool(2, 0x7FFF_FFFF)]),
    )]);
    assert_eq!(as_saved.last_object_id(), 500);
    // An id out of the pool's range is not taken; a later entry in range wins.
    let out_of_range = save(vec![(l::WORLD_DATABASE, V::Structs(vec![pool(0, 0x4000_0000)]))]);
    assert_eq!(out_of_range.last_object_id(), 0);
    let twice = save(vec![(l::WORLD_DATABASE, V::Structs(vec![pool(0, 500), pool(0, 700)]))]);
    assert_eq!(twice.last_object_id(), 700);
    let none = save(vec![(l::WORLD_DATABASE, V::Structs(vec![pool(1, 0x3FFF_FFFF)]))]);
    assert_eq!(none.last_object_id(), 0);
}

/// The campaign shall give its entry, its decay time (none where unset: the load takes 60000), its groups, the
/// journal's quests with an unset offer none, and the world map's pins flattened by map and pin.
#[test]
fn the_campaign_gives_its_entry_journal_and_world_map() {
    let quest = n(
        *b"QEST",
        vec![
            (l::JOURNAL_RES_REF, V::Str("plot_a")),
            (l::JOURNAL_TITLE, V::Tlk(100, None)),
            (l::JOURNAL_OFFER_ID, V::Unset(Type::String)),
            (l::JOURNAL_AREA_TAG, V::Str("")),
        ],
    );
    let journal = n(
        *b"JRNL",
        vec![
            (l::JOURNAL_ACTIVE_LIST, V::Structs(vec![quest])),
            (l::JOURNAL_RES_REF, V::Str("plot_a")),
            (
                l::JOURNAL_CONVERSATION_LIST,
                V::Structs(vec![n(
                    *b"CONV",
                    vec![(
                        l::JOURNAL_CONVERSATION_LINE_LIST,
                        V::Structs(vec![n(
                            *b"CLIN",
                            vec![
                                (l::JOURNAL_CONVERSATION_LINE_TEXT, V::U32(9)),
                                (l::JOURNAL_CONVERSATION_LINE_REPLY, V::U8(1)),
                            ],
                        )]),
                    )],
                )]),
            ),
        ],
    );
    let pin = |tag, state, recent| {
        n(
            *b"PIN ",
            vec![
                (l::WORLDMAP_MAP_PIN_TAG, V::Str(tag)),
                (l::WORLDMAP_MAP_PIN_STATE, V::S8(state)),
                (l::WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED, V::S8(recent)),
            ],
        )
    };
    let world = n(
        *b"WRLD",
        vec![
            (l::WORLDMAP_PRIMARY_MAP, V::Str("wm_fereldan")),
            (
                l::WORLDMAP_MAP_LIST,
                V::Structs(vec![n(
                    *b"MAPO",
                    vec![
                        (l::WORLDMAP_MAP_TAG, V::Str("wm_fereldan")),
                        (
                            l::WORLDMAP_MAP_PIN_LIST,
                            V::Structs(vec![pin("lothering", 2, 1), pin("redcliffe", 1, 0)]),
                        ),
                    ],
                )]),
            ),
        ],
    );
    let campaign = n(
        *b"MODU",
        vec![
            (l::CAMPAIGN_CIF_ENTRY_AREA, V::Str("lot100ar")),
            (l::CREATURE_TIME_BEFORE_DECAY, V::Unset(Type::S32)),
            (
                l::GROUP_LIST,
                V::Structs(vec![n(
                    *b"GRUP",
                    vec![(l::GROUP_ID, V::U32(3)), (l::GROUP_HOSTILES, V::U32s(vec![4]))],
                )]),
            ),
            (l::JOURNAL, V::Child(journal)),
            (l::WORLDMAP, V::Child(world)),
        ],
    );
    let c = save(vec![(l::CAMPAIGN, V::Child(campaign))]).campaign;
    assert_eq!(
        (c.entry_area.as_str(), c.entry_orientation),
        ("lot100ar", [1.0, 0.0, 0.0])
    );
    assert_eq!(
        (c.creature_time_before_decay, c.groups.clone()),
        (None, Some(vec![(3, vec![4])]))
    );
    let q = &c.journal_active[0];
    assert_eq!(
        (q.resref.as_str(), q.title, q.text, q.offer_id.clone(), q.area.clone()),
        ("plot_a", Some(100), None, None, None)
    );
    assert_eq!(
        (c.journal_marked.as_str(), c.journal_conversations.clone()),
        ("plot_a", vec![vec![[0, 9, 1]]])
    );
    assert_eq!(c.world_map.primary, "wm_fereldan");
    let map = &c.world_map.maps[0];
    assert_eq!(map.tag, "wm_fereldan");
    let pins: Vec<_> = map
        .pins
        .iter()
        .map(|p| (p.tag.as_str(), p.status, p.recently_activated))
        .collect();
    assert_eq!(pins, [("lothering", 2, true), ("redcliffe", 1, false)]);
    assert!(
        map.pins
            .iter()
            .all(|p| p.activated_once.is_none() && p.last_state.is_none())
    );
}

/// A save's metadata shall be a GFF4 of type SVMT whose one struct gives the load screen's fields, empty or 0 where
/// absent.
#[test]
fn the_metadata_gives_the_load_screens_fields() {
    let bytes = gff(
        *b"SVMT",
        &n(
            *b"SVMT",
            vec![
                (l::META_AREA, V::Str("Castle Cousland")),
                (l::META_LEVEL, V::S32(4)),
                (l::META_MODULES, V::Str("single player;")),
            ],
        ),
    );
    let m = meta::Meta::parse(&bytes).expect("metadata");
    assert_eq!(
        (m.area.as_str(), m.level, m.modules.as_str()),
        ("Castle Cousland", 4, "single player;")
    );
    assert_eq!((m.name.as_str(), m.class), ("", 0));
}

/// A list whose count runs past the bytes, or a child whose offset is past them, shall read as nothing, never a
/// panic, the rest of the save read as it is: a campaign that fails to read is the record's default.
#[test]
fn a_list_or_child_past_the_end_reads_as_nothing() {
    let mut bytes = gff(
        *b"SAVE",
        &n(
            *b"SAVE",
            vec![
                (
                    l::AREA_LIST,
                    V::Structs(vec![n(*b"ARE1", vec![(l::TAG, V::Str("ar"))])]),
                ),
                (
                    l::CAMPAIGN,
                    V::Child(n(*b"MODU", vec![(l::CAMPAIGN_CIF_ENTRY_AREA, V::Str("ar"))])),
                ),
            ],
        ),
    );
    let data = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]) as usize;
    // The top struct's first slot is the area list's offset: point its count at a huge number.
    let list = data + u32::from_le_bytes([bytes[data], bytes[data + 1], bytes[data + 2], bytes[data + 3]]) as usize;
    bytes[list..list + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    // The second is the campaign's: point it past the end.
    bytes[data + 4..data + 8].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    let s = Save::parse(&bytes).expect("still a save");
    assert!(s.areas.is_empty());
    assert_eq!(s.campaign, campaign::SavedCampaign::default());
}

/// `CGameEffect::ReadFromSave` (0x00A656F0, field 16625 `SavegameEffectResource2`) reads the area-of-effect object id
/// (default -1 -> None), and `CCTriggerTrap::SaveToStruct` (0x00799EE0, fields 16105/16106) stores a trap trigger's
/// detection and disarm checks.
#[test]
fn gme1_aoe_object_id_and_trtp_checks_read_from_save() {
    let gme = |extra: Vec<(u32, V)>| {
        let mut fields = vec![(l::EFFECT_ID, V::U32(1)), (l::EFFECT_TYPE, V::S32(101))];
        fields.extend(extra);
        n(*b"GME1", fields)
    };
    let bytes = gff(
        *b"SAVE",
        &n(
            *b"SAVE",
            vec![(
                l::AREA_LIST,
                V::Structs(vec![n(
                    *b"ARE1",
                    vec![
                        (l::TAG, V::Str("ar_checks")),
                        (
                            l::EFFECT_LIST,
                            V::Structs(vec![
                                gme(vec![]),
                                gme(vec![(l::EFFECT_RESOURCE2, V::S32(-1))]),
                                gme(vec![(l::EFFECT_RESOURCE2, V::S32(9001))]),
                            ]),
                        ),
                        (
                            l::AREA_TRIGGERS,
                            V::Structs(vec![
                                n(*b"TRTP", vec![(l::AREA_TRIGGER_TYPE, V::S32(2))]),
                                n(
                                    *b"TRTP",
                                    vec![
                                        (l::AREA_TRIGGER_TYPE, V::S32(2)),
                                        (l::AREA_TRIGGER_DC_DETECT_CHECK, V::S32(0)),
                                        (l::AREA_TRIGGER_DC_DISARM_CHECK, V::S32(0)),
                                    ],
                                ),
                                n(
                                    *b"TRTP",
                                    vec![
                                        (l::AREA_TRIGGER_TYPE, V::S32(2)),
                                        (l::AREA_TRIGGER_DC_DETECT_CHECK, V::S32(35)),
                                        (l::AREA_TRIGGER_DC_DISARM_CHECK, V::S32(42)),
                                    ],
                                ),
                            ]),
                        ),
                    ],
                )]),
            )],
        ),
    );
    let s = Save::parse(&bytes).expect("save");
    let area = &s.areas[0];
    assert_eq!(
        area.effects.iter().map(|e| e.aoe_object_id).collect::<Vec<_>>(),
        [None, None, Some(9001)]
    );
    assert_eq!(
        area.triggers
            .iter()
            .map(|t| (t.detect_check, t.disarm_check))
            .collect::<Vec<_>>(),
        [(None, None), (Some(0), Some(0)), (Some(35), Some(42))]
    );
}

#[test]
fn same_tag_pins_keep_their_own_history_when_rewritten() {
    let pin = |id, last, flash, name| {
        n(
            *b"MAPL",
            vec![
                (l::OBJECT_ID, V::U32(id)),
                (l::WORLDMAP_MAP_PIN_TAG, V::Str("camp")),
                (l::WORLDMAP_MAP_PIN_STATE, V::S8(2)),
                (l::WORLDMAP_MAP_PIN_LAST_STATE, V::S8(last)),
                (l::WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED, V::S8(flash)),
                (l::WORLDMAP_MAP_PIN_ACTIVATED_PREVIOUSLY, V::S8(flash)),
                (l::WORLDMAP_MAP_PIN_NAME, V::Tlk(name, None)),
            ],
        )
    };
    let pins = vec![pin(101, 1, 1, 42), pin(102, 3, 0, 43)];
    let map = n(
        *b"MAPO",
        vec![
            (l::WORLDMAP_MAP_TAG, V::Str("map")),
            (l::WORLDMAP_MAP_PIN_LIST, V::Structs(pins)),
        ],
    );
    let world = n(*b"WRLD", vec![(l::WORLDMAP_MAP_LIST, V::Structs(vec![map]))]);
    let original = save(vec![(
        l::CAMPAIGN,
        V::Child(n(*b"MODU", vec![(l::WORLDMAP, V::Child(world))])),
    )]);
    let bytes = original.write_original(&blank()).unwrap().bytes;
    let file = crate::gff4::File::parse(&bytes).unwrap();
    let world = file
        .root()
        .unwrap()
        .child(l::CAMPAIGN)
        .unwrap()
        .child(l::WORLDMAP)
        .unwrap();
    let rows: Vec<_> = world.structs(l::WORLDMAP_MAP_LIST)[0]
        .structs(l::WORLDMAP_MAP_PIN_LIST)
        .iter()
        .map(|p| {
            (
                p.int(l::OBJECT_ID).unwrap(),
                p.int(l::WORLDMAP_MAP_PIN_LAST_STATE).unwrap(),
                p.int(l::WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED).unwrap(),
                p.int(l::WORLDMAP_MAP_PIN_ACTIVATED_PREVIOUSLY).unwrap(),
                p.tlk(l::WORLDMAP_MAP_PIN_NAME).unwrap().strref,
            )
        })
        .collect();
    assert_eq!(rows, [(101, 1, 1, 1, 42), (102, 3, 0, 0, 43)]);
}
