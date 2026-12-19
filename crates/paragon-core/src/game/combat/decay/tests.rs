use super::bag::{NO_BAG_WAIT_MS, init_body_bag_from_creature, step};
use super::update::decay_by;
use super::*;
use crate::game::Game;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// Run both decay passes in frame order, using client time for shown creatures and update time for hidden creatures.
pub(crate) fn decay_corpses(f: &mut crate::scripting::commands::Functions<'_>, seconds: f32) {
    let order = f.game.world.update_order();
    decay_corpses_shown(&mut f.game, seconds);
    for id in order {
        if crate::frame::turn_of(f.game.world, id).is_some() {
            decay_corpse_hidden(&mut f.game, id, seconds);
        }
    }
}

/// A host that reads an appearance as its DecayBehaviour, whose ground at x is x / 2 - 2, and that has the copper's
/// template (`MoveLootToBag` 0x006B9620 makes the money as copper by `CreateItemsFromTemplate` 0x007595A0).
struct Behaviours;
impl crate::world::game::Data for Behaviours {
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(appearance)
    }
    fn ground_height(&self, _: &World, at: Vec3) -> Option<f32> {
        Some(at.x * 0.5 - 2.0)
    }
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        (resref == "gen_im_copper").then(|| crate::game::items::ItemTemplate {
            tag: resref.into(),
            ability: -1,
            ..Default::default()
        })
    }
}

/// The creature taken from an area pool (+0xB60).
fn make_pooled(w: &mut World, c: u32) {
    w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
        name: "pool".into(),
        available: false,
    });
}

/// `act` on the world's game, with [`Behaviours`] for tables.
fn on_game(w: &mut World, act: impl FnOnce(&mut Game<'_>)) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &Behaviours;
    act(&mut f.game);
}

/// `InitBodyBagFromCreature` (0x007526F0) of `bag` from `c`.
fn init_bag(w: &mut World, bag: u32, c: u32) {
    on_game(w, |g| init_body_bag_from_creature(g, bag, c));
}

fn corpse(w: &mut World, appearance: i32) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = appearance;
    w.set_dead_for_test(c, true);
    // Its death effect, DEATH raised: what `HasTopDeathEffect(true)` asks before any decay (0x006BC691).
    w.effects_mut(c)
        .unwrap()
        .push(super::corpse_tests::death_effect(true, false));
    c
}

fn run(w: &mut World, seconds: f32, n: usize) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &Behaviours;
    for _ in 0..n {
        f.game.world.clock_mut().now += f64::from(seconds);
        decay_corpses(&mut f, seconds);
        f.game.world.destroy_due();
    }
}

/// Fixture: the seconds a corpse has been dead when the step (1.5 s left) has run, here by whole seconds.
const STEP_SECONDS: f64 = 59.0;

#[test]
fn a_corpse_fades_in_the_last_two_seconds_and_goes_at_sixty() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    run(&mut w, 1.0, 57);
    assert_eq!(w.creature_data(c).decay.fade, None);
    run(&mut w, 1.0, 2);
    // 59 s: 1 s left, half faded, the step (1.5 s left) has run.
    let d = &w.creature_data(c).decay;
    assert_eq!((d.fade, d.stepped), (Some(0.5), true));
    // The step ran at 59 s and queued the destroy 1.5 s ahead.
    assert_eq!(
        crate::world::destroy::due_at(&w, c),
        Some(crate::test_support::ms_at(
            &w,
            STEP_SECONDS + STEP_LEFT_MS / f64::from(crate::ai::ai_slice::MS_PER_SECOND)
        ))
    );
    run(&mut w, 1.0, 2);
    assert!(w.get(c).is_none());
    assert!(w.despawned().contains(&c));
}

#[test]
fn a_corpse_of_a_gone_object_does_not_count_toward_the_limit() {
    let mut w = World::default();
    let gone: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
    run(&mut w, 1.0, 1);
    assert_eq!(w.deaths().decay.pending.len(), 7);
    for &g in &gone {
        w.destroy(g);
    }
    // Graphics detail 0: a limit of 5 (GetCorpseLimit 0x007C4BD0), under the 7 gone.
    w.interface_mut().graphics_detail_level = 0;
    let fresh = corpse(&mut w, 0);
    run(&mut w, 1.0, 1);
    // Only the fresh corpse waits; it is not cut to delay 0 and nothing is queued for its destroy.
    assert_eq!(w.deaths().decay.pending, [fresh]);
    assert!(!w.creature_data(fresh).decay.delay_set);
}

/// `~CCCreature` (0x006BAFE0) takes the creature off the pending list as it goes (`VectorRemoveValue` on
/// 0x00C3552C, 0x006BB15D), before any update; the others keep their places.
#[test]
fn creature_destructor_0x006bafe0_takes_the_corpse_off_the_pending_list() {
    let mut w = World::default();
    let all: Vec<u32> = (0..3).map(|_| corpse(&mut w, 0)).collect();
    run(&mut w, 1.0, 1);
    assert_eq!(w.deaths().decay.pending, all, "fixture: all pending");
    w.destroy(all[1]);
    assert_eq!(w.deaths().decay.pending, [all[0], all[2]]);
}

#[test]
fn behaviours_one_and_two_never_decay_and_three_does() {
    let mut w = World::default();
    let (one, two, three) = (corpse(&mut w, 1), corpse(&mut w, 2), corpse(&mut w, 3));
    run(&mut w, 10.0, 7);
    assert!(w.get(one).is_some() && w.get(two).is_some() && w.get(three).is_none());
}

