//! A creature's two sound emitters, as `CCCreature::UpdateSoundEmitters` (0x006AA4D0) places them each update (DAOLib
//! dev/AUDIO.md, Q8 "The emitters"): the body's (+0x870) and the main-hand weapon's (+0x8D0), and the reverb preset of
//! its place that a creature not controlled gives both every 0.3 to 0.5 s. The function's rules in the creature's turn
//! (the cell's sound byte, the vegetation's rustle, the countdown's draw and the preset asked) are
//! [`crate::movement_sound_state`]'s.

/// Half-height fallback (metres) when a creature has no height record (`0x006B4070`).
pub const EMITTER_LIFT_NO_RECORD: f32 = 0.9;
/// Fraction of a creature's height at which its body audio emitter sits (`0x006B4070`).
pub const EMITTER_LIFT_OF_HEIGHT: f32 = 0.5;

use paragon_math::math::Vec3;

/// The reverb countdown's draw: `rand() % 100` (`MOV ECX, 0x64` before the `IDIV` at 0x006AA709).
const REVERB_DRAWS: u32 = 100;
/// The widened float 0.002 at 0x00B0FC00 (0x3F60624DE0000000), `FMUL` at 0x006AA71D.
const REVERB_STEP_SECS: f64 = 0.002_f32 as f64;
/// The widened float 0.3 at 0x00B0FBF8 (0x3FD3333340000000), `FADD` at 0x006AA723.
const REVERB_BASE_SECS: f64 = 0.3_f32 as f64;

/// The body emitter's place (+0x8A0, 0x006AA628..0x006AA65B): the creature's place raised by its `GetHeight(0)`
/// (`CCCreature::GetHeight` 0x006A1A30, slot 0x1B0, [`crate::world::objects::get_height`]) times the double 0.5 at
/// 0x00AE70F8 (`FMUL` at 0x006AA61E), or by the float 0.9 at 0x00AF91D0 (`FLD` at 0x006AA604) where the creature has no
/// appearance object (+0x7B0 null, `height` none): the two constants a cut's actor lifts its emitter by
/// ([`EMITTER_LIFT_OF_HEIGHT`], [`EMITTER_LIFT_NO_RECORD`]). `InitMembers` (0x006B4070) makes the appearance with the
/// creature, so only a failed allocation reaches the 0.9. Halving is exact, so the rise is the same in the FPU's
/// precision as in a float.
pub fn body_emitter_at(position: Vec3, height: Option<f32>) -> Vec3 {
    let rise = height.map_or(EMITTER_LIFT_NO_RECORD, |h| h * EMITTER_LIFT_OF_HEIGHT);
    Vec3::new(position.x, position.y, position.z + rise)
}

/// The weapon emitter's place (+0x900, 0x006AA65F..0x006AA6D4): the body emitter's, unless the creature's model wields
/// (`AnimBase` flag 2 at +0x10, 0x006AA686) and holds a model in slot 3, the main hand (`AnimBaseWield::GetWeapon(3)`
/// 0x00A66B40, PUSH 0x3 at 0x006AA68C), whose world place it then is (its slot 0x34, divided through by w,
/// `Math::Vector4f::NormalizedW` 0x00452EF0).
pub fn weapon_emitter_at(body: Vec3, main_hand: Option<Vec3>) -> Vec3 {
    main_hand.unwrap_or(body)
}

/// The clip events whose sounds `CCCreature::PlayAnimationEventSound` (0x006B6290) plays on the weapon's emitter: its
/// second switch on `id - 1` sends 0, 2 to 6, 8, 9, 0x12 and 0x14 to +0x8D0 (0x006B64BE, 0x006B64DC): the impact, the
/// equips and unequips, the cast, the projectile's load and fire, the swish and the weapon blocked. Every other id that
/// plays is the body's (+0x870, 0x006B66E0, 0x006B66FB), as are the footsteps' and the foley's slots.
const WEAPON_EMITTER_EVENTS: [u32; 10] = [1, 3, 4, 5, 6, 7, 9, 10, 19, 21];

