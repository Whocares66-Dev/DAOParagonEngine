use super::{STEP_LEFT_MS, decayable, pooled};
use crate::game::Game;
use crate::game::combat::body_bag;
use crate::game::effects::shimmer;
use crate::game::items::loot;
use crate::scripting::delivery::through_functions;
use crate::world::destroy;
use crate::world::doors;
use crate::world::objects::placeables;
use crate::world::placement;
use crate::world::state::object::ObjectType;

/// With no body bag, a corpse waits this long dead (0x3A98) before the step runs.
pub(super) const NO_BAG_WAIT_MS: f64 = 15000.0;

/// `Decay(atEnd)` (0x006B98E0), once (+0x794): not with no bag before 15 s dead, nor for a corpse that may not decay,
/// nor a pooled one (+0xB60). It queues the creature's `DestroyObject` (`atEnd` 0 ms, else 1500 ms ahead, so the body
/// goes as the fade ends; the world's destroy path takes it) and moves the loot into the body bag. The bag stays (the
/// creature's destroy leaves it, `World::destroy`). The bag is then dressed as the corpse (0x007526F0,
/// `init_body_bag_from_creature`): its model, the corpse's facing and the ground under it. The step's last call,
/// `CCObject::AddInteractiveEffect` (0x0069B900, CALL 0x006B995B) on the bag, gives a bag that now holds loot its
/// interactive shimmer, the innate type 2 effect (`Functions::add_marker`). The bag is the one recorded (+0x790), whose
/// own link (+0x664) is this creature (`ForScript_SpawnBodyBag` 0x006A91E0 writes both, and a save keeps both), so the
/// loot moved (`fill_body_bag`, by the bag's link) is this creature's.
pub(super) fn step(game: &mut Game<'_>, creature: u32, at_end: bool) {
    let Some(c) = game.world.creature(creature) else { return };
    // +0x790 against OBJECT_INVALID (`CMP EDI, -0x1` at 0x006B98F3): a recorded -1, as a save may hold, is no bag.
    let bag = body_bag::recorded_body_bag(c);
    if c.decay.stepped || (bag == crate::scripting::value::OBJECT_INVALID && c.decay.dead_ms < NO_BAG_WAIT_MS) {
        return;
    }
    if !decayable(game.world, game.tables(), creature) || pooled(game.world, creature) {
        return;
    }
    let delay_ms = if at_end { 0 } else { STEP_LEFT_MS as i32 };
    if let Some(o) = game.world.creature_mut(creature) {
        o.decay.stepped = true;
    }
    destroy::queue(game.world, creature, delay_ms);
    // The recorded bag as `GetPlaceableById` (0x005D5B40, CALL 0x006B993E) answers it: none when it is gone or no
    // placeable (0x006B9947 `JZ`), and then nothing more.
    if game.world.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable) {
        loot::fill_body_bag(game, bag);
        init_body_bag_from_creature(game, bag, creature);
        shimmer::add_marker(game, bag); // CALL 0x006B995B
    }
}

/// `CCPlaceable::InitBodyBagFromCreature` (0x007526F0), the decay step's last act on the bag: only for a body bag
/// (+0x600, the test at 0x00752733). The emptied-container check runs first (`HandleEmptiedContainer` 0x0074E710, CALL
/// 0x00752739), which queues the destroy of a coin bag or one to be destroyed when empty; the rest is skipped for a bag
/// whose destroy is pending (+0x2BD, 0x0075273E). The bag's model is named with the creature passed
/// (`GetBodyBagModelName` 0x0074CB80, CALL 0x00752764, which caches its appearance at +0x668), the bag stops being a
/// body bag (`SetIsBodyBag(0)`, CALL 0x0075276D: shown at once) and the model is set (`CCPlaceable::LoadModel`
/// 0x00752600, CALL 0x0075277B), which the host draws by that name (`level::corpse_model_of`). Its model takes the
/// corpse's model's orientation (`AnimBase::GetOrientation` 0x00A5CD00 into `SetOrientation` 0x00A5CCC0, 0x007527B4 to
/// 0x007527C5), a creature's being level and turned to its facing, so the facing here. It is then moved
/// (`CCObject::SetPosition(p, 0)` 0x00695540, CALL 0x00752815) to its own x and y with the z `GroundHeight`
/// (0x00685430) gives there, where the host answers one (`Data::ground_height`).
///
/// Left: the model's add to the corpse's area's scene (slot 0x104, `AddToScene` 0x0074F7A0, CALL 0x0075279D) is the
/// host's drawing, core keeps no scene; and a bag with no area gets no ground (JZ 0x007527D8), which the only caller
/// (`DecayCorpse` 0x006B98E0) never passes: the bag is made in its creature's area (`spawn_body_bag`).
pub(super) fn init_body_bag_from_creature(game: &mut Game<'_>, bag: u32, creature: u32) {
    let Some(facing) = game
        .world
        .place(creature)
        .map(crate::world::state::object::place::Place::facing)
    else {
        return;
    };
    // The body bag's flag (+0x600, 0x0075272B).
    if game.world.placeable(bag).map_or(0, |h| h.container.is_body_bag) == 0 {
        return;
    }
    loot::emptied(game, bag);
    if game.world.activity(bag).is_none_or(|b| b.destroy_pending) {
        return;
    }
    doors::cache_body_bag_appearance_type(game.world, bag, Some(creature));
    // The bag is no longer a body bag (`SetIsBodyBag(0)`, CALL 0x0075276D): it is drawn from here on, and the
    // creature's destructor (0x006BB17F) leaves it.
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
            placement::set_position(f.game.world, f.game.tables(), bag, p, false);
        });
    }
}
