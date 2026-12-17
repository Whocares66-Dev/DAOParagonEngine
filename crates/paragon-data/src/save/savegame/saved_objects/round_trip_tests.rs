use super::{creature_in_area, creature_loaded, unfinished_death_save};
use crate::save::savegame::{saved_objects::apply_creature, world_restore::restore_inventory};
use crate::save::test_support::{PARTY_AREA, area_in, captured, party_area, through_das};
use paragon_core::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
use paragon_core::game::combat::{decay, modal::set_modal_ability};
use paragon_core::game::commands::{SUBACTION_WAIT, WAIT};
use paragon_core::game::performing::animation_tree_order;
use paragon_core::math::Vec3;
use paragon_core::scripting::commands::names::{SET_BODYBAG_DECAY_DELAY, SPAWN_BODY_BAG};
use paragon_core::scripting::delivery::functions;
use paragon_core::scripting::machine::{Host, Machine};
use paragon_core::scripting::value::Value;
use paragon_core::world::World;
use paragon_core::world::properties::{PropertyValue, TreeOrder};
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedCommand, SavedCreature, SavedSubaction};

fn npc_in_party_area() -> (World, u32) {
    let (mut world, area) = party_area();
    let npc = world.add(ObjectType::Creature, "npc", "npc", area, Vec3::X);
    (world, npc)
}

fn spawn_bag(world: &mut World, id: u32) -> u32 {
    let mut machine = Machine::default();
    machine.caller = id;
    machine.push(Value::Int(0));
    machine.push(Value::Object(id));
    let mut f = functions(world);
    f.game.tables = &super::BodyBagTemplate;
    f.call(&mut machine, SPAWN_BODY_BAG, 2).unwrap();
    world
        .creature(id)
        .unwrap()
        .corpse
        .body_bag
        .expect("the purse qualifies as loot")
}

#[test]
fn creature_conversation_radius_survives_das_round_trip() {
    let (mut world, npc) = npc_in_party_area();
    world.place_mut(npc).unwrap().interaction_radius = 1.0;
    let save = through_das(&captured(&world));
    let record = &area_in(&save, PARTY_AREA).creatures[0];
    assert_eq!(record.interaction_radius, Some(1.0));
    let (mut loaded, id) = npc_in_party_area();
    apply_creature(&mut functions(&mut loaded), id, record);
    assert_eq!(loaded.place(id).unwrap().interaction_radius, 1.0);
}

#[test]
fn independent_creature_purse_survives_das_round_trip() {
    let (mut world, npc) = npc_in_party_area();
    world.set_money(world.party(), 999);
    world.set_money(npc, 137);
    let save = through_das(&captured(&world));
    let record = &area_in(&save, PARTY_AREA).creatures[0];
    let (mut loaded, id) = npc_in_party_area();
    let party = loaded.party();
    restore_inventory(&mut functions(&mut loaded), party, save.party.as_ref().unwrap());
    apply_creature(&mut functions(&mut loaded), id, record);
    assert_eq!(loaded.money(party), 999);
    assert_eq!(save.hero.as_ref().unwrap().money, Some(0));
    assert_eq!((record.money, loaded.money(id)), (Some(137), 137));
    loaded.store_property(id, 7, PropertyValue::Base, 50.0);
    loaded.store_property(id, 7, PropertyValue::Current, 0.0);
    let bag = spawn_bag(&mut loaded, id);
    assert_eq!(loaded.placeable(bag).unwrap().container.lootable_object, Some(id));
}

/// CCCreature::SetDecayDelay (0x0069F360) allows a negative clock. LoadFromStruct (0x006BE980)
/// reads that signed time back so the corpse still has the full delay.
#[test]
fn long_bodybag_delay_retains_signed_death_clock() {
    let (mut world, npc) = npc_in_party_area();
    let mut dead = unfinished_death_save();
    dead.effects[0].engine.bools = vec![0, 0, 0, 1];
    apply_creature(&mut functions(&mut world), npc, &dead);
    world.set_money(npc, 1);
    let bag = spawn_bag(&mut world, npc);
    let mut machine = Machine::default();
    machine.caller = npc;
    machine.push(Value::Int(90_000));
    machine.push(Value::Object(bag));
    functions(&mut world)
        .call(&mut machine, SET_BODYBAG_DECAY_DELAY, 2)
        .unwrap();
    assert_eq!(world.creature(npc).unwrap().decay.dead_ms, -32_001.0);
    let save = through_das(&captured(&world));
    let record = &area_in(&save, PARTY_AREA).creatures[0];
    assert_eq!(record.time_since_death, Some(-32_001));
    let (mut loaded, id) = creature_loaded(record.clone());
    assert_eq!(loaded.creature(id).unwrap().decay.dead_ms, -32_001.0);
    for (w, corpse) in [(&mut world, npc), (&mut loaded, id)] {
        // CCCreature::Update (0x006BE4B0) tests visibility (+0x1AC), independent of the fade.
        paragon_core::world::objects::scene::set_visible(&mut functions(w).game, corpse, false, 0.0, 0.0);
        decay::decay_corpse_hidden(&mut functions(w).game, corpse, 58.1);
        assert!(w.creature(corpse).unwrap().decay.dead_ms > 26_000.0);
        assert_eq!(decay::corpse_fade(w, corpse), None);
    }
}

