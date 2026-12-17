//! A drawn thing's light state: the lights it holds, its share of the sun, and the registers its shader takes.
//!
//! One state a drawn thing (`Renderer::LightState`, 0x220 bytes): one for a whole model whose material class is
//! `character` (a figure, `ObjectBlueprint::Instantiate` 0x00568590), one a mesh node for the rest (0x0057CC30). It
//! holds four groups of lights (dynamic, static, probe, ambient: [`super::choice::LightGroup`]), its share of the
//! figures' sun, the sun it was last given, and the manager's stamps it last saw, by which the manager knows when to
//! choose afresh ([`super::manager`]).
//!
//! When a material asks (`LightState::Fill` 0x0046B260), the state gives its [`Registers`]: each held light's place and
//! reach, and its colour times its flicker, its intensity and its slot's weight, in the slots' order; the ambient
//! lights' colours added to the material's own; the probe; the sun.

use super::LightId;
use super::choice::{FADE_RATE, LightGroup};
use super::node::SceneLight;
use paragon_math::math::Vec3;

/// A drawn thing's light state.
#[derive(Clone, Debug, PartialEq)]
pub struct LightState {
    pub(super) dynamic: LightGroup,
    pub(super) statics: LightGroup,
    pub(super) probe: LightGroup,
    pub(super) ambient: LightGroup,
    /// The share of the figures' sun it is given (+0x200), 1 at the start.
    sun_share: f32,
    /// The sun `LightState::SetSun` (0x0046BB80) last gave it: the way and the colour, in registers 2 and 3.
    pub(super) sun: SunRegister,
    /// The manager's lights and layout stamps it last saw (+0x210, +0x214), 0 from the constructor (0x0046C46E): a new
    /// state's first choice is at once.
    pub(super) seen_lights: u32,
    pub(super) seen_layout: u32,
    /// The frame it was last chosen in (+0x218): a figure's state is chosen at most once a frame.
    pub(super) seen_frame: Option<u32>,
}

impl Default for LightState {
    /// A new state (`LightState` 0x0046C440, `Reset` 0x0046A4E0): no light held, the whole sun, no stamp seen.
    fn default() -> Self {
        Self {
            dynamic: LightGroup::default(),
            statics: LightGroup::default(),
            probe: LightGroup::default(),
            ambient: LightGroup::default(),
            sun_share: 1.0,
            sun: SunRegister::default(),
            seen_lights: 0,
            seen_layout: 0,
            seen_frame: None,
        }
    }
}

/// The sun a state is given: the way it shines and its colour, already times the state's share.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SunRegister {
    pub direction: Vec3,
    pub colour: [f32; 4],
}

/// A held point light as its two registers give it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LitBy {
    /// Its place, and in the position register's w its reach (`ObjectNodePointLight::Reach` 0x0053C870, its radius).
    pub place: Vec3,
    pub reach: f32,
    /// Its colour register: `ObjectNodeLight::Color`'s rgb times flicker x intensity x the slot's weight, alpha as it
    /// is.
    pub colour: [f32; 4],
}

/// What a state gives a material (`LightState::Fill` 0x0046B260). The shader's register of each: the static lights 0
/// and 1, 5 and 6, 7 and 8 (place and colour); the sun 2 and 3; the ambient 4; the dynamic lights 9 and 11, 10 and 12.
/// A register past the held lights is zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registers {
    pub statics: Vec<LitBy>,
    pub dynamic: Vec<LitBy>,
    /// What the ambient lights it holds add to the material's ambient: their colours, whole (a fade does not weigh
    /// them).
    pub ambient: [f32; 3],
    /// The probe it holds, whose irradiance and cube the host binds; none gives zero irradiance and the black cube.
    pub probe: Option<LightId>,
    pub sun: SunRegister,
}

impl LightState {
    /// The lights each group holds, in register order: dynamic, static, probe and ambient.
    pub fn held(&self) -> [&LightGroup; 4] {
        [&self.dynamic, &self.statics, &self.probe, &self.ambient]
    }

    /// The share of the figures' sun it has now.
    pub fn sun_share(&self) -> f32 {
        self.sun_share
    }

