use super::{decay_total, script_variable_table_write_to_save};
use crate::save::test_support::{empty_save, hero_save};
use paragon_core::world::World;
use paragon_core::world::state::script_variables::Locals;
use paragon_formats::save::{SavedArea, SavedCreature, SavedPlaceable};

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
            id: Some(11),
            template: Some("gen00fl_alistair".into()),
            vars: vars.clone(),
            ..Default::default()
        }],
        placeables: vec![SavedPlaceable {
            id: Some(12),
            template: Some("plc_x".into()),
            vars: vars.clone(),
            ..Default::default()
        }],
        vars: vars.clone(),
        ..Default::default()
    });
    let blank = paragon_formats::save::blank();
    let written = save.write_original(&blank).expect("written");
    let back = crate::savegame::parse(&written.bytes).expect("reads");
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

/// A creature's looping animation is written into its struct, the hero's, a pool member's and an area creature's
/// alike (`CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2, where the template has the field), and read back from
/// each by a load (`CCObject::LoadFromStruct` 0x00698ED0, which the hero's and the pool's loads reach too, #571).
#[test]
fn the_looping_animation_is_written_and_read_back_for_the_hero_the_pool_and_an_area() {
    const SITTING: u32 = 912;
    let mut save = hero_save();
    save.hero.as_mut().unwrap().looping_animation = Some(SITTING);
    save.party.as_mut().unwrap().pool.push(SavedCreature {
        id: Some(5),
        template: Some("gen00fl_alistair".into()),
        looping_animation: Some(SITTING),
        ..Default::default()
    });
    save.areas.push(SavedArea {
        tag: "bhn100ar_castle_cousland".into(),
        id: 9,
        creatures: vec![SavedCreature {
            id: Some(11),
            template: Some("gen00fl_dog".into()),
            looping_animation: Some(SITTING),
            ..Default::default()
        }],
        ..Default::default()
    });
    let blank = paragon_formats::save::blank();
    let written = save.write_original(&blank).expect("written");
    let back = crate::savegame::parse(&written.bytes).expect("reads");
    let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
    assert_eq!(back.hero.as_ref().unwrap().looping_animation, Some(SITTING), "the hero");
    assert_eq!(
        back.party
            .as_ref()
            .unwrap()
            .pool
            .iter()
            .map(|c| c.looping_animation)
            .collect::<Vec<_>>(),
        [Some(SITTING)],
        "the pool"
    );
    assert_eq!(area.creatures[0].looping_animation, Some(SITTING), "an area's creature");
}