struct Modal;
const MODE: i32 = 123;
impl paragon_core::world::game::Data for Modal {
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 1 && column.eq_ignore_ascii_case("BlendTree") && row == MODE).then(|| "mode".into())
    }
}

fn loaded_mode(saved: &SavedCreature) -> (World, u32) {
    let (mut world, id, _) = creature_in_area();
    let mut f = functions(&mut world);
    f.game.tables = &Modal;
    apply_creature(&mut f, id, saved);
    (world, id)
}

#[test]
fn loading_current_wait_preserves_modal_tree_application() {
    let mut saved = SavedCreature {
        has_stats: true,
        modal_abilities: vec![MODE],
        ..Default::default()
    };
    for waiting in [false, true] {
        if waiting {
            let mut wait = SavedCommand {
                kind: WAIT as u8,
                ..Default::default()
            };
            wait.data.ints = vec![30_000];
            let mut step = SavedSubaction {
                kind: SUBACTION_WAIT,
                elapsed_ms: 750,
                length_ms: 30_000,
                ..Default::default()
            };
            step.data.ints = vec![30_000];
            saved.current_command = Some(wait);
            saved.current_subactions = Some(vec![step]);
        }
        let (world, id) = loaded_mode(&saved);
        assert_eq!(world.creature(id).unwrap().modal, [MODE]);
        let (commands, current, steps) = world.saved_commands(id, &|_, _| None);
        if waiting {
            assert_eq!(i32::from(current.unwrap().kind), WAIT);
            let step = &steps.unwrap()[0];
            assert_eq!((step.elapsed_ms, step.length_ms), (750, 30_000));
        }
        assert_eq!(commands.len(), 1);
        let tree = &world.orders(id).unwrap().commands[0];
        assert!(tree.is_static);
        assert_eq!(
            animation_tree_order(tree),
            Some((
                TreeOrder::Apply {
                    kind: APPLY,
                    name: "mode".into()
                },
                true
            ))
        );
    }
}

#[test]
fn queued_modal_animation_retains_tree_kind() {
    for (on, quiet, kind) in [(true, false, APPLY_FIRST), (false, false, REMOVE), (true, true, APPLY)] {
        let (mut world, npc) = npc_in_party_area();
        world.store_property(npc, 7, PropertyValue::Base, 50.0);
        let mut f = functions(&mut world);
        f.game.tables = &Modal;
        if !on {
            set_modal_ability(&mut f.game, npc, MODE, true, false);
            // The switch-on's own queued tree change is static, which `ClearAllCommands` keeps: the fixture empties
            // the queue so only the switch-off's is saved.
            f.game.world.orders_mut(npc).unwrap().commands.clear();
        }
        set_modal_ability(&mut f.game, npc, MODE, on, quiet);
        let save = through_das(&captured(&world));
        let record = &area_in(&save, PARTY_AREA).creatures[0];
        assert_eq!(record.commands[0].data.ints[1], kind);
        assert_eq!(record.modal_abilities.contains(&MODE), on);
        let (mut loaded, id) = loaded_mode(record);
        let queue = &loaded.orders(id).unwrap().commands;
        assert_eq!(queue.len(), 1);
        assert_eq!(
            animation_tree_order(&queue[0]),
            Some((
                TreeOrder::Apply {
                    kind,
                    name: "mode".into()
                },
                on
            ))
        );
        loaded.start_next(id, &Modal);
        let (_, _, steps) = loaded.saved_commands(id, &|_, _| None);
        let kinds: Vec<_> = steps.unwrap().iter().map(|s| s.kind).collect();
        assert_eq!(kinds, if on { [5, 37] } else { [37, 5] });
    }
}

#[test]
fn a_saved_modal_apply_step_already_reconstructs_its_tree() {
    let (mut world, npc) = npc_in_party_area();
    world.store_property(npc, 7, PropertyValue::Base, 50.0);
    let mut f = functions(&mut world);
    f.game.tables = &Modal;
    set_modal_ability(&mut f.game, npc, MODE, true, false);
    world.start_next(npc, &Modal);
    let save = through_das(&captured(&world));
    let record = &area_in(&save, PARTY_AREA).creatures[0];
    assert_eq!(record.modal_abilities, [MODE]);
    let (loaded, id) = loaded_mode(record);
    let (queue, _, steps) = loaded.saved_commands(id, &|_, _| None);
    assert!(queue.is_empty());
    let steps = steps.unwrap();
    assert_eq!((steps[0].kind, steps[0].data.ints()[1]), (5, APPLY_FIRST));
}
