//! A creature's selection ring: which row of the effects table it has, and when it is placed again or taken away
//! (DAOLib dev/EFFECTS.md, "Which ring, and when it is placed and removed"). The host places the effect; these are the rules
//! that choose it.

/// The row of a party member (`SR_PTY`) and of the one controlled (`SR_PTYt`), 0x006AAC50.
pub const PARTY: i64 = 30005;
pub const CONTROLLED: i64 = 30006;
/// A creature that is neither in the party nor hostile, while it is in combat ("Neutral Creature").
pub const NEUTRAL: i64 = 30002;
/// A hostile creature, and the one under the cursor.
pub const ENEMY: i64 = 30011;
pub const ENEMY_TARGETED: i64 = 30012;
/// Both enemy rows' step when the controlled creature has [`ABILITY`] (`-(uint)bVar1 & 0xE`): 30025 and 30026 are the
/// BackStab rings, `SR_EMY_BS` and `SR_EMYt_BS` (DAOLib EFFECTS.md, lib-agent-3's reading).
pub const ABILITY_STEP: i64 = 14;
/// The ability whose holder, controlled, shows the BackStab rings: ability 21, `COMBAT_MOVEMENT` (`HasAbility(0x15, 0)` at
/// 0x006AAD5F).
pub const ABILITY: i32 = 0x15;

/// What `CCCreature::UpdateSelectionRing` (0x006AAC50) reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct RingInputs {
    /// The current game mode's slot 0x40 answers yes (0x006AAC5B..0x006AAC75).
    pub mode_shows: bool,
    /// The creature's slot 0x1D0 answers 1 (dead).
    pub dead: bool,
    /// The holder's slot 0x6C answers yes and the byte +0x421 is clear: `Object::is_active`.
    pub active: bool,
    /// In the active party (+0x4F8), and the one controlled (`IsControlled` 0x006316D0).
    pub party: bool,
    pub controlled: bool,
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

/// `GameModeExplore` slot 0x40 (vfunction17 0x0070B540): the mode lets the rings show where it is combat (its mode id +0x5C is 1),
/// the explore camera is in the tactical view (`CameraControllerExplore` slot 0x3C), or numbered input 0x3A
/// (`RadialPartySelectMode`) is held (`Input::IsDown`, 0x0070B573; true at 0x0070B57A).
pub fn explore_mode_shows_rings(combat: bool, tactical_view: bool, radial_party_select_held: bool) -> bool {
    combat || tactical_view || radial_party_select_held
}