#[test]
fn a_delay_decays_any_and_the_clock_is_global() {
    let mut w = World::default();
    let c = corpse(&mut w, 2);
    set_decay_delay(&mut w, c, 1000.0);
    // Fade starts 1001 ms after; gone at 3001 ms.
    run(&mut w, 1.0, 3);
    assert!(w.creature(c).is_some_and(|o| o.decay.fade.is_some()));
    run(&mut w, 1.0, 1);
    assert!(w.get(c).is_none());
    let d = corpse(&mut w, 0);
    w.deaths_mut().decay.total_ms = 5000.0;
    // Faded by 5 s, the fade at alpha 0 (SetFade(0, false), 0x006BC6F9), but with no bag the step waits for 15 s
    // dead (0x3A98).
    run(&mut w, 1.0, 14);
    assert_eq!(w.creature(d).map(|o| o.decay.fade), Some(Some(0.0)));
    run(&mut w, 1.0, 2);
    assert!(w.get(d).is_none());
}

#[test]
fn too_many_corpses_cut_the_delay_to_nothing() {
    let mut w = World::default();
    // Graphics detail 0: a limit of 5 (GetCorpseLimit 0x007C4BD0).
    w.interface_mut().graphics_detail_level = 0;
    let all: Vec<u32> = (0..8).map(|_| corpse(&mut w, 0)).collect();
    // The first update fills the pending list; the corpses seen over the limit are cut.
    run(&mut w, 1.0, 1);
    let cut = all
        .iter()
        .filter(|&&c| w.creature(c).is_some_and(|o| o.decay.delay_set))
        .count();
    assert_eq!(cut, 2);
    run(&mut w, 1.0, 3);
    assert!(all.iter().filter(|&&c| w.get(c).is_none()).count() >= 2);
}

#[test]
fn a_living_creature_is_left_as_it_is_and_a_bag_outlives_its_creature() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    run(&mut w, 1.0, 5);
    let before = w.creature_data(c).decay.clone();
    w.set_dead_for_test(c, false);
    run(&mut w, 1.0, 1);
    // UpdateCorpseDecay returns for the living (0x006BC67F): only the health handler resets the clock.
    assert_eq!(w.creature_data(c).decay, before);
    w.set_dead_for_test(c, true);
    let area = w.place(c).unwrap().area;
    let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    w.creature_data_mut(c).corpse.body_bag = Some(bag);
    if let Some(h) = w.placeable_mut(bag) {
        h.container.lootable_object = Some(c);
    }
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
    // The test's data reads an appearance as its DecayBehaviour: 3 decays.
    w.model_state_mut(c).unwrap().appearance = DECAYING_APPEARANCE;
    run(&mut w, 1.0, 62);
    // The decay cleared the bag's flag (CALL 0x0075276D), so the creature's destructor left the bag (0x006BB17F)
    // and its link to the creature as it was.
    assert!(w.get(c).is_none() && w.get(bag).is_some());
    assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(0));
    assert_eq!(
        w.placeable(bag)
            .and_then(|h| h.container.lootable_object.map(|o| o as i32))
            .as_ref(),
        Some(&(c as i32))
    );
    // The step dressed the bag in its corpse's model (0x007526F0): the creature's appearance kept on it.
    assert_eq!(
        w.placeable(bag).map(|h| h.container.body_bag_appearance).as_ref(),
        Some(&DECAYING_APPEARANCE)
    );
}

#[test]
fn a_non_combatant_corpse_never_decays_unless_a_delay_was_set() {
    // CanCorpseDecay 0x006A3AD0: the template's Combatant (+0xBD4) refuses before the behaviour is asked.
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).profile.combatant = 1;
    run(&mut w, 10.0, 7);
    assert!(w.get(c).is_some());
    set_decay_delay(&mut w, c, 0.0);
    run(&mut w, 10.0, 7);
    assert!(w.get(c).is_none());
}

#[test]
fn a_pooled_no_perm_death_creature_may_decay() {
    // The NoPermDeath refusal needs +0xB60 clear: a pooled creature escapes it (CanCorpseDecay 0x006A3AD0).
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).profile.no_permanent_death = true;
    assert!(!decayable(&w, &Behaviours, c));
    make_pooled(&mut w, c);
    assert!(decayable(&w, &Behaviours, c));
}

#[test]
fn a_behaviour_3_creature_gets_a_decay_delay_even_with_nothing_to_loot() {
    // SpawnBodyBag 0x006A91E0 sets the delay first, before the loot test: the corpse fades about a second on though
    // the call made no bag.
    let mut w = World::default();
    let c = corpse(&mut w, 3);
    let other = corpse(&mut w, 0);
    on_game(&mut w, |g| {
        crate::game::combat::body_bag::spawn_body_bag(g, c, false);
        crate::game::combat::body_bag::spawn_body_bag(g, other, false);
    });
    assert_eq!(
        super::super::body_bag::body_bag(&w, c),
        crate::scripting::value::OBJECT_INVALID
    );
    assert!(w.creature_data(c).decay.delay_set);
    assert!(!w.creature_data(other).decay.delay_set);
}

/// `GetCorpseLimit` (0x007C4BD0) by GraphicsDetailLevel: 5, 10, 15, 20 for 0 to 3 (3 the default); 0 above 3 (the
/// `JA` 0x007C4BE7 to ESI as cleared, 0x007C4BDD), a negative level included (the compare is unsigned).
#[test]
fn get_corpse_limit_by_the_graphics_detail() {
    assert_eq!(World::default().interface().graphics_detail_level, 3);
    #[rustfmt::skip]
    let rows = [
        ("detail 0 (0x007C4BF0)", 0, 5),
        ("detail 1 (0x007C4BF9)", 1, 10),
        ("detail 2 (0x007C4C02)", 2, 15),
        ("detail 3, the default (0x007C4C0B)", 3, 20),
        ("above 3", 4, 0),
        ("far above 3", 100, 0),
        ("the largest", i32::MAX, 0),
        ("negative", -1, 0),
        ("the most negative", i32::MIN, 0),
    ];
    for (case, level, limit) in rows {
        assert_eq!(get_corpse_limit(level), limit, "{case}");
    }
}

