//! A creature's selection ring: which row of the effects table it has, and when it is placed again or taken away
//! (DAOLib dev/EFFECTS.md, "Which ring, and when it is placed and removed"). The host places the effect; these are the
//! rules that choose it.

/// The row of a party member (`SR_PTY`) and of a selected one (`SR_PTYt`): `(selected != 0) + 0x7535` at 0x006AAD10.
pub const PARTY: i64 = 30005;
pub const SELECTED: i64 = 30006;
/// A creature that is neither in the party nor hostile, while it is in combat ("Neutral Creature").
pub const NEUTRAL: i64 = 30002;
/// A hostile creature, and the one under the cursor.
pub const ENEMY: i64 = 30011;
pub const ENEMY_TARGETED: i64 = 30012;
/// Both enemy rows' step when the controlled creature has [`ABILITY`] (`-(uint)bVar1 & 0xE`): 30025 and 30026 are the
/// BackStab rings, `SR_EMY_BS` and `SR_EMYt_BS` (DAOLib EFFECTS.md, lib-agent-3's reading).
pub const ABILITY_STEP: i64 = 14;
/// The ability whose holder, controlled, shows the BackStab rings: ability 21, `COMBAT_MOVEMENT` (`HasAbility(0x15, 0)`
/// at 0x006AAD5F).
pub const ABILITY: i32 = 0x15;

/// What `CCCreature::UpdateSelectionRing` (0x006AAC50) reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct RingInputs {
    /// The current game mode's slot 0x40 answers yes (0x006AAC5B..0x006AAC75).
    pub mode_shows: bool,
    /// The creature's slot 0x1D0 answers 1 (dead).
    pub dead: bool,
    /// The holder's slot 0x6C answers yes and the byte +0x421 is clear: `Activity::is_active`.
    pub active: bool,
    /// In the active party (+0x4F8).
    pub party: bool,
    /// One of the party's selection (`CCParty::IsSelected` 0x006316D0, the call at 0x006AACBA: whether the party's
    /// whole selection list, +0x184, holds the creature's id): every selected member, not only the one controlled,
    /// which is the first of them.
    pub selected: bool,
    /// Seen by the party (+0xB80) and interactive (+0x42C): both are needed for a creature outside the party.
    pub seen: bool,
    pub interactive: bool,
    /// Hostile (+0x4E8), in combat (+0x624), and under the cursor (+0xA10).
    pub hostile: bool,
    pub in_combat: bool,
    pub targeted: bool,
    /// The controlled creature has [`ABILITY`].
    pub controlled_has_ability: bool,
}

/// `GameModeExplore` slot 0x40 (vfunction17 0x0070B540): the mode lets the rings show where it is combat (its mode id
/// +0x5C is 1), the explore camera is in the tactical view (`CameraControllerExplore` slot 0x3C), or numbered input
/// 0x3A (`RadialPartySelectMode`) is held (`Input::IsDown`, 0x0070B573; true at 0x0070B57A).
pub fn explore_mode_shows_rings(combat: bool, tactical_view: bool, radial_party_select_held: bool) -> bool {
    combat || tactical_view || radial_party_select_held
}

/// `UpdateSelectionRing`'s choice: the row, none for 0. The mode's gate comes first, then death and deactivation, then
/// the party, whose rows need nothing else.
pub fn update_selection_ring(i: RingInputs) -> Option<i64> {
    if !i.mode_shows || i.dead || !i.active {
        return None;
    }
    if i.party {
        return Some(if i.selected { SELECTED } else { PARTY });
    }
    if !(i.seen && i.interactive) {
        return None;
    }
    let step = if i.controlled_has_ability { ABILITY_STEP } else { 0 };
    if i.hostile {
        Some(if i.targeted { ENEMY_TARGETED } else { ENEMY } + step)
    } else {
        i.in_combat.then_some(NEUTRAL)
    }
}

/// What `SetSelectionVfx(row, force)` (0x006A5F90) does with the row held (+0xA0C; none is 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The ring held is removed (destroyed, not hidden).
    pub remove: bool,
    /// The row placed anew on the creature.
    pub place: Option<i64>,
    /// The row held afterwards.
    pub held: Option<i64>,
}

/// The row held already, and not forced: nothing is done. Else the old ring is removed and a row other than 0 is
/// placed.
pub fn set_selection_vfx(held: Option<i64>, row: Option<i64>, force: bool) -> Placement {
    if held == row && !force {
        return Placement {
            remove: false,
            place: None,
            held,
        };
    }
    Placement {
        remove: held.is_some(),
        place: row,
        held: row,
    }
}

/// `CCCreature::SetActive` (0x006B5D90, the call at 0x006B5E67): activated with the mode's gate true it places the held
/// row again (force 1); deactivated, or with the gate false, it sets row 0 (no force).
pub fn set_active(held: Option<i64>, activated: bool, mode_shows: bool) -> Placement {
    if activated && mode_shows {
        set_selection_vfx(held, held, true)
    } else {
        set_selection_vfx(held, None, false)
    }
}

/// Part of `CCCreature::SetLocation` (0x006B6BC0), its `SetSelectionVfx(row, 1)` at 0x006B6DE3: after a move it places the
/// held row again (force 1).
pub fn set_location(held: Option<i64>) -> Placement {
    set_selection_vfx(held, held, true)
}

/// A creature whose location was set (`CCCreature::SetLocation` 0x006B6BC0, which the script's SetLocation,
/// CreateObject and JumpToLocation go through): told on the creature's entity, for the host to place its selection ring
/// again ([`set_location`], 0x006B6DE3). A call, not a change: a walk does not tell it.
#[derive(bevy_ecs::event::EntityEvent, Clone, Copy, Debug)]
pub struct Located {
    pub entity: bevy_ecs::entity::Entity,
}
