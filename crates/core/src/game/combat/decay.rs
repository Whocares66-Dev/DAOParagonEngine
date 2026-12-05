//! Corpse decay (DAOLib dev/COMBAT.md "The body bag", lib-agent-2's reading of 0x006BC670, 0x006A3AD0,
//! 0x0069F360 and 0x006A3A80): a dead creature that may decay counts the time since its death, fades over
//! the last two seconds of [`Decays::total_ms`], moves its loot into its body bag 1.5 s before the end and is
//! destroyed (a `DestroyObject` queued 1.5 s ahead) as the fade ends. The host calls `decay_corpses` each frame and draws the fade from
//! `CreatureData::decay.fade` (the creature's alpha, +0x190); it draws nothing here.
//!
//! The constants are lib-agent-2's (2026-10-20): 60000 ms in all (`SetCreaturesGlobalMaxTimeBeforeDecay`),
//! the fade 2000 ms, the step at 1500 ms left (lib-agent-2's notes, part 2). The engine's two calls `Decay(self, 0)` and
//! `Decay(self, 1)` (the end) are one [`step`] with `atEnd` false or true.

use crate::animation::sync_align;
use crate::game::Game;
use crate::game::effects::shimmer;
use crate::game::items::loot;
use crate::game::party::membership;
use crate::scripting::delivery::through_functions;
use crate::world::World;
use crate::world::destroy;
use crate::world::doors;
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::objects::script_commands;
use crate::world::placement;
use crate::world::state::object::ObjectType;

/// `[0x00C021C8]`: the fade's length.
pub const FADE_MS: f64 = 2000.0;
/// `[0x00C021CC]`: the time left at which the decay step runs.
pub const STEP_LEFT_MS: f64 = 1500.0;
/// `[0x00C021C4]`'s default: the time from death to decay.
pub const TOTAL_MS: f64 = 60000.0;
/// `GetCorpseLimit`'s answers for GraphicsDetailLevel 0 to 3 (0x007C4BF0, 0x007C4BF9, 0x007C4C02, 0x007C4C0B; the jump
/// table at 0x007C4C14).
const CORPSE_LIMITS: [usize; 4] = [5, 10, 15, 20];

/// `CClientOptions::GetCorpseLimit` (0x007C4BD0): the most corpses that may wait to fade, by the graphics detail
/// (`VideoOptions.GraphicsDetailLevel`, the ClientOptions attribute at +0x4F0): 5, 10, 15 or 20 for 0 to 3, and 0 for
/// any other level (the unsigned `CMP EAX, 3; JA` at 0x007C4BE7 to `ESI`, cleared at 0x007C4BDD), a negative one included.
pub fn get_corpse_limit(graphics_detail_level: i32) -> usize {
    usize::try_from(graphics_detail_level)
        .ok()
        .and_then(|level| CORPSE_LIMITS.get(level).copied())
        .unwrap_or(0)
}
/// With no body bag, a corpse waits this long dead (0x3A98) before the step runs.
const NO_BAG_WAIT_MS: f64 = 15000.0;

/// The decay's globals, kept in the world.
#[derive(Clone, Debug)]
pub struct Decays {
    /// Milliseconds from death to decay (saved by the game as SavegameCreatureTimeBeforeDecay).
    pub total_ms: f64,
    /// Every decayable corpse not yet fading (the engine's list at 0x00C3552C).
    pending: Vec<u32>,
}

impl Default for Decays {
    fn default() -> Self {
        Self {
            total_ms: TOTAL_MS,
            pending: Vec::new(),
        }
    }
}

impl Decays {
    /// The total time a save keeps (SavegameCreatureTimeBeforeDecay, field 16499, whole milliseconds): kept where the
    /// save the game was loaded from had one (`had`) or a script (command 702) has changed the default ([`TOTAL_MS`]),
    /// else none.
    pub fn saved_total(&self, had: bool) -> Option<i32> {
        let total = self.total_ms as i32;
        (had || total != TOTAL_MS as i32).then_some(total)
    }

    /// A creature destroyed leaves the pending list (`~CCCreature` 0x006BAFE0: `VectorRemoveValue` 0x004E9640 at
    /// 0x006BB15D, every copy of its id erased).
    pub(crate) fn forget(&mut self, creature: u32) {
        self.pending.retain(|&p| p != creature);
    }
}

/// One creature's decay: what the host reads to draw the fade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CorpseDecay {
    /// The milliseconds since its death (+0xC88); 0 while it lives.
    pub dead_ms: f64,
    /// Whether a delay was set (+0xC8C): it decays whatever its behaviour.
    pub delay_set: bool,
    /// Whether the step has run (+0x794).
    pub stepped: bool,
    /// The fade's alpha (+0x190) from 1 to 0 while it fades, and 0 from its end (`SetFade(0.0, false)`, 0x006BC6F9) until the
    /// creature is destroyed; none before it starts. The end's flag (+0x1A4, cleared) has no reader but the model's opacity
    /// (`ApplyFade` 0x00695080, `AnimBase::ApplyModelOpacity` 0x00A61280: a node bit, 0x80000, with it), which is 0 with the flag
    /// set or clear: the corpse is not drawn.
    pub fade: Option<f32>,
}

/// The alpha a creature's model is drawn at by the fade `SetFade` (0x00695060) last stored (+0x190, [`CorpseDecay::fade`]): none
/// before any was stored. It follows the stored fade, not the creature's death: a revive (`OnHealthChanged` 0x006BC4B0, the
/// branch at 0x006BC586) resets the clock but calls no `SetFade`, so a creature revived during its fade keeps the alpha it
/// had until another writer sets it (`ApplyFade` 0x00695080 reads it on every full update, dead or alive).
pub fn corpse_fade(world: &World, creature: u32) -> Option<f32> {
    world.creature(creature).and_then(|o| o.decay.fade)
}

/// A creature's `DecayBehaviour` (0x006A3A80), 0 where the host cannot say.
pub(crate) fn behaviour(world: &World, tables: &dyn Data, creature: u32) -> i32 {
    let appearance = world.model_state(creature).map_or(0, |o| o.appearance & 0xFFFF);
    tables.decay_behaviour(appearance).unwrap_or(0)
}

/// `SetDecayDelay` (0x0069F360): with 2000 ms or more left before the fade starts, the clock is set so that it
/// starts `ms` + 1 later; a delay set at all lets the corpse decay whatever its behaviour.
pub fn set_decay_delay(world: &mut World, creature: u32, ms: f64) {
    let total = world.decay.total_ms;
    if let Some(o) = world.creature_mut(creature) {
        if total - o.decay.dead_ms >= FADE_MS {
            o.decay.dead_ms = total - FADE_MS - ms - 1.0;
        }
        o.decay.delay_set = true;
    }
}

/// Whether the creature came from an area pool (+0xB60, `SavegameCreaturePoolName`): such a creature escapes the
/// NoPermDeath refusal, is never decayed (`Decay`, 0x006B98E0) and gets no body bag unforced: its pool reference
/// (`creature.pool`, the area pool of `world::pool`).
pub(crate) fn pooled(o: &crate::world::state::object::Object) -> bool {
    o.creature_data().is_some_and(|c| c.pool.is_some())
}

/// Whether a dead creature may decay (`CanCorpseDecay` 0x006A3AD0, in the exe's order): yes if a delay was set (+0xC8C);
/// no for a NoPermDeath creature (+0xBD8) that is not pooled (+0xB60), or a non-combatant (the template's Combatant,
/// +0xBD4, nonzero); no for one in the party's pool (`IsInPartyPool`, not the active party), or one placed dead
/// (CREATURE_SPAWN_DEAD above 0); else only DecayBehaviour 0 and 3. No effect is consulted. No for an object that is no
/// creature (the test is `CCCreature`'s).
pub(crate) fn decayable(world: &World, tables: &dyn Data, creature: u32) -> bool {
    let Some(o) = world.get(creature) else {
        return false;
    };
    let Some(c) = o.creature_data() else {
        return false;
    };
    if c.decay.delay_set {
        return true;
    }
    if (c.profile.no_permanent_death && !pooled(o))
        || c.profile.combatant != 0
        || membership::pool(world).contains(&creature)
        || world.script_state(creature).is_some_and(|s| {
            s.locals
                .ints
                .get(crate::game::effects::death::SPAWN_DEAD)
                .is_some_and(|&v| v > 0)
        })
    {
        return false;
    }
    matches!(behaviour(world, tables, creature), 0 | 3)
}