/// Whether a clip event's sound plays on the weapon's emitter ([`WEAPON_EMITTER_EVENTS`]), else on the body's.
pub fn plays_on_weapon_emitter(event: u32) -> bool {
    WEAPON_EMITTER_EVENTS.contains(&event)
}

/// The clip events whose text is itself the sound's event path (20 Playsound and 28, the first switch's shared case at
/// 0x006B6786): played on the body's emitter (+0x870, 0x006B67A9) where the text is not empty (0x006B6793), no table
/// read.
const OWN_PATH_EVENTS: [u32; 2] = [20, 28];

/// How `CCCreature::PlayAnimationEventSound` (0x006B6290) has `SoundManager::PlayOnEmitter` (0x005BC940) start a clip
/// event's sound: the flags of the parameter block it hands it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmitterStart {
    /// Flag 4 (`TEST AL, 0x4` at 0x005BCA1C): `SoundEventInstance::Start`'s second argument, the cutscene scale.
    pub cutscene_scale: bool,
    /// Flag 8 (0x005BCA21) with the block's +0xD at 0: the instance's occludable byte (+0xBD) cleared after its
    /// resolve.
    pub occlusion_refused: bool,
}

/// The block [`EmitterStart`] a clip event's sound is started with. An event whose text is its path
/// ([`OWN_PATH_EVENTS`]) has flag 4 alone (0x006B67B5, 0x006B67BD: +0 = 4, +0xC = 1), whoever the creature. Any other
/// event's paths, from the sound tables, have flags 4 and 8 with +0xD at 0 for the controlled creature (`IsControlled`
/// 0x006A7D30, at 0x006B64B0 and 0x006B66D2: +0 = 0xC, +0xC = 1, +0xD = 0), and no block at all for any other
/// (0x006B64DC, 0x006B66FB push a null): no cutscene scale, and the occludable byte the constructor set (0x005BA2ED)
/// and the resolve left.
pub fn emitter_start(event: u32, controlled: bool) -> EmitterStart {
    if OWN_PATH_EVENTS.contains(&event) {
        return EmitterStart {
            cutscene_scale: true,
            occlusion_refused: false,
        };
    }
    EmitterStart {
        cutscene_scale: controlled,
        occlusion_refused: controlled,
    }
}

/// The countdown to the emitters' next reverb preset (+0xA04, 0 from `InitMembers` 0x006B4070, so the first update
/// gives one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EmitterReverbCountdown(pub f32);

impl EmitterReverbCountdown {
    /// One update of `elapsed` seconds (0x006AA6D8..0x006AA735). The countdown loses `elapsed`; once it is below 0 it
    /// is drawn again from the C runtime's `rand() % 100` (`draw`, asked only then, of every creature: the CRT stream,
    /// [`paragon_math::random::Randoms::crt_rand`]) as `0.3 + 0.002 * n`, and the answer is true: the emitters are to take the
    /// preset of the creature's place, where it has an area and is not the controlled creature
    /// ([`emitters_take_reverb`]). 0 is not below 0 (`FCOMPP`, `TEST AH, 0x41` at 0x006AA6F5).
    pub fn update(&mut self, elapsed: f32, draw: impl FnOnce() -> u32) -> bool {
        self.0 -= elapsed;
        // 0x006AA6F5: TEST AH,0x41 also returns on an unordered comparison.
        if self.0.is_nan() || self.0 >= 0.0 {
            return false;
        }
        self.0 = (f64::from(draw() % REVERB_DRAWS) * REVERB_STEP_SECS + REVERB_BASE_SECS) as f32;
        true
    }
}