    /// `LightState::EaseSun` (0x0046A520): the share moves toward `target` by at most the frame's time times the fade
    /// rate, or is set to it at once.
    pub(super) fn ease_sun(&mut self, target: f32, at_once: bool, dt: f32) {
        if at_once {
            self.sun_share = target;
            return;
        }
        let gap = target - self.sun_share;
        let step = gap.abs().min(dt * FADE_RATE);
        self.sun_share += if gap >= 0.0 { step } else { -step };
    }

    /// `LightState::Fill` (0x0046B260): the registers of the lights it holds, `light` giving each held light's node
    /// (a light gone from the scene gives none, and its slot nothing).
    pub fn registers<'a>(&self, light: impl Fn(LightId) -> Option<&'a SceneLight>) -> Registers {
        let lit = |group: &LightGroup| {
            let slots = group.slots();
            if slots.is_empty() {
                return Vec::new();
            }
            let mut out = Vec::with_capacity(slots.len());
            for slot in slots {
                let Some(node) = light(slot.light) else { continue };
                let Some(point) = node.point() else { continue };
                let factor = point.flicker * point.intensity * slot.weight();
                out.push(LitBy {
                    place: node.place,
                    reach: point.radius,
                    colour: [
                        (point.colour[0] * node.tint[0]) * factor,
                        (point.colour[1] * node.tint[1]) * factor,
                        (point.colour[2] * node.tint[2]) * factor,
                        point.colour[3] * node.tint[3],
                    ],
                });
            }
            out
        };
        let ambient = self
            .ambient
            .slots()
            .iter()
            .filter_map(|slot| light(slot.light))
            .fold([0.0; 3], |sum, node| {
                let c = node.colour();
                [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]]
            });
        Registers {
            statics: lit(&self.statics),
            dynamic: lit(&self.dynamic),
            ambient,
            probe: self.probe.slots().first().map(|slot| slot.light),
            sun: self.sun,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::choice::{Candidate, Pace};
    use crate::lights::node::{Domain, LightKind};

    /// `EaseSun` (0x0046A520): the share moves toward its target by at most the frame's time times 4, never past it, up
    /// and down alike; at once it is the target.
    #[test]
    fn the_sun_share_eases_by_four_a_second() {
        let cases = [
            ("down a step", 1.0, 0.1, 0.1, false, 0.6),
            ("down, landing on the target", 0.3, 0.1, 0.1, false, 0.1),
            ("up a step", 0.1, 1.0, 0.1, false, 0.5),
            ("at once", 1.0, 0.1, 0.0, true, 0.1),
            ("at its target", 0.1, 0.1, 0.5, false, 0.1),
        ];
        for (case, from, target, dt, at_once, share) in cases {
            let mut state = LightState {
                sun_share: from,
                ..Default::default()
            };
            state.ease_sun(target, at_once, dt);
            assert!(
                (state.sun_share() - share).abs() < 1e-6,
                "{case}: {}",
                state.sun_share()
            );
        }
    }

    /// `Fill` (0x0046B260): the ambient lights held add their colours whole to the material's ambient; a held light
    /// gone from the scene fills nothing.
    #[test]
    fn the_ambient_lights_held_add_their_colours_whole() {
        let ambient = SceneLight::new(
            LightKind::Ambient {
                colour: [0.1, 0.2, 0.3, 9.0],
            },
            Vec3::ZERO,
            Domain::Level,
            None,
        );
        let mut state = LightState::default();
        let candidate = |light| Candidate {
            light,
            priority: false,
            version: 0,
            score: 1.0,
        };
        state.ambient.choose_scored(
            [candidate(LightId(0))].into_iter(),
            1,
            Pace::AtOnce,
            false,
            |_| true,
            0.0,
        );
        state.statics.choose_scored(
            [candidate(LightId(1))].into_iter(),
            3,
            Pace::AtOnce,
            false,
            |_| true,
            0.0,
        );
        let registers = state.registers(|id| (id == LightId(0)).then_some(&ambient));
        assert_eq!(registers.ambient, [0.1, 0.2, 0.3]);
        assert!(registers.statics.is_empty(), "light 1 is gone");
    }
}