/// `Decay(atEnd)` (0x006B98E0), once (+0x794): not with no bag before 15 s dead, nor for a corpse that may not
/// decay, nor a pooled one (+0xB60). It queues the creature's `DestroyObject` (`atEnd` 0 ms, else 1500 ms ahead, so
/// the body goes as the fade ends; the world's destroy path takes it) and moves the loot into the body bag. The
/// bag stays (the creature's destroy leaves it, `World::destroy`). The bag is then dressed as the corpse (0x007526F0,
/// `init_body_bag_from_creature`): its model, the corpse's facing and the ground under it. The step's last call,
/// `CCObject::AddInteractiveEffect` (0x0069B900, CALL 0x006B995B) on the bag, gives a bag that now holds loot its
/// interactive shimmer, the innate type 2 effect (`Functions::add_marker`). The bag is the one recorded
/// (+0x790), whose own link (+0x664) is this creature (`ForScript_SpawnBodyBag` 0x006A91E0 writes both, and a save keeps
/// both), so the loot moved (`fill_body_bag`, by the bag's link) is this creature's.
fn step(game: &mut Game<'_>, creature: u32, at_end: bool) {
    let Some(o) = game.world.get(creature) else { return };
    // +0x790 against OBJECT_INVALID (`CMP EDI, -0x1` at 0x006B98F3): a recorded -1, as a save may hold, is no bag.
    let bag = super::body_bag::recorded_body_bag(o);
    let Some(c) = o.creature_data() else { return };
    if c.decay.stepped || (bag == crate::scripting::value::OBJECT_INVALID && c.decay.dead_ms < NO_BAG_WAIT_MS) {
        return;
    }
    if !decayable(game.world, game.tables(), creature) || game.world.get(creature).is_some_and(pooled) {
        return;
    }
    let delay_ms = if at_end { 0 } else { STEP_LEFT_MS as i32 };
    if let Some(o) = game.world.creature_mut(creature) {
        o.decay.stepped = true;
    }
    destroy::queue(game.world, creature, delay_ms);
    // The recorded bag as `GetPlaceableById` (0x005D5B40, CALL 0x006B993E) answers it: none when it is gone or no placeable
    // (0x006B9947 `JZ`), and then nothing more.
    if game.world.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable) {
        loot::fill_body_bag(game, bag);
        init_body_bag_from_creature(game, bag, creature);
        shimmer::add_marker(game, bag); // CALL 0x006B995B
    }
}

/// `CCPlaceable::InitBodyBagFromCreature` (0x007526F0), the decay step's last act on the bag: only for a body bag (+0x600, the
/// test at 0x00752733). The emptied-container check runs first (`HandleEmptiedContainer` 0x0074E710, CALL 0x00752739), which
/// destroys a coin bag or one to be destroyed when empty; the rest is skipped for a bag whose destroy is pending (+0x2BD,
/// 0x0075273E). The bag's model is named with the creature passed (`GetBodyBagModelName` 0x0074CB80, CALL 0x00752764, which
/// caches its appearance at +0x668), the bag stops being a body bag (`SetIsBodyBag(0)`, CALL 0x0075276D: shown at once) and the
/// model is set (`CCPlaceable::LoadModel` 0x00752600, CALL 0x0075277B), which the host draws by that name
/// (`level::corpse_model_of`). Its model takes the corpse's model's orientation (`AnimBase::GetOrientation` 0x00A5CD00 into
/// `SetOrientation` 0x00A5CCC0, 0x007527B4 to 0x007527C5), a creature's being level and turned to its facing, so the facing
/// here. It is then moved (`CCObject::SetPosition(p, 0)` 0x00695540, CALL 0x00752815) to its own x and y with the z
/// `GroundHeight` (0x00685430) gives there, where the host answers one (`Data::ground_height`).
///
/// Left: the model's add to the corpse's area's scene (slot 0x104, `AddToScene` 0x0074F7A0, CALL 0x0075279D) is the host's
/// drawing, core keeps no scene; and a bag with no area gets no ground (JZ 0x007527D8), which the only caller
/// (`DecayCorpse` 0x006B98E0) never passes: the bag is made in its creature's area (`spawn_body_bag`).
fn init_body_bag_from_creature(game: &mut Game<'_>, bag: u32, creature: u32) {
    let Some(facing) = game.world.place(creature).map(|o| o.facing()) else {
        return;
    };
    // The body bag's flag (+0x600, 0x0075272B).
    if game.world.get(bag).is_none_or(|b| {
        b.placeable
            .as_ref()
            .map(|h| h.container.is_body_bag)
            .as_ref()
            .copied()
            .unwrap_or(0)
            == 0
    }) {
        return;
    }
    loot::emptied(game, bag);
    if game.world.activity(bag).is_none_or(|b| b.destroy_pending) {
        return;
    }
    doors::cache_body_bag_appearance_type(game.world, bag, Some(creature));
    // The bag is no longer a body bag (`SetIsBodyBag(0)`, CALL 0x0075276D): it is drawn from here on, and the creature's
    // destructor (0x006BB17F) leaves it.
    placeables::set_is_body_bag(game.world, bag, 0); // CALL 0x0075276D
    let Some(b_place) = game.world.place(bag) else {
        return;
    };
    let ground = game.tables().ground_height(b_place.position);
    let Some(b) = game.world.place_mut(bag) else { return };
    b.set_facing(facing);
    // CALL 0x00752815, unforced: nothing where the bag lies on the ground already.
    if let Some(z) = ground {
        let mut p = b.position;
        p.z = z;
        through_functions(game, |f| {
            placement::set_position(f.game.world, f.game.tables(), bag, p, false)
        });
    }
}

/// The corpses' update (`UpdateCorpseDecay` 0x006BC670), `seconds` after the last: each dead creature that may decay counts
/// its time; a living one starts again. It has two callers, so two clocks (DAOLib dev/COMBAT.md):
/// - `CCCreature::Update` (0x006BE77E) for a creature whose visible byte (+0x1AC) is clear, with its update's `ObjectTimer`
///   milliseconds: a hidden creature decays at its turn in the time slice, not while its update is held (a conversation);
/// - the client update (slot 0x160, 0x006BD58C) for a creature on `ClientAIMaster`'s list, with its throttled time
///   ([`crate::world::World::client_secs`]): a shown creature decays there, a conversation's participant included.
///
/// An object off the list and not updated (a pooled creature inactive in its pool, faded out) does not decay at all. This is
/// the client pass's half, once a frame before the creatures' updates: every creature on the list with its client time.
///
/// The client update hands the clock whole milliseconds, its float seconds times the double 1000.0 (0x00AEBC00, `FMUL` at
/// 0x006BD57E) cut toward zero (`_ftol` 0x008E34F0 at 0x006BD584) at every call, so the part of a millisecond each frame
/// has over is lost: a frame of 16.67 ms counts 16, and a shown corpse's minute lasts about 62.5 s at 60 frames a second.
pub fn decay_corpses_shown(game: &mut Game<'_>, seconds: f32) {
    // An object destroyed (a corpse's end, an area let go) has left the list with its destructor (`Decays::forget`), so no
    // id of one gone counts toward the limit.
    let ids: Vec<u32> = game
        .world
        .ids()
        .into_iter()
        .filter(|&i| game.world.get(i).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect();
    for id in ids {
        if let Some(seconds) = game.world.client_secs(id, seconds) {
            decay_by(game, id, crate::ai::ai_slice::ms_of(seconds) as i32);
        }
    }
}

/// The update's half of the corpses' decay for one creature at its turn (0x006BE771 `CMP byte [ESI+0x1AC], 0; JNZ`, then
/// 0x006BE781 `CALL UpdateCorpseDecay` with `[ESP+0x1C]`, the ms): a hidden creature, its own update time (`ObjectTimer`
/// +8), all the frames since its last update.
pub fn decay_corpse_hidden(game: &mut Game<'_>, id: u32, seconds: f32) {
    let hidden = game.world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
        && game.world.model_state(id).is_some_and(|m| !m.scene.shown());
    if hidden {
        // The update's own whole milliseconds, as they are (`PUSH [ESP+0x1C]`), not made seconds and back.
        let ms = game.world.update_ms(id, crate::ai::ai_slice::ms_of(seconds));
        decay_by(game, id, ms as i32);
    }
}

/// Both halves for every creature, the shown ones' client time and the hidden ones' update time: what a test of the decay
/// runs in place of the client pass and the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn decay_corpses(f: &mut crate::scripting::commands::Functions<'_>, seconds: f32) {
    let order = f.game.world.update_order();
    crate::game::combat::decay::decay_corpses_shown(&mut f.game, seconds);
    for id in order {
        if crate::frame::turn_of(f.game.world, id).is_some() {
            crate::game::combat::decay::decay_corpse_hidden(&mut f.game, id, seconds);
        }
    }
}

