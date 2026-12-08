//! The party's Survival and the creatures its leader tracks.

use super::SURVIVAL_ABILITY;
use crate::game::combat;
use crate::game::party::membership;
use crate::world::World;
use crate::world::game::Data;

/// Whether the party's tracking holds `o` (the newcomers' loop of `0x006B8540`, 0x006B87A2-0x006B8820): a Trackable
/// creature (+0xB94, default 1) whose level as the interface last showed it (`Attributes[15]`, the Total at +0x78 of
/// the creature's element 15, truncated: 0x006B87DD) is at most the party's threshold (+0x428, 0x006B87EE), or, still
/// Trackable, a darkspawn (race 7, 0x006B8805) with Sense Darkspawn (flag 0x20, 0x006B880F). The level is that of every
/// creature, not a party member's alone: `AIUpdate` (0x006BD4D0) refreshes the interface's copy of every combatant
/// creature it updates ([`crate::game::creature_update::client_update`]), and one it never updated shows 0.
pub(super) fn tracked(world: &World, s: &Survival, o: u32) -> bool {
    let Some(x) = world.creature(o) else { return false };
    let trackable = x.concealment.trackable != 0;
    let level = x.shown_level as i32;
    trackable && (level <= s.detect || (s.darkspawn && x.identity.race == RACE_DARKSPAWN))
}

// The party's tracking: the numbers the party's Survival skill gives, which the leader's newcomer search consults.
/// survival.gda (table 112, DetectLevel and Range by the party's best Survival rank, the row) and ranges.gda (table
/// 134) row 16, SurvivalMaxRng's PrimaryRange (0x45BD822C): the tables `0x00631F30` reads.
const TABLE_SURVIVAL: i32 = 112;
const TABLE_RANGES: i32 = 134;
const SURVIVAL_MAX_RANGE_ROW: i32 = 16;
/// Sense Darkspawn (`ABILITY_SKILL_SENSE_DARKSPAWN`).
const SENSE_DARKSPAWN: i32 = 4050;
/// `RACE_DARKSPAWN`.
const RACE_DARKSPAWN: i32 = 7;

/// The party's tracking (party +0x414..0x430, as `0x00631F30` stores it: DAOLib dev/COMBAT.md, "Who is tracked", "The
/// Survival table" and "When 0x00631F30 runs", 00b2d6e). It is stored, not derived: it is worked out again only
/// where the exe works it out, by [`refresh_survival`] at the party's add and remove (0x006377AD, 0x00637990), at the
/// death and revive of a creature that `IsInParty` (the health handler, 0x006BC533 and 0x006BC5C5), and at
/// `AddAbility` and `RemoveAbility` (0x0071EB7F, 0x0071F002). No other call exists in .text: not a level-up's, so the
/// level it holds (+0x428) is the one of that moment, and not an area change's nor the load's party placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Survival {
    /// The best Survival rank (party +0x414), 0 to 4.
    pub rank: i32,
    /// The Level a Trackable creature tracked has at most (+0x428: the best level plus survival.gda's `DetectLevel`);
    /// -1 with no Survival.
    pub detect: i32,
    /// The leader's perception range in metres (+0x42C: `Range` * PrimaryRange / 100 in double, stored as a float); 0
    /// for none.
    pub range: f32,
    /// Sense Darkspawn (flag 0x20, kept by the packing's `and 0xE0`), and Survival 4's flag 0x10 (APPEAR every update):
    /// survival.gda's `Stealth` column. 0x00631F30 packs the five u8 columns into +0x430 (0x006321F4-0x00632226):
    /// Stealth 0x10, Level 0x08, SubType 0x04, Race 0x02, Hostility 0x01 (the hashes 0x7D392386, 0xA891EF11,
    /// 0x59CC31ED, 0x79E65274, 0x0E855E11).
    pub darkspawn: bool,
    pub appear_every_update: bool,
}

impl Default for Survival {
    /// A new party (the constructor's zeros): no rank, nothing tracked.
    fn default() -> Self {
        Self {
            rank: 0,
            detect: -1,
            range: 0.0,
            darkspawn: false,
            appear_every_update: false,
        }
    }
}