/// `UpdateCorpseDecay` (0x006BC670) asks `GetCorpseLimit` at each compare (CALL 0x006BC6D0): the option as it is
/// now decides. 7 corpses wait uncut at detail 3 (20); once the detail drops to 0 (5), the next update cuts corpses
/// while more than 5 wait: 2, each cut one fading and leaving the list.
#[test]
fn the_corpse_limit_follows_the_graphics_detail_as_it_changes() {
    let mut w = World::default();
    let all: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
    let cut = |w: &World| all.iter().filter(|&&c| w.creature_data(c).decay.delay_set).count();
    run(&mut w, 1.0, 2);
    assert_eq!((w.deaths().decay.pending.len(), cut(&w)), (7, 0));
    w.interface_mut().graphics_detail_level = 0;
    run(&mut w, 1.0, 1);
    assert_eq!((w.deaths().decay.pending.len(), cut(&w)), (5, 2));
}

/// `UpdateCorpseDecay` (0x006BC6D7, `JBE`): a corpse is cut only with more waiting than the limit, not as many. At
/// detail 0 (5), of 7 new corpses the first 6 see at most 5 waiting and are kept; only the 7th sees 6 and is cut.
#[test]
fn a_corpse_is_cut_only_with_more_waiting_than_the_limit() {
    let mut w = World::default();
    w.interface_mut().graphics_detail_level = 0;
    let all: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
    run(&mut w, 1.0, 1);
    let cut = all.iter().filter(|&&c| w.creature_data(c).decay.delay_set).count();
    assert_eq!((cut, w.deaths().decay.pending.len()), (1, 6));
}

/// Fixture: an appearance the test's data gives the DecayBehaviour that decays (3).
const DECAYING_APPEARANCE: i32 = 3;

/// `InitBodyBagFromCreature` (0x007526F0) runs the emptied-container check first (CALL 0x00752739): an empty bag
/// that is destroyed when empty has its destroy queued, and is not dressed; one whose destroy is pending (+0x2BD,
/// 0x00752745, the skip at 0x0075273E) is not dressed either: it stays a body bag (no `SetIsBodyBag(0)`), keeps its
/// own facing and is not snapped (its appearance may still be cached: the emptied check, 0x0074E710, names the
/// linked corpse's model at 0x0074E7A5 for a bag not to be added to, `InitFields` 0x0074EC94); a placeable that is
/// not a body bag (+0x600, 0x00752733) is left alone.
#[test]
fn init_body_bag_from_creature_destroys_an_emptied_bag_first() {
    let mut w = World::default();
    let c = corpse(&mut w, DECAYING_APPEARANCE);
    w.place_mut(c).unwrap().set_facing(1.25);
    let area = w.place(c).unwrap().area;
    let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    let plain = w.add(ObjectType::Placeable, "box", "box", area, Vec3::ZERO);
    let high = Vec3::new(4.0, 0.0, 9.0);
    let dying = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, high);
    if let Some(h) = w.placeable_mut(dying) {
        h.container.lootable_object = Some(c);
    }
    for p in [bag, plain] {
        if let Some(h) = w.placeable_mut(p) {
            h.container.lootable_object = Some(c);
            h.container.cannot_add_items = true;
            h.container.die_when_empty = true;
        }
    }
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
    crate::world::objects::placeables::set_is_body_bag(&mut w, dying, 1);
    crate::world::destroy::queue(&mut w, dying, 1000);
    let dying_facing = w.place(dying).unwrap().facing();
    for p in [bag, plain, dying] {
        init_bag(&mut w, p, c);
    }
    assert!(
        w.activity(bag).is_some_and(|b| b.destroy_pending),
        "emptied: its destroy queued"
    );
    assert_eq!(
        w.placeable(bag).map(|h| h.container.is_body_bag),
        Some(1),
        "emptied: not dressed"
    );
    assert_eq!(
        w.placeable(dying).map(|h| h.container.is_body_bag),
        Some(1),
        "a bag whose destroy is pending is not dressed"
    );
    let dying_place = w.place(dying).unwrap();
    assert_eq!((dying_place.position, dying_place.facing()), (high, dying_facing));
    assert!(
        w.get(plain).is_some(),
        "no emptied check for a placeable that is no body bag"
    );
    assert!(
        !w.placeable(plain)
            .map(|h| h.container.body_bag_appearance)
            .is_some_and(|v| v != 0)
    );
}

/// The creature's destructor (0x006BAFE0) destroys its bag only while the bag is a body bag (+0x600, 0x006BB17F).
#[test]
fn a_creatures_destructor_takes_its_bag_only_while_it_is_a_body_bag() {
    let mut w = World::default();
    let mut pairs = Vec::new();
    for flag in [1, 0] {
        let c = corpse(&mut w, 0);
        let area = w.place(c).unwrap().area;
        let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        w.creature_data_mut(c).corpse.body_bag = Some(bag);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, flag);
        w.destroy(c);
        pairs.push(bag);
    }
    assert!(w.get(pairs[0]).is_none());
    assert!(w.get(pairs[1]).is_some());
}

