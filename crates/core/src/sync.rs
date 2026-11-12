//! Sync abilities: two creatures held in one animation, the grabs and the overwhelms (read 2026-10-24 in the GOG exe for
//! the monsters' talents; DAOLib dev/ANIMATION.md, "Monsters' attack trees", has the clips). The scripts make each one
//! of two effects: the attacker's (`EFFECT_TYPE_GRABBING` 1029, `OVERWHELMING` 1043, put on itself at the ability's
//! first impact, its object 1 the victim, with `EFFECT_INTEGER_DONT_INTERPOLATE`) and the victim's (`GRABBED` 1028,
//! `OVERWHELMED` 1042, put on it at the next impact, its creator the attacker). The engine knows them as sync effects
//! by their ability's row in `syncabilityanimations` (m2da 101: Percentage, Distance, AngleATK, AngleTarg), shows each
//! as any effect with an animation is shown (ExecuteEffect's sub-action 51), refuses one at its apply when its holder
//! already shows as strong an effect or stands too far from its partner, and places the creature that shows one next
//! to its partner by the row. The attacker's clip's impacts are the ability's (`ability::effect_shown`,
//! `ability::animation_impact`). An effect's animation and priority are the effects' own (`EffectData::animation`, set
//! when the effect is made, and `effects::animation_priority`, 0x00A65380).

use crate::effects::EffectData;
use crate::effects::animation::{animation_priority, top_animation_effect};
use crate::vm::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// m2da_base's `Sync Ability Animations` (syncabilityanimations.gda): by ability, the pair's placement.
pub const TABLE_SYNC_ABILITIES: i32 = 101;
/// script.ldf's grab and overwhelm effects (effect_constants_h.nss).
pub const TYPE_GRABBED: i32 = 1028;
pub const TYPE_GRABBING: i32 = 1029;
pub const TYPE_OVERWHELMED: i32 = 1042;
pub const TYPE_OVERWHELMING: i32 = 1043;
/// The native types with an apply handler of their own (1 to 11): the sync rules of the apply are not theirs.
const LAST_NATIVE: i32 = 11;
/// EFFECT_TYPE_DEATH: its sync test is its int 0 (0x00A653D0).
const TYPE_DEATH: i32 = 7;
/// `EFFECT_INTEGER_DONT_INTERPOLATE` (effect_constants_h.nss: 3), the engine int sub-action 51 reads before it places
/// a creature (the unsync death sets it too, effects.rs).
const DONT_INTERPOLATE: usize = 3;
/// What the apply allows beyond the row's Distance before it refuses a sync effect (0x007A107A: `Distance + 1.0`).
const DISTANCE_SLACK: f32 = 1.0;

/// Whether an effect is a sync effect (`0x00A653D0`; its matcher `EffectMatcher::IsSync` 0x0079F2C0 answers this): a death by its int 0 above 0 (a deathblow's sync death); any
/// other with an ability, a priority above 0 and an animation, whose ability has a `syncabilityanimations` row with
/// `Percentage` above 0 (column hash 0x414A699C).
pub fn is_sync(data: &dyn Data, e: &EffectData) -> bool {
    if e.kind == TYPE_DEATH {
        return e.ints.first().copied().unwrap_or(0) > 0;
    }
    e.ability != 0
        && animation_priority(e) > 0
        && e.animation != 0
        && data
            .m2da_float(TABLE_SYNC_ABILITIES, "Percentage", e.ability, "")
            .is_some_and(|p| p > 0.0)
}

/// A sync effect's partner (`0x0079F510`): the effect's object 1 when its holder made it (`0x0079F4F0`: the creator
/// +0x40 is the holder; the attacker's GRABBING), else its creator (the victim's GRABBED: the attacker).
pub fn partner(holder: u32, e: &EffectData) -> u32 {
    if e.creator == holder {
        e.objects.get(1).copied().unwrap_or(OBJECT_INVALID)
    } else {
        e.creator
    }
}