/// `UpdateCorpseDecay` (0x006BC670) for one creature, `ms` whole milliseconds after its last (its one argument, an int,
/// added to the int at +0xC88 at 0x006BC6E6).
fn decay_by(game: &mut Game<'_>, id: u32, ms: i32) {
    // `UpdateCorpseDecay`'s first test is `IsDead` (slot 0x1D0, 0x006A3660): a living creature returns at once
    // (0x006BC67F), its clock, fade, step and the pending list as they are. A revived one keeps its id on the list (the
    // list's only other remover is the creature's destructor, 0x006BB154), where it counts toward the limit; its clock was
    // reset by the health handler (the revival, world/creature/life.rs), the step byte and the fade are not.
    if !game.world.creature_dead(id) {
        return;
    }
    // Then the top death effect, with its flag 3 (0x006BC691 `HasTopDeathEffect(+0x70, true)`): a creature still falling,
    // whose DEATH has not been raised, counts no time.
    if !game
        .world
        .effects(id)
        .is_some_and(|o| crate::game::effects::death::has_top_death_effect(o, true))
    {
        return;
    }
    // `SyncAlign::SetRate(+0x744, 0.0)` comes next (the gate 0x006BC69F, the call 0x006BC6A3): it stops a sync-align record's rate where the corpse has one.
    sync_align::set_rate(game.world, id, 0.0);
    if !decayable(game.world, game.tables(), id) {
        return;
    }
    // With more corpses waiting than `GetCorpseLimit` allows (CALL 0x006BC6D0, `JBE` 0x006BC6D7), this one is cut to delay 0.
    if game.world.decay.pending.len() > get_corpse_limit(game.world.interface.graphics_detail_level) {
        set_decay_delay(game.world, id, 0.0);
    }
    let total = game.world.decay.total_ms;
    let Some(o) = game.world.creature_mut(id) else { return };
    o.decay.dead_ms += f64::from(ms);
    let (dead, stepped) = (o.decay.dead_ms, o.decay.stepped);
    if dead >= total {
        // The end (0x006BC6F9): `SetFade(0.0, false)`: alpha 0, the flag (+0x1A4) false, which `ApplyFade` gives the model as
        // opacity 0 (the model is not drawn: [`CorpseDecay::fade`]), then `DecayCorpse(true)`, which
        // carries its own once-only guard (+0x794), then the pooled creature's `SetActive(0)` (0x006BC7B4), and last the
        // id off the pending list.
        o.decay.fade = Some(0.0);
        step(game, id, true);
        // A pooled creature is deactivated (slot 0x140(0), `SetActive`), which makes it available again for
        // `CreateObject` ([`World::set_active`]), dead as it is until it is taken.
        if game.world.creature(id).is_some_and(|o| o.pool.is_some()) {
            through_functions(game, |f| script_commands::set_active(&mut f.game, id, false));
        }
        game.world.decay.pending.retain(|&p| p != id);
        return;
    }
    let left = total - dead;
    if left < FADE_MS {
        o.decay.fade = Some((left / FADE_MS) as f32);
        if left <= STEP_LEFT_MS && !stepped {
            step(game, id, false);
        }
        game.world.decay.pending.retain(|&p| p != id);
    } else if !game.world.decay.pending.contains(&id) {
        game.world.decay.pending.push(id);
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::math::Vec3;

    struct Behaviours;
    impl crate::world::game::Data for Behaviours {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(appearance)
        }
        fn ground_height(&self, at: Vec3) -> Option<f32> {
            Some(at.x * 0.5 - 2.0)
        }
    }

    fn corpse(w: &mut World, appearance: i32) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = appearance;
        w.set_dead_for_test(c, true);
        // Its death effect, DEATH raised (flag 3): what `HasTopDeathEffect(true)` asks before any decay (0x006BC691).
        w.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                flags: vec![0, 0, 0, 1],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..Default::default()
        });
        c
    }

    fn run(w: &mut World, seconds: f32, n: usize) {
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&data);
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
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.fade, None);
        run(&mut w, 1.0, 2);
        // 59 s: 1 s left, half faded, the step (1.5 s left) has run.
        let d = &crate::test_support::creature_data(w.get(c).unwrap()).decay;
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
        assert!(w.destroyed.contains(&c));
    }

    #[test]
    fn a_corpse_of_a_gone_object_does_not_count_toward_the_limit() {
        let mut w = World::default();
        let gone: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
        run(&mut w, 1.0, 1);
        assert_eq!(w.decay.pending.len(), 7);
        for &g in &gone {
            w.destroy(g);
        }
        // Graphics detail 0: a limit of 5 (GetCorpseLimit 0x007C4BD0), under the 7 gone.
        w.interface.graphics_detail_level = 0;
        let fresh = corpse(&mut w, 0);
        run(&mut w, 1.0, 1);
        // Only the fresh corpse waits; it is not cut to delay 0 and nothing is queued for its destroy.
        assert_eq!(w.decay.pending, [fresh]);
        assert!(
            !crate::test_support::creature_data(w.get(fresh).unwrap())
                .decay
                .delay_set
        );
    }

    /// `~CCCreature` (0x006BAFE0) takes the creature off the pending list as it goes (`VectorRemoveValue` on 0x00C3552C,
    /// 0x006BB15D), before any update; the others keep their places.
    #[test]
    fn creature_destructor_0x006bafe0_takes_the_corpse_off_the_pending_list() {
        let mut w = World::default();
        let all: Vec<u32> = (0..3).map(|_| corpse(&mut w, 0)).collect();
        run(&mut w, 1.0, 1);
        assert_eq!(w.decay.pending, all, "fixture: all pending");
        w.destroy(all[1]);
        assert_eq!(w.decay.pending, [all[0], all[2]]);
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
        assert!(
            w.get(c)
                .is_some_and(|o| crate::test_support::creature_data(o).decay.fade.is_some())
        );
        run(&mut w, 1.0, 1);
        assert!(w.get(c).is_none());
        let d = corpse(&mut w, 0);
        w.decay.total_ms = 5000.0;
        // Faded by 5 s, the fade at alpha 0 (SetFade(0, false), 0x006BC6F9), but with no bag the step waits for 15 s dead
        // (0x3A98).
        run(&mut w, 1.0, 14);
        assert_eq!(
            w.get(d).map(|o| crate::test_support::creature_data(o).decay.fade),
            Some(Some(0.0))
        );
        run(&mut w, 1.0, 2);
        assert!(w.get(d).is_none());
    }

    #[test]
    fn too_many_corpses_cut_the_delay_to_nothing() {
        let mut w = World::default();
        // Graphics detail 0: a limit of 5 (GetCorpseLimit 0x007C4BD0).
        w.interface.graphics_detail_level = 0;
        let all: Vec<u32> = (0..8).map(|_| corpse(&mut w, 0)).collect();
        // The first update fills the pending list; the corpses seen over the limit are cut.
        run(&mut w, 1.0, 1);
        let cut = all
            .iter()
            .filter(|&&c| {
                w.get(c)
                    .is_some_and(|o| crate::test_support::creature_data(o).decay.delay_set)
            })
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
        let before = crate::test_support::creature_data(w.get(c).unwrap()).decay.clone();
        w.set_dead_for_test(c, false);
        run(&mut w, 1.0, 1);
        // UpdateCorpseDecay returns for the living (0x006BC67F): only the health handler resets the clock.
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay, before);
        w.set_dead_for_test(c, true);
        let area = w.place(c).unwrap().area;
        let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        if let Some(h) = w.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(c);
        }
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        // The test's data reads an appearance as its DecayBehaviour: 3 decays.
        w.model_state_mut(c).unwrap().appearance = DECAYING_APPEARANCE;
        run(&mut w, 1.0, 62);
        // The decay cleared the bag's flag (CALL 0x0075276D), so the creature's destructor left the bag (0x006BB17F) and
        // its link to the creature as it was.
        assert!(w.get(c).is_none() && w.get(bag).is_some());
        assert_eq!(
            w.get(bag).unwrap().placeable.as_ref().map(|h| h.container.is_body_bag),
            Some(0)
        );
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .and_then(|h| h.container.lootable_object.map(|o| o as i32))
                .as_ref(),
            Some(&(c as i32))
        );
        // The step dressed the bag in its corpse's model (0x007526F0): the creature's appearance kept on it.
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&DECAYING_APPEARANCE)
        );
        assert_eq!(
            w.get(bag).unwrap().placeable.as_ref().map(|h| h.container.is_body_bag),
            Some(0),
            "no longer a body bag"
        );
    }

    #[test]
    fn a_non_combatant_corpse_never_decays_unless_a_delay_was_set() {
        // CanCorpseDecay 0x006A3AD0: the template's Combatant (+0xBD4) refuses before the behaviour is asked.
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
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
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .no_permanent_death = true;
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(!crate::game::combat::decay::decayable(f.game.world, f.game.tables(), c));
        crate::test_support::creature_data_mut(f.game.world.get_mut(c).unwrap()).pool =
            Some(crate::world::pool::PoolRef {
                name: "pool".into(),
                available: false,
            });
        assert!(crate::game::combat::decay::decayable(f.game.world, f.game.tables(), c));
    }

    #[test]
    fn a_behaviour_3_creature_gets_a_decay_delay_even_with_nothing_to_loot() {
        // SpawnBodyBag 0x006A91E0 sets the delay first, before the loot test: the corpse fades about a second on though
        // the call made no bag.
        let mut w = World::default();
        let c = corpse(&mut w, 3);
        let other = corpse(&mut w, 0);
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::combat::body_bag::spawn_body_bag(&mut f.game, c, false);
        crate::game::combat::body_bag::spawn_body_bag(&mut f.game, other, false);
        assert_eq!(
            super::super::body_bag::body_bag(&w, c),
            crate::scripting::value::OBJECT_INVALID
        );
        assert!(crate::test_support::creature_data(w.get(c).unwrap()).decay.delay_set);
        assert!(
            !crate::test_support::creature_data(w.get(other).unwrap())
                .decay
                .delay_set
        );
    }

    /// `GetCorpseLimit` (0x007C4BD0): GraphicsDetailLevel 0 gives 5 (0x007C4BF0).
    #[test]
    fn get_corpse_limit_gives_5_at_detail_0() {
        assert_eq!(get_corpse_limit(0), 5);
    }

    /// `GetCorpseLimit` (0x007C4BD0): GraphicsDetailLevel 1 gives 10 (0x007C4BF9).
    #[test]
    fn get_corpse_limit_gives_10_at_detail_1() {
        assert_eq!(get_corpse_limit(1), 10);
    }

    /// `GetCorpseLimit` (0x007C4BD0): GraphicsDetailLevel 2 gives 15 (0x007C4C02).
    #[test]
    fn get_corpse_limit_gives_15_at_detail_2() {
        assert_eq!(get_corpse_limit(2), 15);
    }

    /// `GetCorpseLimit` (0x007C4BD0): GraphicsDetailLevel 3, the default, gives 20 (0x007C4C0B).
    #[test]
    fn get_corpse_limit_gives_20_at_the_default_detail_3() {
        assert_eq!(World::default().interface.graphics_detail_level, 3);
        assert_eq!(get_corpse_limit(3), 20);
    }

    /// `GetCorpseLimit` (0x007C4BD0): a level above 3 takes the `JA` (0x007C4BE7) to ESI as cleared (0x007C4BDD): 0.
    #[test]
    fn get_corpse_limit_gives_0_above_detail_3() {
        assert_eq!(get_corpse_limit(4), 0);
        assert_eq!(get_corpse_limit(100), 0);
        assert_eq!(get_corpse_limit(i32::MAX), 0);
    }

    /// `GetCorpseLimit` (0x007C4BD0): the compare is unsigned (`JA` 0x007C4BE7), so a negative level is above 3: 0.
    #[test]
    fn get_corpse_limit_gives_0_for_a_negative_detail() {
        assert_eq!(get_corpse_limit(-1), 0);
        assert_eq!(get_corpse_limit(i32::MIN), 0);
    }

    /// `UpdateCorpseDecay` (0x006BC670) asks `GetCorpseLimit` at each compare (CALL 0x006BC6D0): the option as it is now
    /// decides. 7 corpses wait uncut at detail 3 (20); once the detail drops to 0 (5), the next update cuts corpses while
    /// more than 5 wait: 2, each cut one fading and leaving the list.
    #[test]
    fn the_corpse_limit_follows_the_graphics_detail_as_it_changes() {
        let mut w = World::default();
        let all: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
        let cut = |w: &World| {
            all.iter()
                .filter(|&&c| crate::test_support::creature_data(w.get(c).unwrap()).decay.delay_set)
                .count()
        };
        run(&mut w, 1.0, 2);
        assert_eq!((w.decay.pending.len(), cut(&w)), (7, 0));
        w.interface.graphics_detail_level = 0;
        run(&mut w, 1.0, 1);
        assert_eq!((w.decay.pending.len(), cut(&w)), (5, 2));
    }

    /// `UpdateCorpseDecay` (0x006BC6D7, `JBE`): a corpse is cut only with more waiting than the limit, not as many. At
    /// detail 0 (5), of 7 new corpses the first 6 see at most 5 waiting and are kept; only the 7th sees 6 and is cut.
    #[test]
    fn a_corpse_is_cut_only_with_more_waiting_than_the_limit() {
        let mut w = World::default();
        w.interface.graphics_detail_level = 0;
        let all: Vec<u32> = (0..7).map(|_| corpse(&mut w, 0)).collect();
        run(&mut w, 1.0, 1);
        let cut = all
            .iter()
            .filter(|&&c| crate::test_support::creature_data(w.get(c).unwrap()).decay.delay_set)
            .count();
        assert_eq!((cut, w.decay.pending.len()), (1, 6));
    }

    /// Fixture: an appearance the test's data gives the DecayBehaviour that decays (3).
    const DECAYING_APPEARANCE: i32 = 3;

    /// `InitBodyBagFromCreature` (0x007526F0) runs the emptied-container check first (CALL 0x00752739): an empty bag that is
    /// destroyed when empty goes, and is not dressed; one whose destroy is pending (+0x2BD, 0x00752745) is not dressed
    /// either; a placeable that is not a body bag (+0x600, 0x00752733) is left alone.
    #[test]
    fn init_body_bag_from_creature_destroys_an_emptied_bag_first() {
        let mut w = World::default();
        let c = corpse(&mut w, DECAYING_APPEARANCE);
        let area = w.place(c).unwrap().area;
        let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        let plain = w.add(ObjectType::Placeable, "box", "box", area, Vec3::ZERO);
        let dying = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        for p in [bag, plain] {
            let o = w.get_mut(p).unwrap();
            if let Some(h) = o.placeable.as_mut() {
                h.container.lootable_object = Some(c);
            }
            if let Some(h) = o.placeable.as_mut() {
                h.container.cannot_add_items = true;
            }
            if let Some(h) = o.placeable.as_mut() {
                h.container.die_when_empty = true;
            }
        }
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        crate::world::objects::placeables::set_is_body_bag(&mut w, dying, 1);
        crate::world::destroy::queue(&mut w, dying, 1000);
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, plain, c);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, dying, c);
        assert!(w.get(bag).is_none(), "emptied and destroyed");
        assert_eq!(
            w.get(dying)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.is_body_bag),
            Some(1),
            "a bag whose destroy is pending is not dressed"
        );
        assert!(
            w.get(plain).is_some(),
            "no emptied check for a placeable that is no body bag"
        );
        assert!(
            !w.get(plain)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .is_some_and(|v| v != 0)
        );
    }

    #[test]
    fn a_decayed_corpses_bag_lies_on_the_ground_facing_as_it_did_and_a_dying_bag_is_left() {
        // InitBodyBagFromCreature 0x007526F0: the model, the corpse's orientation and the GroundHeight snap, none of it for
        // a bag whose own destroy is pending.
        let mut w = World::default();
        let c = corpse(&mut w, 3);
        let area = w.place(c).unwrap().area;
        let mut bags = Vec::new();
        for _ in 0..2 {
            let bag = w.add(
                ObjectType::Placeable,
                "bag",
                "gen_ip_bodybag",
                area,
                Vec3::new(4.0, 0.0, 9.0),
            );
            if let Some(h) = w.get_mut(bag).unwrap().placeable.as_mut() {
                h.container.lootable_object = Some(c);
            }
            crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
            bags.push(bag);
        }
        crate::world::destroy::queue(&mut w, bags[1], 1000);
        let dying_facing = w.place(bags[1]).unwrap().facing();
        w.place_mut(c).unwrap().set_facing(1.25);
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        for &bag in &bags {
            crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        }
        let (live, dying) = (w.get(bags[0]).unwrap(), w.get(bags[1]).unwrap());
        let (live_place, dying_place) = (w.place(bags[0]).unwrap(), w.place(bags[1]).unwrap());
        assert_eq!(live_place.position, Vec3::new(4.0, 0.0, 0.0));
        assert!((live_place.facing() - 1.25).abs() < 1e-3, "{}", live_place.facing());
        assert!(
            live.placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .is_some_and(|v| v != 0)
        );
        // The dying bag skips the dressing (0x0075273E): it stays a body bag (no `SetIsBodyBag(0)`), keeps its own facing and
        // is not snapped. (Its appearance may still be cached: the emptied check before it, 0x0074E710, names the linked corpse's
        // model at 0x0074E7A5 for a bag not to be added to, as every new placeable is, `InitFields` 0x0074EC94.)
        assert_eq!(dying_place.position, Vec3::new(4.0, 0.0, 9.0));
        assert_eq!(dying.placeable.as_ref().map(|h| h.container.is_body_bag), Some(1));
        assert_eq!(dying_place.facing(), dying_facing);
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
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .corpse
                .body_bag = Some(bag);
            crate::world::objects::placeables::set_is_body_bag(&mut w, bag, flag);
            w.destroy(c);
            pairs.push(bag);
        }
        assert!(w.get(pairs[0]).is_none());
        assert!(w.get(pairs[1]).is_some());
    }

    /// `CCPlaceable::SetIsBodyBag` (0x0074BD70): the visibility target and state at once, 0 for a flag and 1 without.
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
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        assert!(!crate::world::objects::scene::drawn(&w, bag));
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        assert!(crate::world::objects::scene::drawn(&w, bag));
    }

    /// Fixture: the corpse's money, what the loot's move takes.
    const PURSE: i32 = 7;

    /// A body bag recorded on the creature (+0x790) and linked back to it (+0x664).
    fn bagged(w: &mut World, c: u32) -> u32 {
        let area = w.place(c).unwrap().area;
        let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        if let Some(h) = w.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(c);
        }
        crate::world::objects::placeables::set_is_body_bag(w, bag, 1);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        bag
    }

    /// `DecayCorpse(atEnd)` (0x006B98E0) on the creature.
    fn decay_corpse(w: &mut World, c: u32, at_end: bool) {
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&data);
        crate::game::combat::decay::step(&mut f.game, c, at_end);
    }

    fn stepped(w: &World, c: u32) -> bool {
        crate::test_support::creature_data(w.get(c).unwrap()).decay.stepped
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

    /// 0x006B98F3..0x006B9902: with no bag (-1) the step waits for 15000 ms dead (`JL`); with a bag it does not wait.
    #[test]
    fn decay_corpse_without_a_bag_waits_15_seconds_dead() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = NO_BAG_WAIT_MS - 1.0;
        decay_corpse(&mut w, c, false);
        assert!(!stepped(&w, c));
        assert_eq!(crate::world::destroy::due_at(&w, c), None);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = NO_BAG_WAIT_MS;
        decay_corpse(&mut w, c, false);
        assert!(stepped(&w, c));
        let b = corpse(&mut w, 0);
        bagged(&mut w, b);
        decay_corpse(&mut w, b, false);
        assert!(stepped(&w, b), "a bag recorded: no wait");
    }

    /// When a corpse's recorded body bag is OBJECT_INVALID, as a save may write it, the corpse shall wait 15000 ms dead
    /// before its decay step, as one that never recorded a bag does. [CCCreature::DecayCorpse 0x006B98E0: `CMP EDI, -0x1`
    /// at 0x006B98F3, the `JL` at 0x006B9902; CCCreature::CCCreature 0x006B9ED0: -1 stored at 0x006BA3B4]
    #[test]
    fn a_bag_recorded_as_invalid_is_no_bag_to_the_decay_step() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = None;
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = NO_BAG_WAIT_MS - 1.0;
        decay_corpse(&mut w, c, false);
        assert!(!stepped(&w, c));
    }

    /// 0x006B9904..0x006B990B: a corpse `CanCorpseDecay` refuses (a non-combatant) is not stepped.
    #[test]
    fn decay_corpse_skips_a_corpse_that_may_not_decay() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        bagged(&mut w, c);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        w.set_money(c, PURSE);
        decay_corpse(&mut w, c, false);
        assert!(!stepped(&w, c));
        assert_eq!(crate::world::destroy::due_at(&w, c), None);
        assert_eq!(w.money(c), PURSE);
    }

    /// 0x006B990D: a pooled creature (+0xB60) is never stepped, though it may decay.
    #[test]
    fn decay_corpse_skips_a_pooled_creature() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        bagged(&mut w, c);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).pool = Some(crate::world::pool::PoolRef {
            name: "pool".into(),
            available: false,
        });
        w.set_money(c, PURSE);
        decay_corpse(&mut w, c, false);
        assert!(!stepped(&w, c));
        assert_eq!(crate::world::destroy::due_at(&w, c), None);
        assert_eq!(w.money(c), PURSE);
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

    /// 0x006B9949..0x006B9954: the loot moves into the bag, then the bag is dressed from the creature (no longer a body bag,
    /// its facing). The money moves as copper made from its template (`MoveLootToBag` 0x006B9620 makes it by
    /// `CreateItemsFromTemplate` 0x007595A0, and lowers the purse only when it is made, JZ 0x006B9879), so the host has one.
    #[test]
    fn decay_corpse_moves_the_loot_into_the_bag_and_dresses_it() {
        /// A host with the copper's template, any other answer the fixture's.
        struct WithCopper;
        impl crate::world::game::Data for WithCopper {
            fn m2da_int(&self, table: i32, column: &str, row: i32, default: &str) -> Option<i32> {
                Behaviours.m2da_int(table, column, row, default)
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, default: &str) -> Option<f32> {
                Behaviours.m2da_float(table, column, row, default)
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, default: &str) -> Option<String> {
                Behaviours.m2da_string(table, column, row, default)
            }
            fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
                Behaviours.decay_behaviour(appearance)
            }
            fn ground_height(&self, at: Vec3) -> Option<f32> {
                Behaviours.ground_height(at)
            }
            fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
                (resref == "gen_im_copper").then(|| crate::game::items::ItemTemplate {
                    tag: resref.into(),
                    ability: -1,
                    ..Default::default()
                })
            }
        }
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let bag = bagged(&mut w, c);
        w.set_money(c, PURSE);
        w.place_mut(c).unwrap().set_facing(1.25);
        {
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&WithCopper);
            crate::game::combat::decay::step(&mut f.game, c, false);
        }
        assert_eq!(w.money(c), 0, "the money moved");
        assert!(!w.backpack(bag).is_empty(), "as copper in the bag");
        let b = w.get(bag).unwrap();
        let b_place = w.place(bag).unwrap();
        assert_eq!(b.placeable.as_ref().map(|h| h.container.is_body_bag), Some(0));
        assert!((b_place.facing() - 1.25).abs() < 1e-3, "{}", b_place.facing());
    }

    /// 0x006B9947: a recorded bag gone or no placeable (`GetPlaceableById` null): stepped and destroyed, no loot moved.
    #[test]
    fn decay_corpse_with_its_bag_gone_or_no_placeable_moves_no_loot() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let area = w.place(c).unwrap().area;
        // A creature under the recorded id, linked back as a bag would be.
        let not_bag = w.add(ObjectType::Creature, "x", "x", area, Vec3::ZERO);
        if let Some(h) = w.get_mut(not_bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(c);
        }
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(not_bag);
        w.set_money(c, PURSE);
        decay_corpse(&mut w, c, false);
        assert!(stepped(&w, c));
        assert!(crate::world::destroy::due_at(&w, c).is_some());
        assert_eq!(w.money(c), PURSE);
        let d = corpse(&mut w, 0);
        let gone = bagged(&mut w, d);
        w.destroy(gone);
        w.set_money(d, PURSE);
        decay_corpse(&mut w, d, false);
        assert!(stepped(&w, d));
        assert!(crate::world::destroy::due_at(&w, d).is_some());
        assert_eq!(w.money(d), PURSE);
    }

    /// With no bag (-1) after 15 s, `GetPlaceableById(-1)` is null: the creature goes with its loot.
    #[test]
    fn decay_corpse_with_no_bag_destroys_the_creature_with_its_loot() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = NO_BAG_WAIT_MS;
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
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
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

    /// 0x006B995B: `AddInteractiveEffect` on the bag last. A bag that shows the sparkle (interactive, holding items, its
    /// primary action 3) gets one innate type 2 effect, itself the creator; an empty one none; one that holds it no second.
    #[test]
    fn decay_corpse_adds_the_bags_interactive_effect_once_when_it_shows_one() {
        let mut w = World::default();
        // The option's visual is the effect handler's own (0x007A01CD); the effect is added either way.
        w.interface.loot_shimmer = false;
        let step_with = |w: &mut World, c: u32| {
            let data = Lootable;
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&data);
            crate::game::combat::decay::step(&mut f.game, c, false);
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
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&data);
        crate::game::combat::decay::decay_by(&mut f.game, c, crate::ai::ai_slice::ms_of(seconds) as i32);
    }

    fn dead_ms(w: &World, c: u32) -> f64 {
        crate::test_support::creature_data(w.get(c).unwrap()).decay.dead_ms
    }

    /// 0x006BC67F: a living creature's update changes nothing.
    #[test]
    fn update_corpse_decay_leaves_a_living_creature_as_it_is() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = 100.0;
        w.set_dead_for_test(c, false);
        update_corpse_decay(&mut w, c, 1.0);
        assert_eq!(dead_ms(&w, c), 100.0);
        assert!(w.decay.pending.is_empty());
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.fade, None);
    }

    /// 0x006BC691: DEATH not raised (`HasTopDeathEffect(true)` false): no time, no list.
    #[test]
    fn update_corpse_decay_counts_nothing_before_death_is_raised() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        w.effects_mut(c).unwrap()[0].engine.set_flag(3, 0);
        update_corpse_decay(&mut w, c, 1.0);
        assert_eq!(dead_ms(&w, c), 0.0);
        assert!(w.decay.pending.is_empty());
    }

    /// 0x006BC6A3 before 0x006BC6AA: the sync-align rate is stopped even for a corpse that may not decay.
    #[test]
    fn update_corpse_decay_stops_the_sync_align_rate_before_the_decay_test() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let partner = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        let r = w.sync_align_mut(c).record_mut();
        r.creature = Some(partner);
        r.rate = 1.0;
        update_corpse_decay(&mut w, c, 1.0);
        let r = w.sync_aligns.get(&c).unwrap().record().unwrap();
        assert_eq!((r.rate, r.creature), (0.0, None));
        assert_eq!(dead_ms(&w, c), 0.0, "refused: no time");
    }

    /// 0x006BC6B1: a corpse `CanCorpseDecay` refuses counts no time and is put on no list.
    #[test]
    fn update_corpse_decay_counts_nothing_for_a_corpse_that_may_not_decay() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        update_corpse_decay(&mut w, c, 1.0);
        assert_eq!(dead_ms(&w, c), 0.0);
        assert!(w.decay.pending.is_empty());
    }

    /// While a dead creature is shown, the client update shall add to its time since death the whole milliseconds of its
    /// time, cut toward zero at each call, so a frame's part of a millisecond is never counted. [CCCreature::AIUpdate
    /// 0x006BD57E-0x006BD58C: FMUL by 1000.0, _ftol, UpdateCorpseDecay]
    #[test]
    fn a_shown_corpses_clock_counts_each_frames_whole_milliseconds_only() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        for _ in 0..60 {
            crate::game::combat::decay::decay_corpses_shown(&mut f.game, 1.0 / 60.0);
        }
        drop(f);
        assert_eq!(dead_ms(&w, c), 960.0, "sixty frames of 16.67 ms count 16 ms each");
    }

    /// 0x006BC6E6: the update's milliseconds are added to the time since death.
    #[test]
    fn update_corpse_decay_adds_the_update_time() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = 100.0;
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
        assert_eq!(w.decay.pending, [c]);
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.fade, None);
        // Exactly the fade time left: still waiting (`JGE` 0x006BC71A).
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = TOTAL_MS - FADE_MS;
        update_corpse_decay(&mut w, c, 0.0);
        assert_eq!(w.decay.pending, [c]);
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.fade, None);
    }

    /// 0x006BC71C..0x006BC76B: under the fade time left, the fade is the time left over it and the corpse leaves the list.
    #[test]
    fn update_corpse_decay_fades_by_the_time_left_and_leaves_the_list() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        update_corpse_decay(&mut w, c, 1.0);
        assert_eq!(w.decay.pending, [c], "fixture: pending");
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = TOTAL_MS - 1800.0;
        update_corpse_decay(&mut w, c, 0.0);
        let d = &crate::test_support::creature_data(w.get(c).unwrap()).decay;
        assert_eq!(d.fade, Some((1800.0 / FADE_MS) as f32));
        assert!(!d.stepped, "more than the step time left");
        assert!(w.decay.pending.is_empty());
    }

    /// 0x006BC73B..0x006BC750: the step runs with the step time or less left (`JG`), once.
    #[test]
    fn update_corpse_decay_steps_at_the_step_time_left() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = TOTAL_MS - STEP_LEFT_MS - 1.0;
        update_corpse_decay(&mut w, c, 0.0);
        assert!(!crate::test_support::creature_data(w.get(c).unwrap()).decay.stepped);
        assert_eq!(crate::world::destroy::due_at(&w, c), None);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .decay
            .dead_ms = TOTAL_MS - STEP_LEFT_MS;
        update_corpse_decay(&mut w, c, 0.0);
        assert!(crate::test_support::creature_data(w.get(c).unwrap()).decay.stepped);
        assert_eq!(
            crate::world::destroy::due_at(&w, c),
            Some(w.world_ms() + STEP_LEFT_MS as i64)
        );
    }

    /// 0x006BC795..0x006BC7DA: at the total the fade is 0, the step runs at once, a pooled creature is made inactive and
    /// the corpse leaves the list.
    #[test]
    fn update_corpse_decay_ends_the_corpse_at_the_total() {
        let mut w = World::default();
        w.clock_mut().now = 5.0;
        let (c, pooled) = (corpse(&mut w, 0), corpse(&mut w, 0));
        crate::test_support::creature_data_mut(w.get_mut(pooled).unwrap()).pool = Some(crate::world::pool::PoolRef {
            name: "pool".into(),
            available: false,
        });
        for id in [c, pooled] {
            w.activity_mut(id).unwrap().active = true;
            update_corpse_decay(&mut w, id, 1.0);
        }
        assert_eq!(w.decay.pending, [c, pooled], "fixture: pending");
        for id in [c, pooled] {
            crate::test_support::creature_data_mut(w.get_mut(id).unwrap())
                .decay
                .dead_ms = TOTAL_MS;
            update_corpse_decay(&mut w, id, 0.0);
        }
        let d = &crate::test_support::creature_data(w.get(c).unwrap()).decay;
        assert_eq!((d.fade, d.stepped), (Some(0.0), true));
        assert_eq!(
            crate::world::destroy::due_at(&w, c),
            Some(crate::test_support::ms_at(&w, 5.0))
        );
        assert!(w.activity(c).unwrap().active, "not pooled: left active");
        let p = w.get(pooled).unwrap();
        assert_eq!(crate::test_support::creature_data(p).decay.fade, Some(0.0));
        assert!(!w.activity(pooled).unwrap().active);
        assert_eq!(
            crate::world::destroy::due_at(&w, pooled),
            None,
            "a pooled one is not destroyed"
        );
        assert!(w.decay.pending.is_empty());
    }

    /// `CCPlaceable::LoadModel` (0x00752600, `SetSceneControlled(1)` at 0x00752679): an active placeable whose model has
    /// loaded is on the band pass's list.
    #[test]
    fn placeable_load_model_puts_an_active_placeable_on_the_scene_list() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "box", "box", area, Vec3::ZERO);
        w.activity_mut(p).unwrap().active = true;
        assert!(crate::world::objects::scene::scene_controlled_list(&w, |id| id == p).contains(&p));
    }

    /// A placeable is scene-controlled only by `LoadModel` (0x00752679): none before its model loads; and an inactive one is
    /// off the list (`SetSceneControlled`'s `IsActive`, 0x00698E6A).
    #[test]
    fn placeable_load_model_a_placeable_without_a_model_or_inactive_is_off_the_scene_list() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let unloaded = w.add(ObjectType::Placeable, "box", "box", area, Vec3::ZERO);
        let inactive = w.add(ObjectType::Placeable, "box2", "box2", area, Vec3::ZERO);
        w.activity_mut(unloaded).unwrap().active = true;
        w.activity_mut(inactive).unwrap().active = false;
        let list = crate::world::objects::scene::scene_controlled_list(&w, |id| id == inactive);
        assert!(!list.contains(&unloaded));
        assert!(!list.contains(&inactive));
    }

    /// `InitBodyBagFromCreature` (0x007526F0) loads the model named from the creature passed (`GetBodyBagModelName`
    /// 0x0074CB80, CALL 0x0075277B): the bag keeps that creature's appearance, by which the host draws it.
    #[test]
    fn placeable_load_model_gives_the_bag_its_corpses_model() {
        /// Fixture: the corpse's appearance.
        const CORPSE_LOOK: i32 = 12;
        let mut w = World::default();
        let c = corpse(&mut w, CORPSE_LOOK);
        let bag = bagged(&mut w, c);
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&CORPSE_LOOK)
        );
    }

    /// `InitBodyBagFromCreature` (0x007526F0): the model is named from the creature passed (CALL 0x00752764 with EDI, the
    /// argument), not from the creature the bag records (+0x664). The bag holds loot, as the decay's bag does: an empty one
    /// not to be added to has the recorded creature's appearance cached before, by the emptied check (0x0074E7A5), and the
    /// cache is filled once (0x0074CB30).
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
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, passed);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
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
        assert!(
            !crate::world::objects::scene::drawn(&w, bag),
            "fixture: a body bag is hidden"
        );
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        assert_eq!(
            w.get(bag).unwrap().placeable.as_ref().map(|h| h.container.is_body_bag),
            Some(0)
        );
        assert!(crate::world::objects::scene::drawn(&w, bag));
        w.destroy(c);
        assert!(w.get(bag).is_some());
    }

    /// `SetPosition(p, 0)` (0x00695540, CALL 0x00752815) with `GroundHeight`'s z (CALL 0x00752803): the bag keeps its x and
    /// y, its z the ground's there, and the move is one the host hears of.
    #[test]
    fn init_body_bag_from_creature_puts_the_bag_on_the_ground_under_it() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let high = bagged(&mut w, c);
        // The test's ground at x 6 is 1.0.
        w.place_mut(high).unwrap().position = Vec3::new(6.0, 3.0, 20.0);
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, high, c);
        assert_eq!(w.place(high).unwrap().position, Vec3::new(6.0, 3.0, 1.0));
        assert!(w.placed.contains(&high));
    }

    /// The move is unforced (PUSH 0x0 at 0x00752808; `SetPosition` returns at 0x00695568 for an equal place): a bag on the
    /// ground already is not moved and nothing follows a move.
    #[test]
    fn init_body_bag_from_creature_does_not_move_a_bag_already_on_the_ground() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let low = bagged(&mut w, c);
        // The test's ground at x 6 is 1.0.
        w.place_mut(low).unwrap().position = Vec3::new(6.0, 5.0, 1.0);
        w.placed.clear();
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, low, c);
        assert_eq!(w.place(low).unwrap().position, Vec3::new(6.0, 5.0, 1.0));
        assert!(!w.placed.contains(&low), "no position change");
        assert_eq!(
            w.get(low).unwrap().placeable.as_ref().map(|h| h.container.is_body_bag),
            Some(0),
            "dressed all the same"
        );
    }

    /// 0x00752733: a placeable whose body bag flag (+0x600) is 0 is left wholly as it is.
    #[test]
    fn init_body_bag_from_creature_leaves_a_placeable_that_is_no_body_bag() {
        let mut w = World::default();
        let c = corpse(&mut w, 12);
        w.place_mut(c).unwrap().set_facing(1.25);
        let area = w.place(c).unwrap().area;
        let plain = w.add(ObjectType::Placeable, "box", "box", area, Vec3::new(6.0, 3.0, 20.0));
        if let Some(h) = w.get_mut(plain).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(c);
        }
        let facing = w.place(plain).unwrap().facing();
        w.placed.clear();
        let data = Behaviours;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, plain, c);
        let p = w.get(plain).unwrap();
        let p_place = w.place(plain).unwrap();
        assert_eq!(p_place.position, Vec3::new(6.0, 3.0, 20.0));
        assert_eq!(p_place.facing(), facing);
        assert!(
            !p.placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .is_some_and(|v| v != 0)
        );
        assert!(!w.placed.contains(&plain));
    }

    /// 0x007527B4..0x007527C5: the bag's model takes the orientation of the creature's, so the bag faces as the corpse does.
    #[test]
    fn init_body_bag_from_creature_turns_the_bag_as_the_corpse_faces() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let bag = bagged(&mut w, c);
        w.place_mut(c).unwrap().set_facing(100.0);
        w.place_mut(bag).unwrap().set_facing(10.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        let facing = w.place(bag).unwrap().facing();
        assert!((facing - 100.0).abs() < 1e-3, "{facing}");
    }

    /// A bag that holds loot passes the emptied check (0x0074E710 does nothing for a full inventory) and keeps its loot and
    /// its link to the creature (+0x664) while it is dressed.
    #[test]
    fn init_body_bag_from_creature_keeps_the_loot_and_the_link_of_a_bag_that_holds_some() {
        let mut w = World::default();
        let c = corpse(&mut w, 0);
        let bag = bagged(&mut w, c);
        let area = w.place(c).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.holdings_mut(bag).unwrap().inventory.push(item);
        let b = w.get_mut(bag).unwrap();
        if let Some(h) = b.placeable.as_mut() {
            h.container.cannot_add_items = true;
        }
        if let Some(h) = b.placeable.as_mut() {
            h.container.die_when_empty = true;
        }
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::game::combat::decay::init_body_bag_from_creature(&mut f.game, bag, c);
        assert_eq!(w.holdings(bag).unwrap().inventory, vec![item]);
        let b = w.get(bag).unwrap();
        assert_eq!(
            b.placeable
                .as_ref()
                .and_then(|h| h.container.lootable_object.map(|o| o as i32))
                .as_ref(),
            Some(&(c as i32))
        );
        assert_eq!(b.placeable.as_ref().map(|h| h.container.is_body_bag), Some(0));
    }

    /// `UpdateCorpseDecay` (0x006BC670) has two callers: the client update (slot 0x160) for a shown corpse, which a
    /// conversation does not stop, and the creature's update for a hidden one, which it does (0x006BE771, the visible byte;
    /// 0x006BE51C, the participant's return).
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
        w.frozen.insert(shown);
        w.frozen.insert(hidden);
        let ms = |w: &World, c: u32| crate::test_support::creature_data(w.get(c).unwrap()).decay.dead_ms;
        run(&mut w, 1.0, 1);
        assert!(ms(&w, shown) > 0.0);
        assert_eq!(ms(&w, hidden), 0.0);
        w.frozen.clear();
        run(&mut w, 1.0, 1);
        assert!(ms(&w, hidden) > 0.0);
    }
}

