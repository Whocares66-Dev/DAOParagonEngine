//! Ability table rows and their range and animation data.

use super::TARGET_BODY;
use crate::TABLE_ABILITIES;
use crate::world::game::Data;

/// The farthest an ability is used from: a ranges.gda `PrimaryRange` is capped here (`0x0069F330`).
pub const MAX_RANGE: f32 = 60.0;

/// m2da_base's numbers of the tables read (the scripts' `TABLE_*`; DAOLib dev/gda_tables.csv):
/// ranges, spellconjuringspeeds, anim_* (Animations), prj_base (Projectiles).
const TABLE_RANGES: i32 = 134;
const TABLE_CONJURING_SPEEDS: i32 = 135;
const TABLE_ANIMATIONS: i32 = 0;

/// The columns of an ability's abi_* row the engine reads to carry it out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbilityRow {
    pub id: i32,
    /// 1 talent, 2 spell, 3 skill, 4 item (`ABILITY_TYPE_*`).
    pub ability_type: i32,
    pub cost: f32,
    pub target_type: i32,
    /// Its ranges.gda row; 0 for melee reach.
    pub range: i32,
    /// Its spellconjuringspeeds.gda row.
    pub speed: i32,
    /// anim_* rows of its conjure and its cast, 0 for none.
    pub conjure_anim: i32,
    pub cast_anim: i32,
    /// Its prj_base row, 0 for none.
    pub projectile: i32,
    /// Its conjure's visual effect (ConjureVFX, a row of the visual effects table), 0 for none.
    pub conjure_vfx: i32,
    /// Crust_ID: the caster's crust hook its projectile is held at before its release (crusts.gda's:
    /// 2 Right Cast, 3 Left Cast, 5 Head; 0 the node Prop01), read by the projectile's maker alone.
    pub crust: i32,
    pub flags: i32,
    /// `ConjureAnim`, `Speed` or `ConjureVFX` could not be read: the builder (0x00743F50) then queues no sub-action 50
    /// (0x00744576, 0x00744596, 0x007445B6), its approach and turn left to run and the command to end after them.
    pub conjure_unread: bool,
    /// Flag 7 of the approach to within its reach (sub-action 15; the builder 0x00743F50 at 0x00744387..0x00744406):
    /// the row's own `Projectile` is not 0, over the 0 stored at 0x0074437F which `CRules::GetInt` leaves where the row
    /// has no such cell, so the approach asks a line of sight. It is the row's as read, whatever projectile the use
    /// then flies (`projectile` is the weapon's for an archer's shot).
    pub approach_sight: bool,
}

impl AbilityRow {
    /// The ability's row; none where `AbilityType`, `TargetType` or `Range` cannot be read (the
    /// step then queues nothing and the command ends, `0x00743F50`).
    pub fn read(data: &dyn Data, ability: i32) -> Option<Self> {
        let int = |c: &str| data.m2da_int(TABLE_ABILITIES, c, ability, "");
        let ability_type = int("AbilityType")?;
        let target_type = int("TargetType")?;
        let range = int("Range")?;
        let cost = data.m2da_float(TABLE_ABILITIES, "Cost", ability, "").unwrap_or(0.0);
        let speed = int("Speed");
        let conjure_anim = int("ConjureAnim");
        let cast_anim = int("CastAnim").unwrap_or(0);
        let projectile = int("Projectile").unwrap_or(0);
        let conjure_vfx = int("ConjureVFX");
        Some(Self {
            id: ability,
            ability_type,
            target_type,
            range,
            cost,
            speed: speed.unwrap_or(0),
            conjure_anim: conjure_anim.unwrap_or(0),
            cast_anim,
            projectile,
            conjure_vfx: conjure_vfx.unwrap_or(0),
            crust: int("Crust_ID").unwrap_or(0),
            flags: int("Flags").unwrap_or(0),
            conjure_unread: conjure_anim.is_none() || speed.is_none() || conjure_vfx.is_none(),
            approach_sight: projectile != 0,
        })
    }

    /// Flag 13 of the approach to within its reach of an object (sub-action 15; the builder 0x00743F50 at
    /// 0x00744433..0x00744440): `TargetType`'s body bit (`SHR EAX, 6; AND EAX, 1`), which lets the approach go on to a
    /// dead target (`ApproachTargetValid` 0x007A59C0, its last argument). The approach of a `Range` 0 ability
    /// (sub-action 4) is given no such flag.
    pub fn approach_allows_dead(&self) -> bool {
        self.range != 0 && self.target_type & TARGET_BODY != 0
    }

    /// The distance it is used from: ranges.gda's `PrimaryRange` of its `Range`, capped at 60 m;
    /// none for `Range` 0, used from melee reach (attack.rs's `reach`).
    pub fn reach(&self, data: &dyn Data) -> Option<f32> {
        (self.range != 0).then(|| {
            data.m2da_float(TABLE_RANGES, "PrimaryRange", self.range, "")
                .unwrap_or(0.0)
                // `ClampReach60` (0x0069F330) caps the top only: x below 60 passes whatever its sign, 60 for x >= 60 or
                // NaN (0x0069F33F, the x87 flag test).
                .min(MAX_RANGE)
        })
    }

    /// How many loops of its conjure's loop clip it plays: spellconjuringspeeds.gda's `Speed` of
    /// its `Speed` row (1 Instant 0, 2 Fast 1, 3 Normal 2, 4 Slow 4, 5 Ritual 6).
    pub fn conjure_loops(&self, data: &dyn Data) -> i32 {
        data.m2da_int(TABLE_CONJURING_SPEEDS, "Speed", self.speed, "")
            .unwrap_or(0)
            .max(0)
    }

    /// The anim_* row of its conjure's loop clip: anim_*'s `TransitionTo` of `ConjureAnim`
    /// (`0x005CA6B0`); none without a conjure.
    pub fn conjure_loop_anim(&self, data: &dyn Data) -> Option<i32> {
        (self.conjure_anim > 0)
            .then(|| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", self.conjure_anim, ""))
            .flatten()
            .filter(|r| *r > 0)
    }
}