/// Whether a creature's emitters take the reverb preset of its place when the countdown runs out: where it has an area
/// (`GetArea`, slot 0xA0, 0x006AA733) and is not the controlled creature (0x006AA74C). Both emitters then take the
/// area's `GetReverbPresetAtPoint` (0x0067DCB0) at the body's place (`SoundEmitter::SetReverbPresetName` 0x005B76B0 on
/// +0x870 and +0x8D0), which hands it to every instance each holds (`SoundEventInstance::SetReverbPresetName`
/// 0x005B69A0). An instance attached later is not given it (`SoundEmitter::AttachInstance` 0x005B9520 copies the place,
/// not the name).
pub fn emitters_take_reverb(has_area: bool, controlled: bool) -> bool {
    has_area && !controlled
}

#[cfg(test)]
mod tests {
    use super::*;

    // 0x006AA610..0x006AA632: z + GetHeight(0) * 0.5; 0x006AA604: 0.9 where the appearance is null.
    #[test]
    fn the_body_emitter_rises_by_half_the_creatures_height() {
        let at = Vec3::new(10.0, 20.0, 1.0);
        assert_eq!(body_emitter_at(at, Some(1.8)), Vec3::new(10.0, 20.0, 1.9));
        assert_eq!(body_emitter_at(at, Some(4.0)), Vec3::new(10.0, 20.0, 3.0));
        assert_eq!(body_emitter_at(at, None), Vec3::new(10.0, 20.0, 1.9));
    }

    // 0x006AA604: the float 0.9 at 0x00AF91D0 is the rise where the appearance object (+0x7B0) is null; x and y are
    // kept.
    #[test]
    fn a_creature_with_no_appearance_raises_its_body_emitter_by_the_fixed_lift() {
        let at = Vec3::new(-3.0, 7.0, 2.0);
        assert_eq!(
            body_emitter_at(at, None),
            Vec3::new(-3.0, 7.0, 2.0 + EMITTER_LIFT_NO_RECORD)
        );
        assert_eq!(
            body_emitter_at(at, Some(0.0)),
            at,
            "a height of 0 raises nothing: the 0.9 is only for no appearance"
        );
    }

    // 0x006AA684..0x006AA6AC: the main hand's place where the model holds one, else the body emitter's (already
    // raised).
    #[test]
    fn the_weapon_emitter_is_the_main_hands_place_else_the_bodys() {
        let body = body_emitter_at(Vec3::new(1.0, 2.0, 0.0), Some(2.0));
        let hand = Vec3::new(1.5, 2.5, 1.2);
        assert_eq!(weapon_emitter_at(body, Some(hand)), hand);
        assert_eq!(weapon_emitter_at(body, None), Vec3::new(1.0, 2.0, 1.0));
    }

    // 0x006B6290's second switch: the weapon's sounds on +0x8D0, the bodyfall, the clip's own sound and the movement
    // sounds on +0x870.
    #[test]
    fn the_weapons_sounds_play_on_its_emitter_and_the_rest_on_the_bodys() {
        for id in [1, 3, 4, 5, 6, 7, 9, 10, 19, 21] {
            assert!(plays_on_weapon_emitter(id), "{id}");
        }
        for id in [14, 17, 18, 20, 28] {
            assert!(!plays_on_weapon_emitter(id), "{id}");
        }
    }

    // 0x006B6786..0x006B67C9: events 20 and 28 play their text on the body's emitter with the block {4, +0xC = 1}: the
    // cutscene scale, and no flag 8, whoever the creature.
    #[test]
    fn a_clips_own_path_starts_with_the_cutscene_scale_whoever_the_creature() {
        for id in OWN_PATH_EVENTS {
            assert!(!plays_on_weapon_emitter(id), "{id}");
            for controlled in [false, true] {
                assert_eq!(
                    emitter_start(id, controlled),
                    EmitterStart {
                        cutscene_scale: true,
                        occlusion_refused: false
                    },
                    "{id} {controlled}"
                );
            }
        }
    }