/// The corpse-decay contracts of a creature's update (`CCCreature::UpdateCorpseDecay` 0x006BC670, with
/// `SEffectsHolder::HasTopDeathEffect` 0x0079F4A0): when a corpse's clock runs, when it fades and when it is gone.
#[cfg(test)]
mod corpse_tests {

    use crate::math::Vec3;
    use crate::test_support::{creature, set_health, world};
    use crate::{
        game::{
            combat::decay::{decay_corpse_hidden, decay_corpses_shown},
            effects::{DURATION_DEATH, EffectData},
        },
        world::World,
    };

    /// No tables: every appearance's DecayBehaviour is 0 (it decays).
    const NO_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        ..crate::test_support::Tables::NONE
    };

    /// A death effect (duration type 6), its flag 3 (DEATH raised, the effect's +0x54 flags) as given.
    fn death_effect(raised: bool, invalid: bool) -> EffectData {
        EffectData {
            duration_type: DURATION_DEATH,
            invalid,
            engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                flags: vec![0, 0, 0, i32::from(raised)],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..EffectData::default()
        }
    }

    /// A dead creature holding `effects`.
    fn corpse(w: &mut World, area: u32, effects: Vec<EffectData>) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        set_health(w, c, 0.0);
        *w.effects_mut(c).unwrap() = effects.into();
        c
    }

    /// `n` frames of `seconds`, both halves of the decay's update and the destroys due.
    fn run(w: &mut World, seconds: f32, n: usize) {
        for _ in 0..n {
            w.clock_mut().now += f64::from(seconds);
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&NO_TABLES);
            decay_corpses_shown(&mut f.game, seconds);
            for id in f.game.world.update_order() {
                decay_corpse_hidden(&mut f.game, id, seconds);
            }
            w.destroy_due();
        }
    }

    /// `UpdateCorpseDecay` 0x006BC691 (`HasTopDeathEffect(+0x70, true)`, its flag test 0x0079F4C9-0x0079F4CB): a dead creature
    /// whose death effect has not yet raised DEATH counts no decay time, however long it lies; once its DEATH is raised the
    /// clock runs and the corpse goes.
    #[test]
    fn update_corpse_decay_waits_for_the_death_to_be_raised() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area, vec![death_effect(false, false)]);
        run(&mut w, 1.0, 70);
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.dead_ms, 0.0);
        w.effects_mut(c).unwrap()[0].engine.set_flag(3, 1);
        run(&mut w, 1.0, 70);
        assert!(w.get(c).is_none(), "decayed once its DEATH was raised");
    }

    /// `HasTopDeathEffect` 0x0079F4C0: the top effect is chosen among every listed effect, invalid ones too
    /// (`FindTopAnimationEffect` 0x00A64640 tests no validity; the latest of equal priority wins), and an invalid top answers
    /// no (0x0079F4B4, 0x0079F4BA the death duration): a corpse whose latest death effect is invalid does not decay, though it
    /// holds an earlier valid one.
    #[test]
    fn has_top_death_effect_answers_no_for_an_invalid_top() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area, vec![death_effect(true, false), death_effect(true, true)]);
        run(&mut w, 1.0, 70);
        assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.dead_ms, 0.0);
    }

    /// `UpdateCorpseDecay` 0x006BC67F: a living creature's update changes nothing, so one revived while it waited to fade keeps
    /// its place on the pending list and counts toward CorpseLimit (0x006BC6D7): with a limit of 0 the next corpse is cut to
    /// delay 0 (`SetDecayDelay`, 0x0069F360) and starts to fade at once.
    #[test]
    fn update_corpse_decay_leaves_a_revived_creature_on_the_pending_list() {
        let (mut w, area) = world();
        // A graphics detail outside 0 to 3 gives `GetCorpseLimit` (0x007C4BD0) its 0.
        w.interface.graphics_detail_level = 4;
        let revived = corpse(&mut w, area, vec![death_effect(true, false)]);
        run(&mut w, 1.0, 1);
        set_health(&mut w, revived, 5.0);
        run(&mut w, 1.0, 1);
        let next = corpse(&mut w, area, vec![death_effect(true, false)]);
        run(&mut w, 1.0, 1);
        let d = &crate::test_support::creature_data(w.get(next).unwrap()).decay;
        assert!(d.delay_set, "cut to delay 0 by the revived creature's entry");
        assert!(d.fade.is_some(), "fading at once");
    }

    /// `UpdateCorpseDecay` 0x006BC6F9: at the end the fade is `SetFade(0.0, false)`: alpha 0 (what `ApplyFade` 0x00695080 gives the
    /// model as its opacity: the corpse is not drawn) with the flag +0x1A4 clear, and `DecayCorpse(true)` runs whatever the step did
    /// before (its own once-only guard, +0x794); the corpse is gone as the step's destroy falls due.
    #[test]
    fn update_corpse_decay_ends_at_alpha_zero() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area, vec![death_effect(true, false)]);
        run(&mut w, 1.0, 59);
        assert!(
            crate::test_support::creature_data(w.get(c).unwrap())
                .decay
                .fade
                .is_some(),
            "fading in its last 2 s"
        );
        run(&mut w, 0.5, 2);
        assert!(
            w.get(c)
                .is_none_or(|o| crate::test_support::creature_data(o).decay.fade == Some(0.0))
        );
        assert!(
            w.get(c)
                .is_none_or(|_| crate::game::combat::decay::corpse_fade(&w, c) == Some(0.0))
        );
        run(&mut w, 1.0, 1);
        assert!(w.get(c).is_none());
    }

    /// CCCreature::OnHealthChanged 0x006BC4B0 (the revive branch, 0x006BC586): it resets the clock and calls no `SetFade`
    /// (0x00695060, the only writer of the alpha), so a creature revived during its fade keeps the alpha it had.
    #[test]
    fn cccreature_on_health_changed_revive_leaves_the_corpse_fade() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area, vec![death_effect(true, false)]);
        run(&mut w, 1.0, 59);
        let faded = crate::game::combat::decay::corpse_fade(&w, c).expect("fading in its last 2 s");
        assert!(faded > 0.0 && faded < 1.0, "{faded}");
        set_health(&mut w, c, 5.0);
        run(&mut w, 0.1, 1);
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            Some(faded),
            "no SetFade on a revive"
        );
    }

    /// CCObject::SetVisible 0x0069A950 (SetVisibilityImmediate 0x00695C20 / UpdateFade 0x00695A90, each ending in SetFade 0x00695060):
    /// a creature whose corpse ended (its stored fade 0) and is reused, hidden by `SetActive(0)` and shown by `SetActive(1)`, is
    /// drawn whole again.
    #[test]
    fn cccreature_reused_after_its_corpse_ended_has_full_alpha() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area, vec![death_effect(true, false)]);
        run(&mut w, 1.0, 59);
        assert!(crate::game::combat::decay::corpse_fade(&w, c).is_some());
        crate::world::objects::scene::set_visible(&mut w, c, false, 0.0, 0.0);
        assert!(
            crate::game::combat::decay::corpse_fade(&w, c).is_some(),
            "hiding writes no alpha of the corpse's"
        );
        crate::world::objects::scene::set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(
            crate::game::combat::decay::corpse_fade(&w, c),
            None,
            "SetFade(1.0) on the show: drawn whole"
        );
    }

    /// `CCPlaceable::CacheBodyBagAppearanceType` 0x0074CB30: the bag keeps the appearance of its creature (+0x664) as it is at the first ask
    /// (+0x668 at 0), not as it is made; a creature gone by then gives 0, which stays.
    #[test]
    fn cache_body_bag_appearance_type_0x0074cb30_takes_the_creatures_appearance_at_the_first_ask() {
        use crate::world::doors::cache_body_bag_appearance_type;
        /// Fixture: made as.
        const MADE_AS: i32 = 7;
        /// Fixture: at first ask.
        const AT_FIRST_ASK: i32 = 9;
        /// Fixture: later.
        const LATER: i32 = 4;
        /// Fixture: An id no object has.
        const GONE: i32 = 0x7fff_0000;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = MADE_AS;
        let bag = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "bag",
            "bag",
            area,
            Vec3::ZERO,
        );
        if let Some(h) = w.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(c);
        }
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance),
            Some(0),
            "nothing is cached before an ask"
        );
        w.model_state_mut(c).unwrap().appearance = AT_FIRST_ASK;
        cache_body_bag_appearance_type(&mut w, bag, None);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&AT_FIRST_ASK)
        );
        w.model_state_mut(c).unwrap().appearance = LATER;
        cache_body_bag_appearance_type(&mut w, bag, None);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&AT_FIRST_ASK),
            "kept"
        );
        let orphan = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "bag2",
            "bag2",
            area,
            Vec3::ZERO,
        );
        if let Some(h) = w.get_mut(orphan).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(GONE as u32);
        }
        cache_body_bag_appearance_type(&mut w, orphan, None);
        assert_eq!(
            w.get(orphan)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&0)
        );
    }

    /// `CCPlaceable::CacheBodyBagAppearanceType` (0x0074CB30): the creature the asker passes is taken before the bag's own (0x0074CB43),
    /// and only the appearance row's word is kept (the 16-bit store at 0x0074CB5B).
    #[test]
    fn cache_body_bag_appearance_type_0x0074cb30_takes_the_creature_passed_and_its_word() {
        use crate::world::doors::cache_body_bag_appearance_type;
        /// Fixture: an appearance past a word, whose low word is `WORD`.
        const WIDE: i32 = 0x0001_0003;
        /// Fixture: `WIDE`'s low word.
        const WORD: i32 = 3;
        /// Fixture: the held creature's appearance.
        const HELD: i32 = 9;
        let (mut w, area) = world();
        let held = creature(&mut w, area, 0, Vec3::ZERO);
        let passed = creature(&mut w, area, 0, Vec3::ZERO);
        w.model_state_mut(held).unwrap().appearance = HELD;
        w.model_state_mut(passed).unwrap().appearance = WIDE;
        let bag = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "bag",
            "bag",
            area,
            Vec3::ZERO,
        );
        if let Some(h) = w.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(held);
        }
        cache_body_bag_appearance_type(&mut w, bag, Some(passed));
        assert_eq!(
            w.get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&WORD)
        );
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;

    #[test]
    fn the_decay_total_is_kept_when_set() {
        let mut decay = Decays::default();
        assert_eq!(decay.saved_total(false), None);
        decay.total_ms = 90_000.0;
        assert_eq!(decay.saved_total(false), Some(90_000));
        decay.total_ms = 60_000.0;
        assert_eq!(decay.saved_total(false), None);
        assert_eq!(decay.saved_total(true), Some(60_000));
    }
}