/// `CCPlaceable::SetIsBodyBag` (0x0074BD70): the visibility target and state at once, 0 for a flag and 1 without. The
/// bag stays in the scene, drawn at nothing (`SetVisibilityImmediate` 0x00695C20 neither unregisters nor removes it).
#[test]
fn set_is_body_bag_hides_the_bag_and_clearing_it_shows_it_again() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let area = w.place(c).unwrap().area;
    let bag = w.add(
        ObjectType::Placeable,
        "bag",
        "gen_ip_bodybag",
        area,
        Vec3::new(1.0, 0.0, 0.0),
    );
    w.activity_mut(bag).unwrap().active = true;
    let look = |w: &World| {
        (
            crate::world::objects::scene::drawn(w, bag),
            crate::world::objects::scene::scene_alpha(w, bag),
        )
    };
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
    assert_eq!(look(&w), (true, 0.0));
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
    assert_eq!(look(&w), (true, 1.0));
}

/// Fixture: the corpse's money, what the loot's move takes.
const PURSE: i32 = 7;

/// A body bag recorded on the creature (+0x790) and linked back to it (+0x664).
fn bagged(w: &mut World, c: u32) -> u32 {
    let area = w.place(c).unwrap().area;
    let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    if let Some(h) = w.placeable_mut(bag) {
        h.container.lootable_object = Some(c);
    }
    crate::world::objects::placeables::set_is_body_bag(w, bag, 1);
    w.creature_data_mut(c).corpse.body_bag = Some(bag);
    bag
}

/// `DecayCorpse(atEnd)` (0x006B98E0) on the creature.
fn decay_corpse(w: &mut World, c: u32, at_end: bool) {
    on_game(w, |g| step(g, c, at_end));
}

fn stepped(w: &World, c: u32) -> bool {
    w.creature_data(c).decay.stepped
}

/// 0x006B98E3: with +0x794 set the step returns at once: no second loot move.
#[test]
fn decay_corpse_steps_only_once() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    bagged(&mut w, c);
    decay_corpse(&mut w, c, false);
    let due = crate::world::destroy::due_at(&w, c);
    assert!(stepped(&w, c) && due.is_some());
    w.set_money(c, PURSE);
    decay_corpse(&mut w, c, true);
    assert_eq!(w.money(c), PURSE, "no second move of the loot");
    assert_eq!(crate::world::destroy::due_at(&w, c), due);
}

/// When a corpse's recorded body bag is OBJECT_INVALID, as a save may write it, the corpse shall wait 15000 ms dead
/// before its decay step, as one that never recorded a bag does. [CCCreature::DecayCorpse 0x006B98E0: `CMP EDI,
/// -0x1` at 0x006B98F3, the `JL` at 0x006B9902; CCCreature::CCCreature 0x006B9ED0: -1 stored at 0x006BA3B4] With a
/// bag recorded it does not wait.
#[test]
fn a_bag_recorded_as_invalid_is_no_bag_to_the_decay_step() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).corpse.body_bag = None;
    w.creature_data_mut(c).decay.dead_ms = NO_BAG_WAIT_MS - 1.0;
    decay_corpse(&mut w, c, false);
    assert!(!stepped(&w, c));
    assert_eq!(crate::world::destroy::due_at(&w, c), None);
    w.creature_data_mut(c).decay.dead_ms = NO_BAG_WAIT_MS;
    decay_corpse(&mut w, c, false);
    assert!(stepped(&w, c));
    let b = corpse(&mut w, 0);
    bagged(&mut w, b);
    decay_corpse(&mut w, b, false);
    assert!(stepped(&w, b), "a bag recorded: no wait");
}

/// The step skips, with no destroy and no loot moved: a corpse `CanCorpseDecay` refuses (0x006B9904..0x006B990B)
/// and a pooled creature (+0xB60, 0x006B990D), though it may decay.
#[test]
fn decay_corpse_skips_a_corpse_that_may_not_decay_or_is_pooled() {
    let non_combatant = |w: &mut World, c: u32| w.creature_data_mut(c).profile.combatant = 1;
    let rows: [(&str, fn(&mut World, u32)); 2] = [("a non-combatant", non_combatant), ("pooled", make_pooled)];
    for (case, make) in rows {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        bagged(&mut w, c);
        make(&mut w, c);
        w.set_money(c, PURSE);
        decay_corpse(&mut w, c, false);
        assert!(!stepped(&w, c), "{case}");
        assert_eq!(crate::world::destroy::due_at(&w, c), None, "{case}");
        assert_eq!(w.money(c), PURSE, "{case}");
    }
}

/// 0x006B9916..0x006B9935: the destroy is due at once at the end, else `[0x00C021CC]` ms on.
#[test]
fn decay_corpse_queues_the_destroy_now_at_the_end_and_a_step_later_before() {
    let mut w = World::default();
    w.clock_mut().now = 10.0;
    let (end, before) = (corpse(&mut w, 0), corpse(&mut w, 0));
    bagged(&mut w, end);
    bagged(&mut w, before);
    decay_corpse(&mut w, end, true);
    decay_corpse(&mut w, before, false);
    assert!(stepped(&w, end) && stepped(&w, before));
    assert_eq!(crate::world::destroy::due_at(&w, end), Some(w.world_ms()));
    assert_eq!(
        crate::world::destroy::due_at(&w, before),
        Some(w.world_ms() + STEP_LEFT_MS as i64)
    );
}