/// `0x00631F30`: the party's tracking worked out again from its active members and stored ([`Tracking::survival`]). The
/// best rank is the highest of abilities 100051 to 100054 among the living members it keeps, the best level a maximum
/// of their property 15 (`Attributes[15]`, truncated: 0x00632008-0x0063203E); the row of survival.gda is that rank, and
/// row 1 with no rank where a member has Sense Darkspawn (0x00632128-0x00632141). Thresholds and range are the tables',
/// read at each call (0x006320F2..0x006321B3: `bestLevel + DetectLevel`, 0x006321E2; `Range * PrimaryRange / 100` on
/// the x87 stack, stored as a float, 0x0063222C..0x00632236); PrimaryRange is 0.0 where the cell is absent (the local's
/// `FLDZ`, 0x006320E1), and where the row is absent (locals the exe leaves unset; the game ships every row) nothing is
/// tracked.
pub fn refresh_survival(world: &mut World, data: &dyn Data) {
    let (mut rank, mut max_level, mut darkspawn) = (0, 0, false);
    for m in membership::members(world) {
        if world.creature_dead(m) {
            continue;
        }
        let Some(o) = world.abilities(m) else { continue };
        if let Some(r) = (1..=4).rev().find(|r| o.holds(SURVIVAL_ABILITY + r)) {
            rank = rank.max(r);
        }
        max_level = max_level.max(world.property(m, combat::LEVEL_PROPERTY, crate::world::properties::TOTAL) as i32);
        darkspawn |= o.holds(SENSE_DARKSPAWN);
    }
    // Without a rank the tracked set is emptied (0x00632097 on: `std::set::clear` of party +0x418).
    if rank < 1 {
        world.tracking_mut().tracked.clear();
    }
    let row = rank.max(i32::from(darkspawn));
    let cells = (row > 0)
        .then(|| {
            Some((
                data.m2da_int(TABLE_SURVIVAL, "Range", row, "")?,
                data.m2da_int(TABLE_SURVIVAL, "DetectLevel", row, "")?,
                data.m2da_int(TABLE_SURVIVAL, "Stealth", row, "").unwrap_or(0) != 0,
            ))
        })
        .flatten();
    let primary = data
        .m2da_float(TABLE_RANGES, "PrimaryRange", SURVIVAL_MAX_RANGE_ROW, "")
        .unwrap_or(0.0);
    world.tracking_mut().survival = Survival {
        rank,
        detect: match cells {
            Some((_, detect, _)) if rank > 0 => detect.saturating_add(max_level),
            _ => -1,
        },
        range: cells.map_or(0.0, |(percent, ..)| {
            (f64::from(percent) * f64::from(primary) / PERCENT) as f32
        }),
        darkspawn,
        appear_every_update: rank > 0 && cells.is_some_and(|(.., stealth)| stealth),
    };
}

/// What survival.gda's `Range` is a percentage of: the double 100.0 at 0x00AED110 the product is divided by
/// (0x00632230).
const PERCENT: f64 = 100.0;

/// The party's tracking as the world keeps it (`CCParty` +0x414..+0x430): what [`refresh_survival`] last stored and the
/// creatures tracked that the leader does not perceive. One resource of the Bevy world under [`World`], the tracking's
/// concern of what `WorldState` held (#532, the objects' plan, section 3). The rules reach it through
/// [`World::tracking`] and [`World::tracking_mut`], a host through `Res<Tracking>`; a new party starts its tracking and
/// its tracked creatures afresh (`CreateParty` 0x0069D200), a world moved in or a module unloaded brings its own.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::resource::Resource)]
pub struct Tracking {
    /// The party's tracking as `0x00631F30` last stored it (party +0x414..0x430).
    pub survival: Survival,
    /// The creatures the party's tracking holds that its leader does not perceive (the set at party +0x418, which
    /// `0x006B8540` clears and fills, and `0x00631F30` clears without Survival).
    pub tracked: Vec<u32>,
}

impl World {
    /// The party's tracking ([`Tracking`]).
    pub fn tracking(&self) -> &Tracking {
        self.ecs().resource::<Tracking>()
    }

    /// [`World::tracking`], to change it.
    pub fn tracking_mut(&mut self) -> &mut Tracking {
        self.ecs_mut().resource_mut::<Tracking>().into_inner()
    }
}
