use super::{ClipRequest, PlacedPlay, Placement, compute_clip_placement};
use crate::game::effects::sync_pair::{is_sync, partner};
use crate::game::effects::{EffectData, TYPE_DEATH};
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// m2da_base's `Sync Ability Animations` (syncabilityanimations.gda): by ability, the pair's placement.
pub const TABLE_SYNC_ABILITIES: i32 = 101;
/// script.ldf's grab and overwhelm effects (effect_constants_h.nss).
pub const TYPE_GRABBED: i32 = 1028;
pub const TYPE_GRABBING: i32 = 1029;
pub const TYPE_OVERWHELMED: i32 = 1042;
pub const TYPE_OVERWHELMING: i32 = 1043;
/// `EFFECT_INTEGER_DONT_INTERPOLATE` (effect_constants_h.nss: 3), the engine int sub-action 51 reads before it places
/// a creature (the unsync death sets it too, effects.rs).
const DONT_INTERPOLATE: usize = 3;

/// The effect's engine ints, floats and vector the record (`SyncEffectPlacement` 0x007A6DA0) reads: `GetInteger(1)`
/// (0x007A6E38 and 0x007A6E58, how to face), `GetFloat(2)` (0x007A6E2B, the knockback distance) and `GetVector(2)`
/// (0x007A6E6B, the point).
const RECORD_INT_FACING: usize = 1;
/// `GetFloat(2)` at 0x007A6E2B.
const RECORD_FLOAT_DISTANCE: usize = 2;
/// `GetVector(2)` at 0x007A6E6B.
const RECORD_VECTOR_POINT: usize = 2;
/// The values of the effect's int 1 that ask to face float 0 (`CMP EAX, 0x1` at 0x007A6E3D) and the point (`CMP EAX,
/// 0x2` at 0x007A6E5D).
pub(super) const FACE_FLOAT0: i32 = 1;
/// `CMP EAX, 0x2` at 0x007A6E5D.
pub(super) const FACE_POINT: i32 = 2;

