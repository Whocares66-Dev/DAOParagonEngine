use super::bag::step;
use super::{FADE_MS, STEP_LEFT_MS, decayable, get_corpse_limit, pooled, set_decay_delay};
use crate::animation::sync_align;
use crate::game::Game;
use crate::world::objects::script_commands;
use crate::world::state::object::ObjectType;

#[derive(Default, bevy_ecs::resource::Resource)]
struct ShownDecayIds(Vec<u32>);

/// The corpses' update (`UpdateCorpseDecay` 0x006BC670), `seconds` after the last: each dead creature that may decay
/// counts its time; a living one starts again. It has two callers, so two clocks (DAOLib dev/COMBAT.md):
/// - `CCCreature::Update` (0x006BE77E) for a creature whose visible byte (+0x1AC) is clear, with its update's
///   `ObjectTimer` milliseconds: a hidden creature decays at its turn in the time slice, not while its update is held
///   (a conversation);
/// - the client update (slot 0x160, 0x006BD58C) for a creature on `ClientAIMaster`'s list, with its throttled time
///   ([`crate::world::World::client_secs`]): a shown creature decays there, a conversation's participant included.
///
/// An object off the list and not updated (a pooled creature inactive in its pool, faded out) does not decay at all.
/// This is the client pass's half, once a frame before the creatures' updates: every creature on the list with its
/// client time.
///
/// The client update hands the clock whole milliseconds, its float seconds times the double 1000.0 (0x00AEBC00, `FMUL`
/// at 0x006BD57E) cut toward zero (`_ftol` 0x008E34F0 at 0x006BD584) at every call, so the part of a millisecond each
/// frame has over is lost: a frame of 16.67 ms counts 16, and a shown corpse's minute lasts about 62.5 s at 60 frames a
/// second.
pub fn decay_corpses_shown(game: &mut Game<'_>, seconds: f32) {
    if !game.world.world_runs() {
        return;
    }
    // An object destroyed (a corpse's end, an area let go) has left the list with its destructor (`Decays::forget`), so
    // no id of one gone counts toward the limit.
    let ecs = game.world.ecs_mut();
    let mut ids = std::mem::take(&mut ecs.get_resource_or_init::<ShownDecayIds>().0);
    let world = crate::world::World::from_ecs(ecs);
    ids.extend(
        world
            .visible_order()
            .iter()
            .copied()
            .filter(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)),
    );
    ids.sort_unstable();
    for id in ids.drain(..) {
        if let Some(seconds) = game.world.client_secs(id, seconds) {
            decay_by(game, id, crate::ai::ai_slice::ms_of(seconds) as i32);
        }
    }
    game.world.ecs_mut().resource_mut::<ShownDecayIds>().0 = ids;
}

/// The update's half of the corpses' decay for one creature at its turn (0x006BE771 `CMP byte [ESI+0x1AC], 0; JNZ`,
/// then 0x006BE781 `CALL UpdateCorpseDecay` with `[ESP+0x1C]`, the ms): a hidden creature, its own update time
/// (`ObjectTimer` +8), all the frames since its last update.
pub fn decay_corpse_hidden(game: &mut Game<'_>, id: u32, seconds: f32) {
    let hidden = crate::game::combat::is_creature(game.world, id)
        && game.world.model_state(id).is_some_and(|m| !m.scene.shown());
    if hidden {
        // The update's own whole milliseconds, as they are (`PUSH [ESP+0x1C]`), not made seconds and back.
        let ms = game.world.update_ms(id, crate::ai::ai_slice::ms_of(seconds));
        decay_by(game, id, ms as i32);
    }
}

/// `UpdateCorpseDecay` (0x006BC670) for one creature, `ms` whole milliseconds after its last (its one argument, an int,
/// added to the int at +0xC88 at 0x006BC6E6).
pub(super) fn decay_by(game: &mut Game<'_>, id: u32, ms: i32) {
    // `UpdateCorpseDecay`'s first test is `IsDead` (slot 0x1D0, 0x006A3660): a living creature returns at once
    // (0x006BC67F), its clock, fade, step and the pending list as they are. A revived one keeps its id on the list (the
    // list's only other remover is the creature's destructor, 0x006BB154), where it counts toward the limit; its clock
    // was reset by the health handler (the revival, world/creature/life.rs), the step byte and the fade are not.
    if !game.world.creature_dead(id) {
        return;
    }
    // Then the top death effect, with its flag 3 (0x006BC691 `HasTopDeathEffect(+0x70, true)`): a creature still
    // falling, whose DEATH has not been raised, counts no time.
    if !game
        .world
        .effects(id)
        .is_some_and(|o| crate::game::effects::death::has_top_death_effect(o, true))
    {
        return;
    }
    // `SyncAlign::SetRate(+0x744, 0.0)` comes next (the gate 0x006BC69F, the call 0x006BC6A3): it stops a sync-align
    // record's rate where the corpse has one.
    sync_align::set_rate(game.world, id, 0.0);
    if !decayable(game.world, game.tables, id) {
        return;
    }
    // With more corpses waiting than `GetCorpseLimit` allows (CALL 0x006BC6D0, `JBE` 0x006BC6D7), this one is cut to
    // delay 0.
    let over_limit =
        game.world.deaths().decay.pending.len() > get_corpse_limit(game.world.interface().graphics_detail_level);
    // Awakening's Blackmarsh dragon requests its entire eight-wisp pool on
    // every regeneration. The last wisp's DEATH brings the dragon back. If
    // the previous wave still occupies the pool, that event never arrives.
    // Start the normal fade once DEATH has run, on each use of this pool.
    let spent_wisp = game.world.creature(id).is_some_and(|c| {
        c.decay.dead_ms == 0.0
            && c.pool
                .as_ref()
                .is_some_and(|p| p.name.eq_ignore_ascii_case("stb110cr_fade_dragon_wisp.utc"))
    });
    if over_limit || spent_wisp {
        set_decay_delay(game.world, id, 0.0);
    }
    let total = game.world.deaths().decay.total_ms;
    let Some(o) = game.world.creature_mut(id) else { return };
    o.decay.dead_ms += f64::from(ms);
    let (dead, stepped) = (o.decay.dead_ms, o.decay.stepped);
    if dead >= total {
        // The end (0x006BC6F9): `SetFade(0.0, false)`: alpha 0, the flag (+0x1A4) false, which `ApplyFade` gives the
        // model as opacity 0 (`CorpseDecay::fade`), then `DecayCorpse(true)` with its once-only guard (+0x794),
        // then the pooled creature's `SetActive(0)` (0x006BC7B4), and last the id off the pending list.
        o.decay.fade = Some(0.0);
        step(game, id, true);
        // A pooled creature is deactivated (slot 0x140(0), `SetActive`), which makes it available again for
        // `CreateObject` ([`set_active`](crate::world::objects::script_commands::set_active)), dead as it is until it
        // is taken.
        if pooled(game.world, id) {
            script_commands::set_active(game, id, false);
        }
        game.world.deaths_mut().decay.forget(id);
        return;
    }
    let left = total - dead;
    if left < FADE_MS {
        o.decay.fade = Some((left / FADE_MS) as f32);
        if left <= STEP_LEFT_MS && !stepped {
            step(game, id, false);
        }
        game.world.deaths_mut().decay.forget(id);
    } else if !game.world.deaths().decay.pending.contains(&id) {
        game.world.deaths_mut().decay.pending.push(id);
    }
}
