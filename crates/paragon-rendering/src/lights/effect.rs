//! An effect's point light ("nplt") as the effect runs it: the values its clips and a cutscene write, which the light's
//! node in the scene takes each frame.
//!
//! An effect's light is a node of the effect's model: it joins the scene's dynamic lists as the effect starts and
//! leaves them as it ends ([`super::manager::LightManager::add_model`]). While it runs, a clip's channel writes its
//! colour or radius (tags 24 and 25 through `ObjectNodePointLight::GetExportValue` 0x0053C890), and a cutscene's light
//! actions write its radius, intensity and colour (`EC::Cutscene::Actor::SetLightRadius` 0x007D0B80,
//! `SetLightIntensity` 0x007D0C80, `SetLightColor` 0x007D0C00); the node is then given those values
//! ([`LightSim::write_into`]).

use super::manager::{Flicker, NewLight};
use super::node::{Domain, LightKind, PointLight, SceneLight};
use crate::emitter::tag;
use paragon_math::math::Vec3;
use paragon_types::CutsceneLight as Light;

/// An effect's point light as it runs.
pub struct LightSim {
    pub item: usize,
    /// Which copy of a crust hook's subtree it is (see `EmitterSim::copy`).
    pub copy: usize,
    pub colour: [f32; 4],
    pub radius: f32,
    /// `MMHNodeLightAffectDomain`: 1 the figures, any other the level and its props.
    pub domain: u32,
    /// The effect's tint where the light takes it (`ObjectNodeLight::Color` 0x0053CD90), else 1.
    pub tint: [f32; 4],
    /// Its blueprint's `IntensityVariation`, period and period delta (bp+0x148, +0x14C, +0x150).
    pub wave: (f32, f32, f32),
    /// The node's intensity (+0x1B4), 1 from the constructor; a cutscene's intensity action writes it (0x0053C880).
    pub intensity: f32,
}

impl LightSim {
    /// A cutscene's writes to this point light (the actions gate on `ILight` kind 1, 0x007D0BCE): the radius unless a
    /// clip's channel is bound to it (`SetRadius` 0x0053D0E0 writes the cell a bound clip's next key writes again), the
    /// intensity, and the colour unless a clip's channel is bound to it (`SetColor` 0x0053CE10 skips the store with a
    /// track row, 0x0053CE28), with alpha 1.
    pub fn apply_cut(&mut self, cut: &Light, bound: &[(usize, u32)]) {
        if let Some(i) = cut.intensity {
            self.intensity = i;
        }
        let mut radius_bound = cut.radius.is_none();
        let mut colour_bound = cut.colour.is_none();
        if !(radius_bound && colour_bound) {
            for &(item, tag) in bound {
                if item != self.item {
                    continue;
                }
                if tag == tag::LIGHT_RADIUS {
                    radius_bound = true;
                } else if tag == tag::LIGHT_COLOUR {
                    colour_bound = true;
                }
                if radius_bound && colour_bound {
                    break;
                }
            }
        }
        if !radius_bound && let Some(r) = cut.radius {
            self.radius = r;
        }
        if !colour_bound && let Some(c) = cut.colour {
            self.colour = [c[0], c[1], c[2], 1.0];
        }
    }

    /// `ObjectNodePointLight::GetExportValue` (0x0053C890) as a clip's channel writes through it: tag 24 is the light's
    /// colour (+0x1A0), 25 its radius (+0x1B0); any other tag is the node's (`ObjectNode::GetExportValue` 0x0055DBE0)
    /// and leaves the light as it was. Answers whether the tag is the light's own.
    pub fn get_export_value(&mut self, parameter: u32, value: [f32; 4]) -> bool {
        match parameter {
            tag::LIGHT_COLOUR => self.colour = value,
            tag::LIGHT_RADIUS => self.radius = value[0],
            _ => return false,
        }
        true
    }

    /// The light's node as the effect's model brings it into the scene at `place`: a point light of the effect's
    /// domain, not static (an effect's lights are the dynamic lists'), version 0 (the constructor's), and its flicker.
    pub fn node(&self, place: Vec3) -> NewLight {
        let mut light = SceneLight::new(
            LightKind::Point(PointLight::new(self.colour, self.radius, false, 0)),
            place,
            Domain::of(self.domain),
            None,
        );
        light.tint = self.tint;
        let (variation, period, period_delta) = self.wave;
        NewLight {
            light,
            flicker: Flicker {
                variation,
                period,
                period_delta,
            },
        }
    }