/// `CSSubActionHandler::PlayEffectOneShotPlaced` (0x007A7290): an effect's one-shot clip (its animation, +0x34 at
/// 0x007A72DD) played placed. It fills the placement's record through `SyncEffectPlacement` (0x007A6DA0 at 0x007A72CE:
/// [`placement`]; the record's side that writes the creature, the maker's dwarf offset, is [`sync_effect_record`]) and
/// plays the clip with it through `PlayClipTimed` (0x007A4D50 at 0x007A72E8), which fades it in by the record's share
/// whether or not the record places the holder: `ComputeClipPlacement` (0x007A5A30) stores the share before it looks
/// for a partner, so a holder with no partner and nothing else to face is played at the default share's blend, 3.0, not
/// at its callers' own. `None` where the effect's int 3 is set: neither caller plays such an effect through here
/// (`ExecuteEffect` 0x007AAC10 at 0x007AB1BE, `OnSyncEffectApplied` 0x006B9170 at 0x006B924A).
///
/// Not ported, as nothing can tell them apart: the record's starting values (zeros at +0x10..+0x20, 1.0 at +0x24:
/// 0x007A729E..0x007A72BF) are all overwritten by `ComputeClipPlacement` before the play reads them, and its byte +0x28
/// (0x007A72C3), slot 0xB0's last argument in `PlayClipTimed` (0x007A4D93), is written by nothing else, so it is always
/// 0.
pub fn play_effect_one_shot_placed(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<PlacedPlay> {
    if dont_interpolate(e) {
        return None;
    }
    // The effect's record asks no share of its own (0 at 0x007A6DA0), so one that places nothing holds the default.
    Some(PlacedPlay::from(effect_placement(world, data, holder, e)))
}

/// The placement of an effect's holder as it begins to show the effect's one-shot clip ([`Placement`]); none where the
/// effect has `EFFECT_INTEGER_DONT_INTERPOLATE` (its int 3) or nothing is placed. Each of a pair holds its own effect
/// and is placed by its own int 3 and role; the shipped grab and overwhelm scripts happen to set int 3 on the
/// attacker's effect only (monster_singletarget.nss, monster_talent_overwhelm.nss). The record (`SyncEffectPlacement`
/// 0x007A6DA0, from the effect's own +0x54 array): the partner ([`partner`]), whether the holder made the effect, table
/// 101 and the effect's ability as its row, the effect's float 2 (`EFFECT_FLOAT_KNOCKBACK_DISTANCE`), int 1 (1: face
/// float 0; 2: vector 2 is the point), float 0 and vector 2 and a share of 0, then [`compute_clip_placement`].
///
/// [I: that the scripts' DONT_INTERPOLATE on the attacker's effect is the int 3 the engine reads there; slot 29's
/// callers.]
pub fn placement(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<Placement> {
    if dont_interpolate(e) {
        return None;
    }
    effect_placement(world, data, holder, e)
}

fn effect_placement(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<Placement> {
    let int1 = e.engine.ints().get(RECORD_INT_FACING).copied().unwrap_or(0);
    let request = ClipRequest {
        float2: e.engine.floats().get(RECORD_FLOAT_DISTANCE).copied().unwrap_or(0.0),
        float0: e.engine.floats().first().copied().unwrap_or(0.0),
        point: e
            .engine
            .vectors()
            .get(RECORD_VECTOR_POINT)
            .copied()
            .unwrap_or(Vec3::ZERO),
        face_float0: int1 == FACE_FLOAT0,
        face_point: int1 == FACE_POINT,
        ..ClipRequest::new(partner(holder, e), e.creator == holder, TABLE_SYNC_ABILITIES, e.ability)
    };
    compute_clip_placement(world, data, holder, &request)
}

/// What `CSSubActionHandler::ExecuteEffect` (0x007AAC10) does as it shows the holder's top effect of `kind` (0x007AB171
/// `effect_shown`, then): for a sync effect ([`is_sync`], the `IsSync` flag the sub-action keeps in a local, tested at
/// 0x007AB176) the holder is bound to the effect's partner (`SyncPartner` 0x0079F510, stored at creature +0x744:
/// 0x007AB181-0x007AB186), so the pair's clips can align it ([`crate::animation::sync_align`]).
pub fn sync_effect_shown(world: &mut World, data: &dyn Data, holder: u32, kind: i32) {
    let Some(e) = shown_effect(world, holder, kind) else {
        return;
    };
    if is_sync(data, e) {
        let other = partner(holder, e);
        world.sync_bind(holder, other);
    }
}

/// The holder's first valid effect of `kind`, the one sub-action 51 shows.
fn shown_effect(world: &World, holder: u32, kind: i32) -> Option<&EffectData> {
    world.effects(holder)?.valid().find(|e| e.kind == kind)
}

/// The record side of `SyncEffectPlacement` (0x007A6DA0, before `ComputeClipPlacement`), for the holder's effect of
/// `kind` as the sub-action places it (its int 3 clear, [`placement`]'s gate): where the holder made the effect
/// (`IsHolderCreator`), the creator's dwarf offset ([`creator_dwarf_offset`], 0x007A6E12 and 0x007A6E1F).
pub fn sync_effect_record(world: &mut World, data: &dyn Data, holder: u32, kind: i32) {
    let Some(e) = shown_effect(world, holder, kind) else {
        return;
    };
    if dont_interpolate(e) || e.creator != holder {
        return;
    }
    let (other, ability) = (partner(holder, e), e.ability);
    set_creator_dwarf_offset(world, data, holder, other, ability);
}

/// Whether the effect has `EFFECT_INTEGER_DONT_INTERPOLATE` (its engine int 3) set: its holder is not placed as its
/// clip begins (`GetInteger(3)` at 0x006B9242 in `OnSyncEffectApplied`, and sub-action 51's at 0x007AB1A5).
pub fn dont_interpolate(e: &EffectData) -> bool {
    e.engine.ints().get(DONT_INTERPOLATE).copied().unwrap_or(0) != 0
}

/// The dwarf offset of a sync effect's creator, as its clip begins: its record's dwarf offset set back to 1.0 where it
/// has one (0x007A6E12 in the placed one-shot's record; 0x006B9279 in `OnSyncEffectApplied`'s unplaced branch) and
/// `SetDwarfOffsetFromTable` asked of table 0x65, the effect's ability row and the partner's id (0x007A6E1F;
/// 0x006B9291): the offset is set where the partner is a creature (`GetCreatureById` 0x005D58C0 at 0x007C160E: any
/// other object answers null) whose appearance row is [`crate::game::combat::deathblow::DWARF_APPEARANCE`] and the row
/// has a `DwarfOffset` above 1e-6.
pub fn creator_dwarf_offset(world: &mut World, data: &dyn Data, holder: u32, e: &EffectData) {
    set_creator_dwarf_offset(world, data, holder, partner(holder, e), e.ability);
}

fn set_creator_dwarf_offset(world: &mut World, data: &dyn Data, holder: u32, other: u32, ability: i32) {
    if let Some(r) = world
        .part_mut::<crate::animation::sync_align::SyncAlign>(holder)
        .and_then(|s| s.record_mut_if_made())
    {
        r.dwarf_offset = 1.0;
    }
    let kind_three = world
        .get(other)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        && world
            .model_state(other)
            .is_some_and(|m| m.appearance == crate::game::combat::deathblow::DWARF_APPEARANCE);
    let value = data
        .m2da_float(
            TABLE_SYNC_ABILITIES,
            crate::game::combat::deathblow::COLUMN_DWARF_OFFSET,
            ability,
            "",
        )
        .unwrap_or(0.0);
    if let Some(s) = world.sync_align_mut(holder) {
        s.set_dwarf_offset_from_table(kind_three, value);
    }
}

/// A sync death shown by sub-action 51 (a deathblow's, `PlayEffectOneShotPlaced` 0x007A7290 at 0x007AB1C7): the holder
/// bound to its partner ([`sync_effect_shown`]) and the record side of its placement ([`sync_effect_record`]).
pub fn sync_death_shown(world: &mut World, data: &dyn Data, holder: u32) {
    sync_effect_shown(world, data, holder, TYPE_DEATH);
    sync_effect_record(world, data, holder, TYPE_DEATH);
}