/// 0x006B9949..0x006B9954: the loot moves into the bag, then the bag is dressed from the creature (no longer a body
/// bag, its facing). The money moves as copper made from its template (`MoveLootToBag` 0x006B9620 makes it by
/// `CreateItemsFromTemplate` 0x007595A0, and lowers the purse only when it is made, JZ 0x006B9879), so the host has
/// one ([`Behaviours`]).
#[test]
fn decay_corpse_moves_the_loot_into_the_bag_and_dresses_it() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let bag = bagged(&mut w, c);
    w.set_money(c, PURSE);
    w.place_mut(c).unwrap().set_facing(1.25);
    decay_corpse(&mut w, c, false);
    assert_eq!(w.money(c), 0, "the money moved");
    assert!(!w.backpack(bag).is_empty(), "as copper in the bag");
    let b_place = w.place(bag).unwrap();
    assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(0));
    assert!((b_place.facing() - 1.25).abs() < 1e-3, "{}", b_place.facing());
}

/// 0x006B9947: a recorded bag gone or no placeable, or no bag (-1) after 15 s (`GetPlaceableById` null): stepped
/// and destroyed, no loot moved; the creature goes with its loot.
#[test]
fn decay_corpse_with_no_bag_to_fill_moves_no_loot() {
    let not_placeable = |w: &mut World, c: u32| {
        let area = w.place(c).unwrap().area;
        // A creature under the recorded id.
        let not_bag = w.add(ObjectType::Creature, "x", "x", area, Vec3::ZERO);
        w.creature_data_mut(c).corpse.body_bag = Some(not_bag);
    };
    let gone = |w: &mut World, c: u32| {
        let bag = bagged(w, c);
        w.destroy(bag);
    };
    let none = |w: &mut World, c: u32| w.creature_data_mut(c).decay.dead_ms = NO_BAG_WAIT_MS;
    let rows: [(&str, fn(&mut World, u32)); 3] = [
        ("no placeable", not_placeable),
        ("the bag gone", gone),
        ("no bag after 15 s", none),
    ];
    for (case, make) in rows {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        make(&mut w, c);
        w.set_money(c, PURSE);
        decay_corpse(&mut w, c, false);
        assert!(stepped(&w, c), "{case}");
        assert!(crate::world::destroy::due_at(&w, c).is_some(), "{case}");
        assert_eq!(w.money(c), PURSE, "{case}");
    }
}

/// With no bag (-1) after 15 s, `GetPlaceableById(-1)` is null: the creature goes with its loot.
#[test]
fn decay_corpse_with_no_bag_destroys_the_creature_with_its_loot() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).decay.dead_ms = NO_BAG_WAIT_MS;
    w.set_money(c, PURSE);
    decay_corpse(&mut w, c, true);
    assert!(stepped(&w, c));
    assert_eq!(w.money(c), PURSE);
    assert_eq!(crate::world::destroy::due_at(&w, c), Some(w.world_ms()));
    w.destroy_due();
    assert!(w.get(c).is_none());
}

/// A host whose placeables offer Loot (3) as their primary action in every state, and whose creatures all decay.
struct Lootable;
impl crate::world::game::Data for Lootable {
    fn decay_behaviour(&self, _: i32) -> Option<i32> {
        Some(0)
    }
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([3, 0, 0, 0, 0, 0, 0])
    }
}

/// The bag's valid innate type 2 effects (`AddInteractiveEffect`'s matchers, 0x0069B955..0x0069B9B1), by creator.
fn shimmers(w: &World, bag: u32) -> Vec<u32> {
    w.effects(bag)
        .unwrap()
        .iter()
        .filter(|e| e.kind == 2 && e.duration_type == crate::game::effects::DURATION_INNATE && !e.invalid)
        .map(|e| e.creator)
        .collect()
}

/// 0x006B995B: `AddInteractiveEffect` on the bag last. A bag that shows the sparkle (interactive, holding items,
/// its primary action 3) gets one innate type 2 effect, itself the creator; an empty one none; one that holds it no
/// second.
#[test]
fn decay_corpse_adds_the_bags_interactive_effect_once_when_it_shows_one() {
    let mut w = World::default();
    // The option's visual is the effect handler's own (0x007A01CD); the effect is added either way.
    w.interface_mut().loot_shimmer = false;
    let step_with = |w: &mut World, c: u32| {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &Lootable;
        step(&mut f.game, c, false);
    };
    let hold = |w: &mut World, bag: u32| {
        let area = w.place(bag).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.holdings_mut(bag).unwrap().inventory.push(item);
    };

    let c = corpse(&mut w, 0);
    let full = bagged(&mut w, c);
    hold(&mut w, full);
    step_with(&mut w, c);
    assert!(stepped(&w, c));
    assert_eq!(shimmers(&w, full), [full]);

    let c = corpse(&mut w, 0);
    let empty = bagged(&mut w, c);
    step_with(&mut w, c);
    assert!(stepped(&w, c));
    assert_eq!(shimmers(&w, empty), [0u32; 0]);

    let c = corpse(&mut w, 0);
    let held = bagged(&mut w, c);
    hold(&mut w, held);
    w.effects_mut(held).unwrap().push(crate::game::effects::EffectData {
        id: 900,
        kind: 2,
        duration_type: crate::game::effects::DURATION_INNATE,
        creator: c,
        ..Default::default()
    });
    step_with(&mut w, c);
    assert!(stepped(&w, c));
    assert_eq!(shimmers(&w, held), [c], "no second effect");
}

/// `UpdateCorpseDecay` (0x006BC670) on the creature, `seconds` after its last.
fn update_corpse_decay(w: &mut World, c: u32, seconds: f32) {
    on_game(w, |g| decay_by(g, c, crate::ai::ai_slice::ms_of(seconds) as i32));
}

fn dead_ms(w: &World, c: u32) -> f64 {
    w.creature_data(c).decay.dead_ms
}