/// Why the apply (`0x007A0E30`, 0x007A0F21..0x007A10FA) refuses a sync effect of a type with no handler of its own, or
/// none: its holder's top effect is at least as strong (its priority not below the new one's), or the holder stands
/// farther from the effect's partner than the ability's `Distance` (hash 0x909085DA) and a metre. A refused effect is
/// made invalid (0x00424030), raises no APPLY_EFFECT and is not kept, and its creator's effects of its ability by it
/// are removed (the filters `AbilityIs` and `CreatorIs`, read in 0x007A0E30).
///
/// The second answer says which: true when outranked (the creator's effects go), false when too far (the partner's).
pub fn refusal(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<(&'static str, bool)> {
    if (1..=LAST_NATIVE).contains(&e.kind) || !is_sync(data, e) {
        return None;
    }
    // The holder's top effect (creature +0x158 through 0x004621C0, `effects::top_animation_effect`).
    let top = world.get(holder).and_then(top_animation_effect).map(animation_priority);
    if top.is_some_and(|top| top >= animation_priority(e)) {
        return Some(("its holder shows an effect as strong", true));
    }
    let distance = data.m2da_float(TABLE_SYNC_ABILITIES, "Distance", e.ability, "")?;
    let (a, b) = (world.get(holder)?, world.get(partner(holder, e))?);
    let d = (0..3)
        .map(|i| (a.position[i] - b.position[i]).powi(2))
        .sum::<f32>()
        .sqrt();
    (d > distance + DISTANCE_SLACK).then_some(("its holder is too far from its partner", false))
}

/// Where a creature that begins to show an effect's one-shot clip is put and turned: sub-action 51 starts the clip through
/// `0x007A7290` when the effect's int 3 (`EFFECT_INTEGER_DONT_INTERPOLATE`, the +0x54 array) and its flag 0 are 0
/// (0x007AB1A5..0x007AB1BC; DAOLib dev/ANIMATION.md, "Sync abilities"), and so does the effects holder's slot 29
/// (`CCCreature` 0x006B9170, at 0x006B9251) for an effect it is handed (with int 3 set, slot 29 plays the clip through
/// slot 0xB0 instead, unplaced); `0x007A7290` makes the record (`0x007A6DA0`), `0x007A5A30` computes the result
/// from it and `0x007A4D50` (PlayClipTimed) plays the clip with it through `ApplyAnimationPlacement` 0x007A3370: the
/// place is the root-motion object's target and the facing its target yaw, which its update (0x00A65ED0) lerps to over
/// `percentage` of the clip's length ([`end_ms`]); only a clip with a gob track then moves its holder. Paragon keeps no
/// engine flags, so flag 0 is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The game's coordinates, where it is moved; none where it stays.
    pub position: Option<[f32; 3]>,
    /// The engine's facing (degrees, 0 along +y, `Object::facing`), where it is turned; none where it is not.
    pub facing: Option<f32>,
    /// The share of the clip's length the lerp takes: the sync row's `Percentage` (0.001 for a grab, 0.1 for an
    /// overwhelm), else the record's 0.25 (0x00AFF3E8). A share, not seconds (0x007A33D0..0x007A33E5, DAOLib
    /// dev/ANIMATION.md at b38ce35).
    pub percentage: f32,
}

/// The record's share when no sync row gives one (0x007A5A30, 0x00AFF3E8).
const DEFAULT_PERCENTAGE: f32 = 0.25;
/// The epsilon 0x007A5A30 compares the effect's float 2 with.
const EPSILON: f32 = 1e-6;