/// `UpdateSelectionRing`'s choice: the row, none for 0. The mode's gate comes first, then death and deactivation, then the
/// party, whose rows need nothing else.
pub fn update_selection_ring(i: RingInputs) -> Option<i64> {
    if !i.mode_shows || i.dead || !i.active {
        return None;
    }
    if i.party {
        return Some(if i.controlled { CONTROLLED } else { PARTY });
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

/// The row held already, and not forced: nothing is done. Else the old ring is removed and a row other than 0 is placed.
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

/// `CCCreature::SetActive` (0x006B5D90, the call at 0x006B5E67): activated with the mode's gate true it places the held row
/// again (force 1); deactivated, or with the gate false, it sets row 0 (no force).
pub fn set_active(held: Option<i64>, activated: bool, mode_shows: bool) -> Placement {
    if activated && mode_shows {
        set_selection_vfx(held, held, true)
    } else {
        set_selection_vfx(held, None, false)
    }
}

/// `CCCreature::SetLocation` (0x006B6BC0, 0x006B6DE3): after a move it places the held row again (force 1).
pub fn set_location(held: Option<i64>) -> Placement {
    set_selection_vfx(held, held, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn seen(hostile: bool) -> RingInputs {
        RingInputs {
            mode_shows: true,
            active: true,
            seen: true,
            interactive: true,
            hostile,
            ..RingInputs::default()
        }
    }

    /// CCCreature::UpdateSelectionRing 0x006AAC50: a party member's row needs nothing but the mode, life and activity; the
    /// controlled one's is 30006.
    #[test]
    fn update_selection_ring_party_rows() {
        let party = RingInputs {
            party: true,
            mode_shows: true,
            active: true,
            ..RingInputs::default()
        };
        assert_eq!(update_selection_ring(party), Some(30005));
        let controlled = RingInputs {
            controlled: true,
            ..party
        };
        assert_eq!(update_selection_ring(controlled), Some(30006));
    }

    /// 0x006AAC50: hostiles take 30011, 30012 under the cursor, each 14 more with the controlled creature's ability 0x15;
    /// a creature outside the party needs +0xB80 and +0x42C both.
    #[test]
    fn update_selection_ring_hostile_rows() {
        assert_eq!(update_selection_ring(seen(true)), Some(30011));
        let hovered = RingInputs {
            targeted: true,
            ..seen(true)
        };
        assert_eq!(update_selection_ring(hovered), Some(30012));
        let able = RingInputs {
            controlled_has_ability: true,
            ..seen(true)
        };
        assert_eq!(update_selection_ring(able), Some(30025));
        assert_eq!(
            update_selection_ring(RingInputs { targeted: true, ..able }),
            Some(30026)
        );
        assert_eq!(
            update_selection_ring(RingInputs {
                seen: false,
                ..seen(true)
            }),
            None
        );
        assert_eq!(
            update_selection_ring(RingInputs {
                interactive: false,
                ..seen(true)
            }),
            None
        );
    }

    /// 0x006AAC50: a creature that is not hostile takes 30002 only while in combat, whatever the cursor and the ability.
    #[test]
    fn update_selection_ring_neutral_row_only_in_combat() {
        assert_eq!(update_selection_ring(seen(false)), None);
        let fighting = RingInputs {
            in_combat: true,
            targeted: true,
            controlled_has_ability: true,
            ..seen(false)
        };
        assert_eq!(update_selection_ring(fighting), Some(30002));
    }

    /// 0x006AAC50: none with the mode's slot 0x40 false, dead, or inactive (the holder's slot 0x6C false or +0x421 set), the
    /// party's rows included.
    #[test]
    fn update_selection_ring_none_when_gated() {
        let party = RingInputs {
            party: true,
            ..seen(false)
        };
        assert_eq!(update_selection_ring(party), Some(30005));
        assert_eq!(
            update_selection_ring(RingInputs {
                mode_shows: false,
                ..party
            }),
            None
        );
        assert_eq!(update_selection_ring(RingInputs { dead: true, ..party }), None);
        assert_eq!(update_selection_ring(RingInputs { active: false, ..party }), None);
        assert_eq!(
            update_selection_ring(RingInputs {
                mode_shows: false,
                ..seen(true)
            }),
            None
        );
    }

    /// CCCreature::SetSelectionVfx 0x006A5F90: the row held and no force does nothing; otherwise the old ring is removed and a
    /// row other than 0 is placed; the row is kept either way.
    #[test]
    fn set_selection_vfx_replaces_the_ring() {
        let same = set_selection_vfx(Some(30005), Some(30005), false);
        assert_eq!((same.remove, same.place, same.held), (false, None, Some(30005)));
        let forced = set_selection_vfx(Some(30005), Some(30005), true);
        assert_eq!((forced.remove, forced.place), (true, Some(30005)));
        let changed = set_selection_vfx(Some(30005), Some(30006), false);
        assert_eq!(
            (changed.remove, changed.place, changed.held),
            (true, Some(30006), Some(30006))
        );
        let first = set_selection_vfx(None, Some(30011), false);
        assert_eq!((first.remove, first.place), (false, Some(30011)));
        let gone = set_selection_vfx(Some(30011), None, false);
        assert_eq!((gone.remove, gone.place, gone.held), (true, None, None));
    }

    /// CCCreature::SetActive 0x006B5D90 (0x006B5E67): activated with the gate true places the held row again; deactivated or with
    /// the gate false takes the ring away.
    #[test]
    fn set_active_places_again_or_removes() {
        let again = set_active(Some(30005), true, true);
        assert_eq!((again.remove, again.place), (true, Some(30005)));
        let off = set_active(Some(30005), false, true);
        assert_eq!((off.remove, off.place, off.held), (true, None, None));
        let shut = set_active(Some(30005), true, false);
        assert_eq!((shut.remove, shut.place, shut.held), (true, None, None));
    }

    /// CCCreature::SetLocation 0x006B6BC0 (0x006B6DE3): a move places the held row again.
    #[test]
    fn set_location_places_the_held_row_again() {
        let p = set_location(Some(30012));
        assert_eq!((p.remove, p.place), (true, Some(30012)));
        assert_eq!(set_location(None).place, None);
    }

    /// CCCreature::SetLocation 0x006B6BC0 (0x006B6DE3): the script's SetLocation reaches it for a move to another area (0x0065B41F),
    /// and the world files the creature for the host to place its ring again; a move within its area is its position alone.
    #[test]
    fn creature_set_location_files_the_creature_for_its_ring() {
        use crate::scripting::commands::names::{GET_LOCATION, SET_LOCATION};
        use crate::scripting::value::Value;
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let elsewhere = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let c = creature(&mut w, elsewhere, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(w.located.is_empty());
        let here = call(&mut w, a, GET_LOCATION, &[Value::Object(a)]).remove(0);
        call(&mut w, b, SET_LOCATION, &[Value::Object(b), here.clone()]);
        assert!(w.located.is_empty(), "within the area");
        call(&mut w, c, SET_LOCATION, &[Value::Object(c), here]);
        assert_eq!(w.located, [c]);
    }

    /// CCCreature::SetCursorTargeted 0x006AAE00: setting the flag (+0xA10, 0x006AAE04) picks the targeted enemy row, clearing it
    /// the plain one.
    #[test]
    fn set_cursor_targeted_picks_the_enemy_row() {
        let on = RingInputs {
            targeted: true,
            ..seen(true)
        };
        assert_eq!(update_selection_ring(on), Some(ENEMY_TARGETED));
        let off = RingInputs { targeted: false, ..on };
        assert_eq!(update_selection_ring(off), Some(ENEMY));
    }

    /// 0x006AAE00: with the controlled creature holding [`ABILITY`] the flag picks between the BackStab rows.
    #[test]
    fn set_cursor_targeted_picks_the_backstab_row() {
        let able = RingInputs {
            controlled_has_ability: true,
            ..seen(true)
        };
        assert_eq!(
            update_selection_ring(RingInputs { targeted: true, ..able }),
            Some(ENEMY_TARGETED + ABILITY_STEP)
        );
        assert_eq!(update_selection_ring(able), Some(ENEMY + ABILITY_STEP));
    }

    /// 0x006AAE00 (0x006AAE0A, 0x006AAE12): the ring is chosen again with force 0: a new row replaces the held ring, the same
    /// row does nothing.
    #[test]
    fn set_cursor_targeted_reselects_without_force() {
        let on = RingInputs {
            targeted: true,
            ..seen(true)
        };
        let p = set_selection_vfx(Some(ENEMY), update_selection_ring(on), false);
        assert_eq!(
            (p.remove, p.place, p.held),
            (true, Some(ENEMY_TARGETED), Some(ENEMY_TARGETED))
        );
        let back = set_selection_vfx(
            p.held,
            update_selection_ring(RingInputs { targeted: false, ..on }),
            false,
        );
        assert_eq!((back.remove, back.place, back.held), (true, Some(ENEMY), Some(ENEMY)));
        let again = set_selection_vfx(p.held, update_selection_ring(on), false);
        assert_eq!(
            (again.remove, again.place, again.held),
            (false, None, Some(ENEMY_TARGETED))
        );
    }

    /// 0x006AAE00: the flag changes no party or neutral row.
    #[test]
    fn set_cursor_targeted_leaves_party_and_neutral_rows() {
        for targeted in [false, true] {
            let party = RingInputs {
                party: true,
                targeted,
                ..seen(true)
            };
            assert_eq!(update_selection_ring(party), Some(PARTY));
            assert_eq!(
                update_selection_ring(RingInputs {
                    controlled: true,
                    ..party
                }),
                Some(CONTROLLED)
            );
            let neutral = RingInputs {
                in_combat: true,
                targeted,
                ..seen(false)
            };
            assert_eq!(update_selection_ring(neutral), Some(NEUTRAL));
        }
    }

    /// 0x006AAE00: a targeted creature gets no ring where the mode, death or deactivation takes it away.
    #[test]
    fn set_cursor_targeted_does_not_pass_the_gates() {
        let on = RingInputs {
            targeted: true,
            ..seen(true)
        };
        assert_eq!(
            update_selection_ring(RingInputs {
                mode_shows: false,
                ..on
            }),
            None
        );
        assert_eq!(update_selection_ring(RingInputs { dead: true, ..on }), None);
        assert_eq!(update_selection_ring(RingInputs { active: false, ..on }), None);
    }

    /// GameModeExplore::vfunction17 0x0070B540: with the mode's +0x5C equal to 1 the JZ at 0x0070B545 goes straight to
    /// the true return (0x0070B580), whatever the camera's view or input 0x3A.
    #[test]
    fn game_mode_explore_slot_0x40_shows_the_rings_in_combat() {
        for tactical in [false, true] {
            for held in [false, true] {
                assert!(explore_mode_shows_rings(true, tactical, held));
            }
        }
    }

    /// GameModeExplore::vfunction17 0x0070B540: outside combat, the camera controller's slot 0x3C (the tactical view)
    /// answering true jumps to the true return at 0x0070B55E, whatever input 0x3A.
    #[test]
    fn game_mode_explore_slot_0x40_shows_the_rings_in_the_tactical_view() {
        assert!(explore_mode_shows_rings(false, true, false));
        assert!(explore_mode_shows_rings(false, true, true));
    }

    /// GameModeExplore::vfunction17 0x0070B540: outside combat and the tactical view, numbered input 0x3A
    /// (`RadialPartySelectMode`) held (`Input::IsDown` at 0x0070B573, true at 0x0070B57A) shows the rings.
    #[test]
    fn game_mode_explore_slot_0x40_shows_the_rings_while_input_0x3a_is_held() {
        assert!(
            explore_mode_shows_rings(false, false, true),
            "0x0070B573: input 0x3A held"
        );
    }

    /// GameModeExplore::vfunction17 0x0070B540: outside combat, outside the tactical view and with input 0x3A up, it
    /// answers false (0x0070B57C).
    #[test]
    fn game_mode_explore_slot_0x40_hides_the_rings_otherwise() {
        assert!(!explore_mode_shows_rings(false, false, false));
    }
}