/// The update counts no time, puts the corpse on no list and fades nothing for a living creature (0x006BC67F), a
/// corpse whose DEATH is not raised (0x006BC691, `HasTopDeathEffect(true)` false) and a corpse `CanCorpseDecay`
/// refuses (0x006BC6B1).
#[test]
fn update_corpse_decay_counts_nothing_for_the_living_the_unraised_and_the_refused() {
    let living = |w: &mut World, c: u32| {
        w.set_dead_for_test(c, false);
    };
    let unraised = |w: &mut World, c: u32| {
        w.effects_mut(c).unwrap()[0].engine.set_flag(3, 0);
    };
    let refused = |w: &mut World, c: u32| w.creature_data_mut(c).profile.combatant = 1;
    let rows: [(&str, fn(&mut World, u32)); 3] = [
        ("living", living),
        ("DEATH not raised", unraised),
        ("may not decay", refused),
    ];
    for (case, make) in rows {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        w.creature_data_mut(c).decay.dead_ms = 100.0;
        make(&mut w, c);
        update_corpse_decay(&mut w, c, 1.0);
        assert_eq!(dead_ms(&w, c), 100.0, "{case}");
        assert!(w.deaths().decay.pending.is_empty(), "{case}");
        assert_eq!(w.creature_data(c).decay.fade, None, "{case}");
    }
}

/// 0x006BC6A3 before 0x006BC6AA: the sync-align rate is stopped even for a corpse that may not decay.
#[test]
fn update_corpse_decay_stops_the_sync_align_rate_before_the_decay_test() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let partner = corpse(&mut w, 0);
    w.creature_data_mut(c).profile.combatant = 1;
    let r = w.sync_align_mut(c).unwrap().record_mut();
    r.creature = Some(partner);
    r.rate = 1.0;
    update_corpse_decay(&mut w, c, 1.0);
    let r = w.sync_align(c).unwrap().record().unwrap();
    assert_eq!((r.rate, r.creature), (0.0, None));
    assert_eq!(dead_ms(&w, c), 0.0, "refused: no time");
}

/// While a dead creature is shown, the client update shall add to its time since death the whole milliseconds of
/// its time, cut toward zero at each call, so a frame's part of a millisecond is never counted.
/// [CCCreature::AIUpdate 0x006BD57E-0x006BD58C: FMUL by 1000.0, _ftol, UpdateCorpseDecay]
#[test]
fn a_shown_corpses_clock_counts_each_frames_whole_milliseconds_only() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    on_game(&mut w, |g| {
        for _ in 0..60 {
            decay_corpses_shown(g, 1.0 / 60.0);
        }
    });
    assert_eq!(dead_ms(&w, c), 960.0, "sixty frames of 16.67 ms count 16 ms each");
}

/// 0x006BC6E6: the update's milliseconds are added to the time since death.
#[test]
fn update_corpse_decay_adds_the_update_time() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).decay.dead_ms = 100.0;
    update_corpse_decay(&mut w, c, 0.25);
    assert_eq!(dead_ms(&w, c), 350.0);
}

/// 0x006BC775: with the fade time or more left the corpse is on the pending list once, not fading.
#[test]
fn update_corpse_decay_puts_a_waiting_corpse_on_the_list_once() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    update_corpse_decay(&mut w, c, 1.0);
    update_corpse_decay(&mut w, c, 1.0);
    assert_eq!(w.deaths().decay.pending, [c]);
    assert_eq!(w.creature_data(c).decay.fade, None);
    // Exactly the fade time left: still waiting (`JGE` 0x006BC71A).
    w.creature_data_mut(c).decay.dead_ms = TOTAL_MS - FADE_MS;
    update_corpse_decay(&mut w, c, 0.0);
    assert_eq!(w.deaths().decay.pending, [c]);
    assert_eq!(w.creature_data(c).decay.fade, None);
}

/// 0x006BC71C..0x006BC76B: under the fade time left, the fade is the time left over it and the corpse leaves the
/// list.
#[test]
fn update_corpse_decay_fades_by_the_time_left_and_leaves_the_list() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    update_corpse_decay(&mut w, c, 1.0);
    assert_eq!(w.deaths().decay.pending, [c], "fixture: pending");
    w.creature_data_mut(c).decay.dead_ms = TOTAL_MS - 1800.0;
    update_corpse_decay(&mut w, c, 0.0);
    let d = &w.creature_data(c).decay;
    assert_eq!(d.fade, Some(1800.0 / FADE_MS as f32));
    assert!(!d.stepped, "more than the step time left");
    assert!(w.deaths().decay.pending.is_empty());
}

/// 0x006BC73B..0x006BC750: the step runs with the step time or less left (`JG`), once.
#[test]
fn update_corpse_decay_steps_at_the_step_time_left() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    w.creature_data_mut(c).decay.dead_ms = TOTAL_MS - STEP_LEFT_MS - 1.0;
    update_corpse_decay(&mut w, c, 0.0);
    assert!(!w.creature_data(c).decay.stepped);
    assert_eq!(crate::world::destroy::due_at(&w, c), None);
    w.creature_data_mut(c).decay.dead_ms = TOTAL_MS - STEP_LEFT_MS;
    update_corpse_decay(&mut w, c, 0.0);
    assert!(w.creature_data(c).decay.stepped);
    assert_eq!(
        crate::world::destroy::due_at(&w, c),
        Some(w.world_ms() + STEP_LEFT_MS as i64)
    );
}