/// `Vector::ToAngle` (0x004EE570) of a flat vector: the engine's facing, 0 along +y, orientation (-sin a, cos a).
fn to_angle(v: [f32; 3]) -> f32 {
    (-v[0]).atan2(v[1]).to_degrees()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a + k * unit(b - a)`'s step: a point at k along the unit vector from `from` to `to`, from `to`.
fn along_from(to: [f32; 3], from: [f32; 3], k: f32) -> [f32; 3] {
    let v = sub(to, from);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 {
        return to;
    }
    [to[0] + k * v[0] / l, to[1] + k * v[1] / l, to[2] + k * v[2] / l]
}

/// The end time of the root motion's lerp in milliseconds (`ApplyAnimationPlacement` 0x007A3370): `ftol(percentage x the
/// clip's length in ms)`, at least 101 (0x65), which it hands to `CCCreature::SetRootMotionEndTime` (0x00695780: the animation's +0xE4,
/// the root motion's end time +0x64, [`crate::RootHold::end_ms`]).
pub fn end_ms(percentage: f32, clip_ms: i32) -> i32 {
    ((percentage * clip_ms as f32) as i32).max(101)
}

/// The placement of an effect's holder as it begins to show the effect's one-shot clip ([`Placement`]); none where the
/// effect has `EFFECT_INTEGER_DONT_INTERPOLATE` (its int 3) or nothing is placed. Each of a pair holds its own effect
/// and is placed by its own int 3 and role; the shipped grab and overwhelm scripts happen to set int 3 on the attacker's
/// effect only (monster_singletarget.nss, monster_talent_overwhelm.nss). The record (`0x007A6DA0`, from the effect's own +0x54 array): the partner ([`partner`]), whether the
/// holder made the effect, table 101 and the effect's ability as its row, the effect's float 2
/// (`EFFECT_FLOAT_KNOCKBACK_DISTANCE`), int 1 (1: face float 0; 2: vector 2 is the point), float 0 and vector 2.
/// Then `0x007A5A30`:
/// - With a partner other than the holder (int 1 not 2): where the ability has a sync row (`0x005CA7B0`: `Percentage`,
///   `AngleATK`, `AngleTarg`, `Distance`), the holder is put at the partner's place plus Distance along the partner's
///   orientation turned by −AngleTarg (the holder made the effect, the attacker) or AngleATK (the other, the victim),
///   and faces the partner's orientation reversed plus AngleATK (the attacker) or AngleTarg (the victim), over
///   Percentage of the clip; with no row it only turns to face the
///   partner (a knockdown's victim turns to its knocker). A float 2 below 0 then puts it |float 2| from the partner on
///   the line between them (the revenant's pull, −0.5).
/// - Int 1 of 1 faces it to float 0; of 2 faces it to vector 2, or away from it and |float 2| from it with float 2
///   below 0.
/// - A float 2 above 0 then moves it that far back along its facing (a knockback, away from its knocker).
///
/// The angles are degrees, measured from the partner's facing (FromYawPitchRoll 0x004EE200 multiplies by 0.0174533;
/// DAOLib dev/ANIMATION.md's pseudo-code, which this follows). [I: the yaw's sign, a yaw of +a taken to turn a facing by
/// +a and (0, 1, 0) (0x00C30260) to the facing's orientation; and that the scripts' DONT_INTERPOLATE on the attacker's
/// effect is the int 3 the engine reads there; slot 29's callers.]
pub fn placement(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<Placement> {
    if e.engine.ints.get(DONT_INTERPOLATE).copied().unwrap_or(0) != 0 {
        return None;
    }
    let me = world.get(holder)?;
    let float2 = e.engine.floats.get(2).copied().unwrap_or(0.0);
    let float0 = e.engine.floats.first().copied().unwrap_or(0.0);
    let int1 = e.engine.ints.get(1).copied().unwrap_or(0);
    let vector2 = e.engine.vectors.get(2).copied().unwrap_or([0.0; 3]);
    let (mut position, mut facing, mut percentage) = (me.position, me.facing(), DEFAULT_PERCENTAGE);
    let (mut turned, mut moved) = (false, false);
    let other = partner(holder, e);
    if other != holder
        && int1 != 2
        && let Some(p) = world.get(other)
    {
        let float = |column: &str| data.m2da_float(TABLE_SYNC_ABILITIES, column, e.ability, "");
        let row = float("Percentage")
            .filter(|&x| x > 0.0)
            .and_then(|pct| Some((pct, float("AngleATK")?, float("AngleTarg")?, float("Distance")?)));
        if let Some((pct, atk, targ, distance)) = row {
            percentage = pct;
            let (turn, then) = if e.creator == holder { (-targ, atk) } else { (atk, targ) };
            let along = (p.facing() + turn).to_radians();
            position = [
                p.position[0] - along.sin() * distance,
                p.position[1] + along.cos() * distance,
                p.position[2],
            ];
            moved = true;
            // The partner's orientation reversed (`Vector::ToAngle` 0x004EE570 of its negated +0x130), turned by `then`.
            let [x, y, _] = p.orientation;
            facing = crate::commands::facing_from(x.atan2(-y).to_degrees() + then);
        } else {
            facing = to_angle(sub(p.position, position));
        }
        turned = true;
        if float2 < -EPSILON {
            position = along_from(p.position, position, float2);
            moved = true;
        }
    }
    if int1 == 1 {
        facing = float0;
        turned = true;
    } else if int1 == 2 {
        if float2 >= -EPSILON {
            facing = to_angle(sub(vector2, position));
        } else {
            facing = to_angle(sub(position, vector2));
            position = along_from(vector2, position, float2);
            moved = true;
        }
        turned = true;
    }
    if float2 > EPSILON {
        let a = facing.to_radians();
        position = [
            position[0] + a.sin() * float2,
            position[1] - a.cos() * float2,
            position[2],
        ];
        moved = true;
    }
    (turned || moved).then_some(Placement {
        position: moved.then_some(position),
        facing: turned.then_some(facing),
        percentage,
    })
}

/// The placement `ComputeClipPlacement` (0x007A5A30) gives an interaction's clip (sub-action 53, `InteractWithObject` 0x007A6EA0
/// through `PlayClipWithPlacement` 0x007A6C10; its record is the one `DeathblowParams` zeroes, so no float 2, no point and no
/// ground height): with a partner other than the actor, the sync row `row` of `table` (123 or 124, `GetSyncPlacement`
/// 0x005CA7B0: `Percentage` above 0, `AngleATK`, `AngleTarg`, `Distance`) puts the actor at the partner's place plus Distance
/// along the partner's orientation turned by -AngleTarg (the initiator, the record's byte +4) or AngleATK, facing the partner's
/// orientation reversed plus AngleATK (the initiator) or AngleTarg, over Percentage of the clip; with no row it only turns to
/// face the partner, over the record's 0.25. None where the actor is its own partner or the partner is gone.
pub fn clip_placement(
    world: &World,
    data: &dyn Data,
    actor: u32,
    partner: u32,
    initiator: bool,
    table: i32,
    row: i32,
) -> Option<Placement> {
    if actor == partner {
        return None;
    }
    let (me, p) = (world.get(actor)?, world.get(partner)?);
    let float = |column: &str| data.m2da_float(table, column, row, "");
    let found = float("Percentage")
        .filter(|&x| x > 0.0)
        .and_then(|pct| Some((pct, float("AngleATK")?, float("AngleTarg")?, float("Distance")?)));
    Some(match found {
        Some((percentage, atk, targ, distance)) => {
            let (turn, then) = if initiator { (-targ, atk) } else { (atk, targ) };
            let along = (p.facing() + turn).to_radians();
            let [x, y, _] = p.orientation;
            // The partner's height is kept for the spot (0x007A5A30's position keeps its own z).
            Placement {
                position: Some([
                    p.position[0] - along.sin() * distance,
                    p.position[1] + along.cos() * distance,
                    p.position[2], // 0x007A5A30
                ]),
                facing: Some(crate::commands::facing_from(x.atan2(-y).to_degrees() + then)),
                percentage,
            }
        }
        None => Placement {
            position: None,
            facing: Some(to_angle(sub(p.position, me.position))),
            percentage: DEFAULT_PERCENTAGE,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    /// effects.gda (m2da 136).
    const TABLE_EFFECTS: i32 = 136;
    /// EFFECT_TYPE_PARALYZE, a native type.
    const TYPE_PARALYZE: i32 = 8;

    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_EFFECTS, "Priority", TYPE_GRABBED) => Some(989),
                (TABLE_EFFECTS, "Priority", TYPE_GRABBING) => Some(990),
                (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED | TYPE_OVERWHELMING) => Some(10),
                (TABLE_EFFECTS, "Priority", 1014) => Some(981),
                (TABLE_EFFECTS, "Animation", TYPE_GRABBED) => Some(2012),
                (TABLE_EFFECTS, "Animation", TYPE_GRABBING) => Some(2009),
                (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED) => Some(2055),
                (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING) => Some(2019),
                (TABLE_EFFECTS, "Animation", 1014) => Some(148),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
            // syncabilityanimations.gda's ogre grab and giant spider's overwhelm.
            match (table, row, column) {
                (TABLE_SYNC_ABILITIES, 90036, "Percentage") => Some(0.001),
                (TABLE_SYNC_ABILITIES, 90036, "Distance") => Some(2.33),
                (TABLE_SYNC_ABILITIES, 90036, "AngleATK") => Some(1.75),
                (TABLE_SYNC_ABILITIES, 90036, "AngleTarg") => Some(-1.9),
                (TABLE_SYNC_ABILITIES, 90133, "Percentage") => Some(0.1),
                (TABLE_SYNC_ABILITIES, 90133, "Distance") => Some(2.1),
                (TABLE_SYNC_ABILITIES, 90133, "AngleATK" | "AngleTarg") => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    fn creature(world: &mut World, at: [f32; 3], facing: f32) -> u32 {
        let id = world.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, at);
        world.get_mut(id).unwrap().set_facing(facing);
        id
    }

    /// An effect as made (0x00A650C0): its animation (+0x34) and priority (+0x38) from effects.gda's row for its type.
    fn effect(kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
        EffectData {
            kind,
            creator,
            ability,
            animation: Rows.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
            priority: Rows.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
            objects: vec![OBJECT_INVALID, victim],
            ..EffectData::default()
        }
    }

    #[test]
    fn the_lerp_ends_at_a_share_of_the_clip_and_never_before_101_ms() {
        assert_eq!(end_ms(0.25, 1367), 341);
        assert_eq!(end_ms(0.001, 1367), 101);
        assert_eq!(end_ms(0.1, 2000), 200);
    }

    #[test]
    fn grabs_and_overwhelms_are_sync_by_their_rows() {
        let e = effect(TYPE_GRABBING, 1, 90036, 2);
        assert!(is_sync(&Rows, &e));
        assert_eq!(animation_priority(&e), 990);
        // The ability makes it: a knockdown of no ability is none, one of the grab's would be.
        assert!(!is_sync(&Rows, &effect(1014, 1, 0, 2)));
        assert!(is_sync(&Rows, &effect(1014, 1, 90036, 2)));
        // An ability with no row.
        assert!(!is_sync(&Rows, &effect(TYPE_GRABBING, 1, 90037, 2)));
        // The partner: object 1 for the maker, the creator for the other.
        assert_eq!(partner(1, &e), 2);
        assert_eq!(partner(2, &effect(TYPE_GRABBED, 1, 90036, 2)), 1);
    }

    #[test]
    fn the_apply_refuses_a_sync_effect_shown_over_or_out_of_reach() {
        let mut w = World::default();
        let ogre = creature(&mut w, [0.0, 0.0, 0.0], 0.0);
        let hero = creature(&mut w, [0.0, 2.0, 0.0], 180.0);
        let grabbed = effect(TYPE_GRABBED, ogre, 90036, hero);
        assert_eq!(refusal(&w, &Rows, hero, &grabbed), None);
        // Knocked down (981) she can still be grabbed (989); an overwhelm (10) is refused.
        w.get_mut(hero)
            .unwrap()
            .effects
            .push(effect(1014, ogre, 0, OBJECT_INVALID));
        assert_eq!(refusal(&w, &Rows, hero, &grabbed), None);
        assert!(refusal(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).is_some());
        // Farther than Distance and a metre (3.33 m) from the ogre.
        w.get_mut(hero).unwrap().effects.clear();
        w.get_mut(hero).unwrap().position = [0.0, 3.4, 0.0];
        assert!(refusal(&w, &Rows, hero, &grabbed).is_some());
        // A native type is never the sync rules'.
        assert_eq!(
            refusal(&w, &Rows, hero, &effect(TYPE_PARALYZE, ogre, 90036, hero)),
            None
        );
    }

    #[test]
    fn the_victim_is_placed_in_front_of_its_partner_and_an_effect_with_int_3_not_at_all() {
        let mut w = World::default();
        let spider = creature(&mut w, [10.0, 10.0, 1.0], 90.0);
        let hero = creature(&mut w, [8.0, 11.0, 1.0], 0.0);
        // Facing 90 is along -x (orientation (-sin a, cos a)).
        let p = placement(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, spider, 90133, hero)).unwrap();
        let at = p.position.unwrap();
        assert!((at[0] - 7.9).abs() < 1e-4 && (at[1] - 10.0).abs() < 1e-4);
        assert_eq!(at[2], 1.0);
        assert!((p.facing.unwrap() - -90.0).abs() < 1e-4);
        assert!((p.percentage - 0.1).abs() < 1e-6);
        // The overwhelmer's own effect carries DONT_INTERPOLATE: it stays where it is.
        let mut own = effect(TYPE_OVERWHELMING, spider, 90133, hero);
        own.engine.ints = vec![0, 0, 0, 1];
        assert_eq!(placement(&w, &Rows, spider, &own), None);
    }

    #[test]
    fn the_grab_rows_angles_go_by_role() {
        // The ogre grab's row: AngleATK 1.75, AngleTarg -1.9, Distance 2.33 (DAOLib ANIMATION.md's pseudo-code).
        let mut w = World::default();
        let ogre = creature(&mut w, [0.0, 0.0, 0.0], 0.0);
        let hero = creature(&mut w, [0.0, 2.0, 0.0], 0.0);
        // The victim: turned +AngleATK from the ogre's facing, facing back plus AngleTarg.
        let p = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        let a = 1.75f32.to_radians();
        let at = p.position.unwrap();
        assert!((at[0] - -a.sin() * 2.33).abs() < 1e-4 && (at[1] - a.cos() * 2.33).abs() < 1e-4);
        assert!((p.facing.unwrap() - crate::commands::facing_from(180.0 - 1.9)).abs() < 1e-3);
        assert_eq!(p.percentage, 0.001);
        // The attacker, were its effect without int 3: turned -AngleTarg from the victim's facing, facing back plus AngleATK.
        let p = placement(&w, &Rows, ogre, &effect(TYPE_GRABBING, ogre, 90036, hero)).unwrap();
        let a = 1.9f32.to_radians();
        let at = p.position.unwrap();
        assert!((at[0] - -a.sin() * 2.33).abs() < 1e-4 && (at[1] - (2.0 + a.cos() * 2.33)).abs() < 1e-4);
        assert!((p.facing.unwrap() - crate::commands::facing_from(180.0 + 1.75)).abs() < 1e-3);
    }

    #[test]
    fn a_knockdown_turns_its_victim_to_the_knocker_and_its_distance_moves_it() {
        let mut w = World::default();
        let ogre = creature(&mut w, [0.0, 0.0, 0.0], 0.0);
        let hero = creature(&mut w, [0.0, 3.0, 0.0], 0.0);
        // No distance: turned to face the ogre (along -y, 180), not moved, over the record's 0.25 s.
        let mut knock = effect(1014, ogre, 90066, OBJECT_INVALID);
        let p = placement(&w, &Rows, hero, &knock).unwrap();
        assert_eq!(p.position, None);
        assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
        // EFFECT_FLOAT_KNOCKBACK_DISTANCE 2.0: 2 m back from the ogre, along +y.
        knock.engine.floats = vec![0.0, 0.0, 2.0];
        let at = placement(&w, &Rows, hero, &knock).unwrap().position.unwrap();
        assert!(at[0].abs() < 1e-4 && (at[1] - 5.0).abs() < 1e-4);
        // The revenant's pull, -0.5: half a metre from it, on the line between them.
        knock.engine.floats = vec![0.0, 0.0, -0.5];
        let at = placement(&w, &Rows, hero, &knock).unwrap().position.unwrap();
        assert!(at[0].abs() < 1e-4 && (at[1] - 0.5).abs() < 1e-4);
        // Its own effect with no partner places nothing.
        assert_eq!(placement(&w, &Rows, ogre, &effect(1014, ogre, 0, OBJECT_INVALID)), None);
    }

    #[test]
    fn an_interaction_clip_is_placed_by_the_partners_row_and_the_role() {
        struct Table123;
        impl Data for Table123 {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, row, column) {
                    (123, 7, "Percentage") => Some(0.5),
                    (123, 7, "Distance") => Some(1.0),
                    (123, 7, "AngleATK" | "AngleTarg") => Some(0.0),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let placeable = creature(&mut w, [0.0, 0.0, 0.0], 0.0);
        let hero = creature(&mut w, [3.0, 3.0, 0.0], 0.0);
        // A row: one metre along the partner's facing (+y), facing back at it, over half the clip.
        let p = clip_placement(&w, &Table123, hero, placeable, true, 123, 7).unwrap();
        let at = p.position.unwrap();
        assert!(at[0].abs() < 1e-4 && (at[1] - 1.0).abs() < 1e-4);
        assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
        assert_eq!(p.percentage, 0.5);
        // No row: only turned to face the partner, over the record's 0.25.
        let p = clip_placement(&w, &Table123, hero, placeable, true, 123, 8).unwrap();
        assert_eq!((p.position, p.percentage), (None, DEFAULT_PERCENTAGE));
        // Its own partner, or one that is gone: nothing.
        assert_eq!(clip_placement(&w, &Table123, hero, hero, true, 123, 7), None);
        assert_eq!(clip_placement(&w, &Table123, hero, 0x7ffe_0001, true, 123, 7), None);
    }
}