    /// The node given this frame's values: its place, colour, radius and intensity (its flicker is its wave's).
    pub fn write_into(&self, node: &mut SceneLight, place: Vec3) {
        node.place = place;
        if let Some(point) = node.point_mut() {
            point.colour = self.colour;
            point.radius = self.radius;
            point.intensity = self.intensity;
        }
    }
}

/// A clip channel's value on the point lights of `item`, every copy of it: an item that is no point light has no
/// `LightSim`, so its tags 24 and 25 drive nothing (only `ObjectNodePointLight::GetExportValue`, 0x0053C890, maps
/// them). Answers whether a copy's value changed, bit for bit, for the host to write the lights' nodes again.
pub fn drive_lights(lights: &mut [LightSim], item: usize, parameter: u32, value: [f32; 4]) -> bool {
    let mut changed = false;
    for l in lights.iter_mut().filter(|l| l.item == item) {
        changed |= match parameter {
            tag::LIGHT_COLOUR => l.colour.map(f32::to_bits) != value.map(f32::to_bits),
            tag::LIGHT_RADIUS => l.radius.to_bits() != value[0].to_bits(),
            _ => return false,
        };
        l.get_export_value(parameter, value);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(item: usize) -> LightSim {
        LightSim {
            item,
            copy: 0,
            colour: [1.0; 4],
            radius: 5.0,
            domain: 1,
            tint: [1.0; 4],
            wave: (0.2, 0.075, 0.025),
            intensity: 1.0,
        }
    }

    /// Point-light channels (0x0053C890) as used by the VFX player.
    #[test]
    fn light_channels_accept_only_colour_and_radius() {
        let mut light = sim(0);
        assert!(light.get_export_value(25, [7.0, 8.0, 9.0, 10.0]));
        assert_eq!((light.radius, light.colour), (7.0, [1.0; 4]));
        assert!(light.get_export_value(24, [0.1, 0.2, 0.3, 0.4]));
        assert!(!light.get_export_value(1, [9.0; 4]));
        assert_eq!((light.radius, light.colour), (7.0, [0.1, 0.2, 0.3, 0.4]));
    }

    /// `GetExportValue` (0x0053C890) by `drive_lights`: a channel drives every copy of its item's light and no other
    /// item's, and answers whether a value changed.
    #[test]
    fn a_clips_channel_drives_its_items_light_colour_and_radius() {
        let mut lights = [sim(0), sim(0), sim(1)];
        assert!(drive_lights(&mut lights, 0, tag::LIGHT_RADIUS, [7.0, 0.0, 0.0, 0.0]));
        assert!(
            !drive_lights(&mut lights, 0, tag::LIGHT_RADIUS, [7.0, 0.0, 0.0, 0.0]),
            "unchanged"
        );
        assert!(drive_lights(&mut lights, 0, tag::LIGHT_COLOUR, [0.1, 0.2, 0.3, 0.4]));
        assert!(!drive_lights(&mut lights, 0, 1, [9.0; 4]), "another tag is the node's");
        assert!(!lights[0].get_export_value(1, [9.0; 4]), "another tag is the node's");
        for light in &lights[..2] {
            assert_eq!((light.radius, light.colour), (7.0, [0.1, 0.2, 0.3, 0.4]));
        }
        assert_eq!((lights[2].radius, lights[2].colour), (5.0, [1.0; 4]));
    }

    /// The node an effect's light brings into the scene: a point light of its domain, not static, version 0, its tint
    /// and its blueprint's flicker; written each frame with its place and live values.
    #[test]
    fn an_effects_light_is_a_dynamic_point_light_of_its_domain() {
        let light = sim(0);
        let new = light.node(Vec3::X);
        assert_eq!(new.light.domain, Domain::Figures);
        assert_eq!(new.light.point().map(|p| (p.is_static, p.version)), Some((false, 0)));
        assert_eq!((new.flicker.variation, new.flicker.period), (0.2, 0.075));
        let mut node = new.light;
        let mut moved = sim(0);
        moved.radius = 2.0;
        moved.intensity = 0.5;
        moved.write_into(&mut node, Vec3::Y);
        assert_eq!(node.place, Vec3::Y);
        assert_eq!(node.point().map(|p| (p.radius, p.intensity)), Some((2.0, 0.5)));
    }
}