/// A pooled corpse of DecayBehaviour 3 (the Blackmarsh dragon's wisps, apr_base 20001) is back in its pool about three
/// seconds after its DEATH, whatever the corpse time: creature_core's DEATH calls SpawnBodyBag for a creature that
/// cannot die permanently, which sets a delay of 1000 for behaviour 3 before any other test (0x006A91E0), and the
/// decay's end makes the pooled creature inactive and available (0x006BC7B4). A behaviour 0 corpse waits out the total.
#[test]
fn a_pooled_behaviour_3_corpse_is_back_in_its_pool_three_seconds_after_spawn_body_bag() {
    let mut w = World::default();
    w.deaths_mut().decay.total_ms = 120_000.0;
    let (wisp, other) = (corpse(&mut w, 3), corpse(&mut w, 0));
    for c in [wisp, other] {
        make_pooled(&mut w, c);
        w.activity_mut(c).unwrap().active = true;
    }
    on_game(&mut w, |g| {
        for c in [wisp, other] {
            crate::game::combat::body_bag::spawn_body_bag(g, c, false);
        }
    });
    for c in [wisp, other] {
        update_corpse_decay(&mut w, c, 2.9);
        assert!(!w.get_pool_available(c), "the fade must finish first");
        update_corpse_decay(&mut w, c, 0.2);
    }
    assert!(w.get_pool_available(wisp) && !w.activity(wisp).unwrap().active);
    assert!(!w.get_pool_available(other) && w.activity(other).unwrap().active);
}

/// 0x006BC795..0x006BC7DA: at the total the fade is 0, the step runs at once, a pooled creature is made inactive
/// and the corpse leaves the list.
#[test]
fn update_corpse_decay_ends_the_corpse_at_the_total() {
    let mut w = World::default();
    w.clock_mut().now = 5.0;
    let (c, pooled) = (corpse(&mut w, 0), corpse(&mut w, 0));
    make_pooled(&mut w, pooled);
    for id in [c, pooled] {
        w.activity_mut(id).unwrap().active = true;
        update_corpse_decay(&mut w, id, 1.0);
    }
    assert_eq!(w.deaths().decay.pending, [c, pooled], "fixture: pending");
    for id in [c, pooled] {
        w.creature_data_mut(id).decay.dead_ms = TOTAL_MS;
        update_corpse_decay(&mut w, id, 0.0);
    }
    let d = &w.creature_data(c).decay;
    assert_eq!((d.fade, d.stepped), (Some(0.0), true));
    assert_eq!(
        crate::world::destroy::due_at(&w, c),
        Some(crate::test_support::ms_at(&w, 5.0))
    );
    assert!(w.activity(c).unwrap().active, "not pooled: left active");
    assert_eq!(w.creature_data(pooled).decay.fade, Some(0.0));
    assert!(!w.activity(pooled).unwrap().active);
    assert_eq!(
        crate::world::destroy::due_at(&w, pooled),
        None,
        "a pooled one is not destroyed"
    );
    assert!(w.deaths().decay.pending.is_empty());
}

/// `CCPlaceable::LoadModel` (0x00752600, `SetSceneControlled(1)` at 0x00752679): an active placeable whose model
/// has loaded is on the band pass's list. It is scene-controlled only by `LoadModel` (0x00752679): none before its
/// model loads; and an inactive one is off the list (`SetSceneControlled`'s `IsActive`, 0x00698E6A).
#[test]
fn placeable_load_model_puts_an_active_placeable_on_the_scene_list() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let loaded = w.add(ObjectType::Placeable, "box", "box", area, Vec3::ZERO);
    let unloaded = w.add(ObjectType::Placeable, "box1", "box1", area, Vec3::ZERO);
    let inactive = w.add(ObjectType::Placeable, "box2", "box2", area, Vec3::ZERO);
    w.activity_mut(loaded).unwrap().active = true;
    w.activity_mut(unloaded).unwrap().active = true;
    w.activity_mut(inactive).unwrap().active = false;
    let list = crate::world::objects::scene::scene_controlled_list(&w, |id| id == loaded || id == inactive);
    assert!(list.contains(&loaded));
    assert!(!list.contains(&unloaded), "no model loaded");
    assert!(!list.contains(&inactive), "inactive");
}

/// `InitBodyBagFromCreature` (0x007526F0) loads the model named from the creature passed (`GetBodyBagModelName`
/// 0x0074CB80, CALL 0x00752764 with EDI, the argument; `LoadModel` CALL 0x0075277B), not from the creature the bag
/// records (+0x664): the bag keeps that creature's appearance, by which the host draws it. The bag holds loot, as
/// the decay's bag does: an empty one not to be added to has the recorded creature's appearance cached before, by
/// the emptied check (0x0074E7A5), and the cache is filled once (0x0074CB30).
#[test]
fn init_body_bag_from_creature_names_the_model_from_the_creature_passed() {
    /// Fixture: the passed corpse's appearance.
    const PASSED: i32 = 12;
    /// Fixture: the recorded creature's appearance.
    const RECORDED: i32 = 9;
    let mut w = World::default();
    let passed = corpse(&mut w, PASSED);
    let recorded = corpse(&mut w, RECORDED);
    let bag = bagged(&mut w, recorded);
    let area = w.place(recorded).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.holdings_mut(bag).unwrap().inventory.push(item);
    init_bag(&mut w, bag, passed);
    assert_eq!(
        w.placeable(bag).map(|h| h.container.body_bag_appearance).as_ref(),
        Some(&PASSED)
    );
}

/// `SetIsBodyBag(0)` (CALL 0x0075276D): the bag is shown, and the creature's destructor (0x006BB17F) leaves it.
#[test]
fn init_body_bag_from_creature_shows_the_bag_and_its_creature_leaves_it() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let bag = bagged(&mut w, c);
    w.activity_mut(bag).unwrap().active = true;
    assert_eq!(
        crate::world::objects::scene::scene_alpha(&w, bag),
        0.0,
        "fixture: a body bag is hidden"
    );
    init_bag(&mut w, bag, c);
    assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(0));
    assert!(crate::world::objects::scene::drawn(&w, bag));
    w.destroy(c);
    assert!(w.get(bag).is_some());
}