    // 0x006B64AE..0x006B64DC and 0x006B66D0..0x006B66FB: a table's sound takes the block {0xC, +0xC = 1, +0xD = 0} for
    // the controlled creature (IsControlled 0x006A7D30) and a null block for any other: no cutscene scale, and the
    // occludable byte left as made. Neither block changes the 3-D mode (PlayOnEmitter 0x005BC940 reads only the flags
    // 1, 2, 4, 8 and 0x10), so the controlled creature's sounds are 3-D as well.
    #[test]
    fn a_tables_sound_takes_the_controlled_block_only_for_the_controlled_creature() {
        for id in [1, 3, 4, 5, 6, 7, 9, 10, 18, 19] {
            assert_eq!(
                emitter_start(id, true),
                EmitterStart {
                    cutscene_scale: true,
                    occlusion_refused: true
                },
                "{id}"
            );
            assert_eq!(
                emitter_start(id, false),
                EmitterStart {
                    cutscene_scale: false,
                    occlusion_refused: false
                },
                "{id}"
            );
        }
    }

    // 0x006AA6D8..0x006AA729: the first update runs out the 0 of InitMembers; the draw sets 0.3 + 0.002 * (rand % 100),
    // and nothing is drawn until it runs out again.
    #[test]
    fn the_reverb_countdown_draws_only_when_it_runs_out() {
        let mut c = EmitterReverbCountdown::default();
        assert!(c.update(0.016, || 150));
        assert!((c.0 - 0.4).abs() < 1e-6, "{}", c.0);
        let mut drawn = false;
        assert!(!c.update(0.3, || {
            drawn = true;
            0
        }));
        assert!(!drawn);
        assert!(c.update(0.2, || 99));
        assert!((c.0 - 0.498).abs() < 1e-6, "{}", c.0);
    }

    // InitMembers 0x006B4070 leaves +0xA04 at 0: the first update with any time passed runs it out and draws.
    #[test]
    fn the_first_update_runs_out_the_countdown_init_members_leaves() {
        let mut c = EmitterReverbCountdown::default();
        assert_eq!(c.0, 0.0);
        assert!(c.update(0.001, || 0));
        assert!((f64::from(c.0) - REVERB_BASE_SECS).abs() < 1e-6);
        // With no time passed the 0 is not below 0, so nothing is drawn yet.
        let mut still = EmitterReverbCountdown::default();
        assert!(!still.update(0.0, || panic!("not drawn")));
    }

    // 0x006AA6FE..0x006AA729: rand() % 100 (0x006AA709) times 0.002 (0x00B0FC00) plus 0.3 (0x00B0FBF8): 0.3 to 0.498 s.
    #[test]
    fn the_countdown_is_drawn_from_rand_mod_100() {
        let drawn = |n: u32| {
            let mut c = EmitterReverbCountdown(-1.0);
            assert!(c.update(0.0, || n));
            f64::from(c.0)
        };
        let secs = |n: u32| f64::from(n % REVERB_DRAWS) * REVERB_STEP_SECS + REVERB_BASE_SECS;
        for n in [0, 1, 50, 99, 100, 199, 0x7FFF] {
            assert!((drawn(n) - secs(n)).abs() < 1e-6, "{n}");
        }
        assert!((drawn(100) - 0.3).abs() < 1e-6, "100 wraps to 0");
        assert!((drawn(99) - 0.498).abs() < 1e-6);
    }

    // 0x006AA6F5: 0 is not below 0, so a countdown at exactly 0 waits for the next update.
    #[test]
    fn a_countdown_at_nought_is_not_run_out() {
        let mut c = EmitterReverbCountdown(0.5);
        assert!(!c.update(0.5, || 0));
        assert!(c.update(0.001, || 0));
        assert!((c.0 - 0.3).abs() < 1e-6);
    }

    // 0x006AA733 and 0x006AA74C: no area, or the controlled creature, takes no preset.
    #[test]
    fn only_a_creature_in_an_area_and_not_controlled_takes_the_preset() {
        assert!(emitters_take_reverb(true, false));
        assert!(!emitters_take_reverb(true, true));
        assert!(!emitters_take_reverb(false, false));
    }
}
