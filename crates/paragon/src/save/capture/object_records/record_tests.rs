use super::{LoopingNow, decay_total, script_variable_table_write_to_save};
use crate::save::test_support::{empty_save, hero_save, party_world};
use paragon_assets::save::SavedArea;
use paragon_assets::save::{SavedCreature, SavedPlaceable};
use paragon_core::world::World;
use paragon_core::world::state::script_variables::Locals;

/// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte is set, and only
/// the five types of `GetSaveLabelForType` (0x007024A0), bucket by bucket (int, float, string, object, resource): a
/// variable never set stays out, and a player or item-property variable is not written at all, however it was set.
/// Written into an original's format and read back, a creature's list is exactly those.
#[test]
fn only_changed_variables_of_the_five_types_are_written() {
    use paragon_core::scripting::value::Value;
    let mut l = Locals::default();
    l.ints.declare("DECLARED".into(), 5);
    l.floats.insert("F".into(), 1.5);
    l.strings.insert("S".into(), "x".into());
    l.objects.insert("O".into(), 7);
    l.resources.insert("R".into(), "res".into());
    l.players.insert("P".into(), Value::Int(1));
    l.item_properties.insert("IP".into(), Value::Int(2));
    l.ints.insert("SET".into(), 3);
    let vars = script_variable_table_write_to_save(&l);
    let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        names,
        ["SET", "F", "S", "O", "R"],
        "by type; DECLARED was never set; P and IP are not of the five types, so nothing writes them"
    );

    let mut save = hero_save();
    save.areas.push(SavedArea {
        tag: "bhn100ar_castle_cousland".into(),
        id: 9,
        creatures: vec![SavedCreature {
            id: 11,
            template: "gen00fl_alistair".into(),
            vars: vars.clone(),
            ..Default::default()
        }],
        placeables: vec![SavedPlaceable {
            id: 12,
            template: "plc_x".into(),
            vars: vars.clone(),
            ..Default::default()
        }],
        vars: vars.clone(),
        ..Default::default()
    });
    let blank = paragon_assets::save::blank().expect("core makes a blank");
    let written = save.write_original(&blank).expect("written");
    let back = paragon_data::savegame::parse(&written.bytes).expect("reads");
    let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
    assert_eq!(area.creatures[0].vars, vars);
    assert_eq!(area.placeables[0].vars.len(), vars.len());
    assert_eq!(area.vars.len(), vars.len());
}

/// The decay's total is kept where the save the game came from had one (`Decays::saved_total`'s `had`).
#[test]
fn the_decay_total_is_kept_where_the_base_save_had_one() {
    let world = World::default();
    let mut base = empty_save();
    assert_eq!(decay_total(&world, None), None);
    assert_eq!(decay_total(&world, Some(&base)), None);
    base.campaign.creature_time_before_decay = Some(60_000);
    assert_eq!(decay_total(&world, Some(&base)), Some(60_000));
}

/// A save writes each creature's looping animation, its animation base's next row (`CCObject::SaveToStruct`
/// 0x00697EE0, 0x00697FB2, #571): a drawn creature's from its body, one not drawn from the row kept for it (a pool
/// member out of the party, given its row back by the load), one with neither the pause a base starts with
/// (0x00A60B50); a record of a creature no longer in the world keeps its own.
#[test]
fn save_to_struct_0x00697ee0_writes_each_creatures_next_row() {
    const SITTING: i32 = 912;
    const SAVED_BEFORE: u32 = 802;
    const GONE: u32 = 0x00FF_FFFF;
    let (script, ids) = party_world(&[("drawn", 0), ("kept", 0), ("neither", 0)]);
    let (drawn, kept, neither) = (ids[0], ids[1], ids[2]);
    assert!(script.get(GONE).is_none(), "an id no object of the world has");
    let mut ecs = bevy::ecs::world::World::new();
    crate::scripting::rules::rules_into(&mut ecs, script);
    let mut rows = paragon_core::animation::playing::KeptRows::default();
    rows.keep(kept, SITTING);
    ecs.insert_resource(crate::scripting::performer::play_rows::LoopingRows(rows));
    let mut set = crate::creature::clipset::ClipSet::new();
    let mut recorded = paragon_core::animation::playing::PlayingRows::default();
    let mut player = bevy::animation::AnimationPlayer::default();
    let node = bevy::animation::graph::AnimationNodeIndex::new(1);
    set.load_saved(&mut recorded, &mut player, SITTING, node, std::time::Duration::ZERO);
    crate::scripting::objects::spawn_drawing(&mut ecs, drawn, (set, recorded));
    let record = |id| SavedCreature {
        id,
        looping_animation: Some(SAVED_BEFORE),
        ..Default::default()
    };
    let mut area = SavedArea {
        creatures: [drawn, kept, neither, GONE].into_iter().map(record).collect(),
        ..Default::default()
    };
    LoopingNow::of(&ecs).apply_area(&mut area);
    let pause = paragon_core::animation::playing::PAUSE as u32;
    assert_eq!(
        area.creatures.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
        [
            Some(SITTING as u32),
            Some(SITTING as u32),
            Some(pause),
            Some(SAVED_BEFORE)
        ]
    );
}

/// A creature's looping animation is written into its struct, the hero's, a pool member's and an area creature's
/// alike (`CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2, where the template has the field), and read back from
/// each by a load (`CCObject::LoadFromStruct` 0x00698ED0, which the hero's and the pool's loads reach too, #571).
#[test]
fn the_looping_animation_is_written_and_read_back_for_the_hero_the_pool_and_an_area() {
    const SITTING: u32 = 912;
    let mut save = hero_save();
    save.hero.looping_animation = Some(SITTING);
    save.party.pool.push(SavedCreature {
        id: 5,
        template: "gen00fl_alistair".into(),
        looping_animation: Some(SITTING),
        ..Default::default()
    });
    save.areas.push(SavedArea {
        tag: "bhn100ar_castle_cousland".into(),
        id: 9,
        creatures: vec![SavedCreature {
            id: 11,
            template: "gen00fl_dog".into(),
            looping_animation: Some(SITTING),
            ..Default::default()
        }],
        ..Default::default()
    });
    let blank = paragon_assets::save::blank().expect("core makes a blank");
    let written = save.write_original(&blank).expect("written");
    let bytes = paragon_data::fields::write_looping_animations(&written.bytes, &save).expect("laid over");
    let back = paragon_data::savegame::parse(&bytes).expect("reads");
    let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
    assert_eq!(back.hero.looping_animation, Some(SITTING), "the hero");
    assert_eq!(
        back.party.pool.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
        [Some(SITTING)],
        "the pool"
    );
    assert_eq!(area.creatures[0].looping_animation, Some(SITTING), "an area's creature");
}