/// `SetPosition(p, 0)` (0x00695540, CALL 0x00752815) with `GroundHeight`'s z (CALL 0x00752803): the bag keeps its x
/// and y, its z the ground's there, and the move is one the host hears of. The move is unforced (PUSH 0x0 at
/// 0x00752808; `SetPosition` returns at 0x00695568 for an equal place): a bag on the ground already is not moved
/// and nothing follows a move; it is dressed all the same.
#[test]
fn init_body_bag_from_creature_puts_the_bag_on_the_ground_under_it() {
    // (case, where the bag lies, moved): the test's ground at x 6 is 1.0.
    let rows = [
        ("high", Vec3::new(6.0, 3.0, 20.0), true),
        ("on the ground", Vec3::new(6.0, 5.0, 1.0), false),
    ];
    for (case, at, moved) in rows {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let bag = bagged(&mut w, c);
        w.place_mut(bag).unwrap().position = at;
        w.take_placed();
        init_bag(&mut w, bag, c);
        assert_eq!(w.place(bag).unwrap().position, Vec3::new(at.x, at.y, 1.0), "{case}");
        assert_eq!(w.is_placed(bag), moved, "{case}");
        assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(0), "{case}");
    }
}

/// 0x00752733: a placeable whose body bag flag (+0x600) is 0 is left wholly as it is.
#[test]
fn init_body_bag_from_creature_leaves_a_placeable_that_is_no_body_bag() {
    let mut w = World::default();
    let c = corpse(&mut w, 12);
    w.place_mut(c).unwrap().set_facing(1.25);
    let area = w.place(c).unwrap().area;
    let plain = w.add(ObjectType::Placeable, "box", "box", area, Vec3::new(6.0, 3.0, 20.0));
    if let Some(h) = w.placeable_mut(plain) {
        h.container.lootable_object = Some(c);
    }
    let facing = w.place(plain).unwrap().facing();
    w.take_placed();
    init_bag(&mut w, plain, c);
    let p_place = w.place(plain).unwrap();
    assert_eq!(p_place.position, Vec3::new(6.0, 3.0, 20.0));
    assert_eq!(p_place.facing(), facing);
    assert!(
        !w.placeable(plain)
            .map(|h| h.container.body_bag_appearance)
            .is_some_and(|v| v != 0)
    );
    assert!(!w.is_placed(plain));
}

/// 0x007527B4..0x007527C5: the bag's model takes the orientation of the creature's, so the bag faces as the corpse
/// does.
#[test]
fn init_body_bag_from_creature_turns_the_bag_as_the_corpse_faces() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let bag = bagged(&mut w, c);
    w.place_mut(c).unwrap().set_facing(100.0);
    w.place_mut(bag).unwrap().set_facing(10.0);
    init_bag(&mut w, bag, c);
    let facing = w.place(bag).unwrap().facing();
    assert!((facing - 100.0).abs() < 1e-3, "{facing}");
}

/// A bag that holds loot passes the emptied check (0x0074E710 does nothing for a full inventory) and keeps its loot
/// and its link to the creature (+0x664) while it is dressed.
#[test]
fn init_body_bag_from_creature_keeps_the_loot_and_the_link_of_a_bag_that_holds_some() {
    let mut w = World::default();
    let c = corpse(&mut w, 0);
    let bag = bagged(&mut w, c);
    let area = w.place(c).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.holdings_mut(bag).unwrap().inventory.push(item);
    if let Some(h) = w.placeable_mut(bag) {
        h.container.cannot_add_items = true;
        h.container.die_when_empty = true;
    }
    init_bag(&mut w, bag, c);
    assert_eq!(w.holdings(bag).unwrap().inventory, vec![item]);
    assert_eq!(
        w.placeable(bag)
            .and_then(|h| h.container.lootable_object.map(|o| o as i32))
            .as_ref(),
        Some(&(c as i32))
    );
    assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(0));
}

/// `UpdateCorpseDecay` (0x006BC670) has two callers: the client update (slot 0x160) for a shown corpse, which a
/// conversation does not stop, and the creature's update for a hidden one, which it does (0x006BE771, the visible
/// byte; 0x006BE51C, the participant's return).
#[test]
fn a_shown_corpse_decays_through_a_conversation_and_a_hidden_one_does_not() {
    let mut w = World::default();
    let shown = corpse(&mut w, 0);
    let area = w.place(shown).unwrap().area;
    // The hero in the area: the hidden corpse is at an AI level, so its update runs.
    let hero = w.hero();
    w.put_in_area(hero, area);
    let hidden = corpse(&mut w, 0);
    w.put_in_area(hidden, area);
    w.model_state_mut(hidden).unwrap().scene = crate::world::objects::scene::Scene::gone();
    crate::ai::ai_level::update_all_ai_levels(&mut w);
    w.insert_frozen(shown);
    w.insert_frozen(hidden);
    run(&mut w, 1.0, 1);
    assert!(dead_ms(&w, shown) > 0.0);
    assert_eq!(dead_ms(&w, hidden), 0.0);
    w.clear_frozen();
    run(&mut w, 1.0, 1);
    assert!(dead_ms(&w, hidden) > 0.0);
}

/// `CCModule::WriteToSave` (0x005FEC00) writes the decay total whatever it is, the default included.
#[test]
fn the_decay_total_is_always_saved() {
    let mut decay = Decays::default();
    assert_eq!(decay.saved_total(), 60_000);
    decay.total_ms = 90_000.0;
    assert_eq!(decay.saved_total(), 90_000);
}
