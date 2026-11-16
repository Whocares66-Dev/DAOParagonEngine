//! An effect's point light ("nplt") as it runs (`ObjectNodePointLight`): its live colour and radius, which its clips'
//! channels write (0x0053C890), a cutscene's light actions' writes (`EC::Cutscene::Actor::SetLightRadius` 0x007D0B80,
//! `SetLightIntensity` 0x007D0C80, `SetLightColor` 0x007D0C00), and its flicker's controller (`Instantiate` 0x0055FAC0).
//! The app chooses which mesh takes which light and fills the registers (render/vfx/lights.rs).

use crate::conversation::cutscene::step::Light;
use crate::rendering::emitter::tag;
use crate::rendering::random_wave::RandomWave;

/// A point light of an effect ("nplt") as it runs: its live colour and radius (its clips' tags 24
/// and 25 write them, 0x0053C890), whom it lights (MMHNodeLightAffectDomain: 1 the figures, 0 or
/// 2 the level and its props).
pub struct LightSim {
    pub item: usize,
    /// Which copy of a crust hook's subtree it is (see `EmitterSim::copy`).
    pub copy: usize,
    pub colour: [f32; 4],
    pub radius: f32,
    pub domain: u32,
    /// The effect's tint where the light takes it (`ObjectNodeLight::Color`, 0x0053CD90), else 1.
    pub tint: [f32; 4],
    /// IntensityVariation, period and period delta (bp+0x148, +0x14C, +0x150), and the flicker (+0x1BC) with its
    /// controller, made on the first tick (`Instantiate`, 0x0055FAC0-0x0055FC5B; the layout lamps' maker too).
    pub wave: (f32, f32, f32),
    pub flicker: Option<(RandomWave, f32)>,
    /// The node's intensity (+0x1B4), which a cutscene's SetLightIntensity writes (0x0053C880) and the register multiplies
    /// by. INFERRED: 1.0 until then (the colour already holds the blueprint's).
    pub intensity: f32,
}

impl LightSim {
    /// A cutscene's writes to this point light (the actions gate on `ILight` kind 1, 0x007D0BCE): the radius always
    /// (`SetRadius` 0x0053D0E0 writes the cell, or the bound row's, which is the same float), the intensity, and the colour
    /// unless a clip's channel is bound to it (`SetColor` 0x0053CE10 skips the store with a track row, 0x0053CE28).
    /// INFERRED: a radius channel bound by a clip keeps the clip's value, as its next key overwrites the cutscene's.
    pub fn apply_cut(&mut self, cut: &Light, bound: &[(usize, u32)]) {
        let has = |tag: u32| bound.contains(&(self.item, tag));
        if let Some(r) = cut.radius.filter(|_| !has(25)) {
            self.radius = r;
        }
        if let Some(i) = cut.intensity {
            self.intensity = i;
        }
        if let Some(c) = cut.colour.filter(|_| !has(24)) {
            self.colour = [c[0], c[1], c[2], 1.0];
        }
    }

    /// `ObjectNodePointLight::GetExportValue` (0x0053C890) as a clip's channel writes through it: tag 24 is the light's
    /// colour (+0x1A0), 25 its radius (+0x1B0); any other tag is the node's (`ObjectNode::GetExportValue` 0x0055DBE0) and
    /// leaves the light as it was. Whether the tag is the light's own. (The owner flag it always clears, 0x0053C8BE, has
    /// nothing to mark here: a light's channels are its own fields.)
    pub fn get_export_value(&mut self, parameter: u32, value: [f32; 4]) -> bool {
        match parameter {
            tag::LIGHT_COLOUR => self.colour = value,
            tag::LIGHT_RADIUS => self.radius = value[0],
            _ => return false,
        }
        true
    }

    /// `GraphicsStructures::ObjectNodeLight::Color` (0x0053CD90): the colour (+0x1A0 to +0x1AC), each of its four
    /// times the effect's tint (the owner's +0x2D4 to +0x2E0, 0x0053CDC3) where the light takes it (+0x196, 0x0053CD97);
    /// a light that takes none has a tint of 1, which gives the colour as stored (0x0053CD99-0x0053CDBD).
    pub fn color(&self) -> [f32; 4] {
        std::array::from_fn(|i| self.colour[i] * self.tint[i])
    }

    /// One `Update` of the controller (0x008156E0), made first if the variation is above 0 (0x0055FC08), then the
    /// factor the colour register is multiplied by (1.0 for a steady light).
    pub fn tick(&mut self, dt: f64, seed: &mut crate::rendering::random_wave::RandomWaveSeed) -> f32 {
        let (variation, period, delta) = self.wave;
        if self.flicker.is_none() && variation > 0.0 {
            self.flicker = Some((RandomWave::new(1.0, variation, period, delta, seed), 1.0));
        }
        if let Some((wave, factor)) = &mut self.flicker {
            *factor = wave.update(dt, seed);
        }
        self.flicker.as_ref().map_or(1.0, |f| f.1)
    }
}

/// A clip channel's value on the point lights of `item`, every copy of it: an item that is no point light has no
/// `LightSim`, so its tags 24 and 25 drive nothing (only `ObjectNodePointLight::GetExportValue`, 0x0053C890, maps them).
pub fn drive_lights(lights: &mut [LightSim], item: usize, parameter: u32, value: [f32; 4]) {
    for l in lights.iter_mut().filter(|l| l.item == item) {
        l.get_export_value(parameter, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(variation: f32) -> LightSim {
        LightSim {
            item: 0,
            copy: 0,
            colour: [1.0; 4],
            radius: 5.0,
            domain: 0,
            tint: [1.0; 4],
            wave: (variation, 0.075, 0.025),
            flicker: None,
            intensity: 1.0,
        }
    }

    /// `Instantiate` (0x0055FAC0) makes no controller unless the variation is strictly above 0 (0x0055FC08-0x0055FC15):
    /// 0, a negative value and NaN leave the light steady at 1.0 and take no draw of the shared seed.
    #[test]
    fn a_light_without_variation_is_steady() {
        for steady in [0.0, -0.5, f32::NAN] {
            let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
            let mut light = sim(steady);
            for _ in 0..10 {
                assert_eq!(light.tick(0.016, &mut seed), 1.0);
            }
            assert!(light.flicker.is_none());
            assert_eq!(seed.0, 0);
        }
    }

    /// A light whose variation is above 0 gets one controller (0x0055FC31-0x0055FC5B) on its flicker multiplier, whose
    /// value 1.0 is its base, with the light's variation, period and period delta; the constructor takes three draws.
    #[test]
    fn a_flickering_light_waves_about_one_with_its_own_values() {
        let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        let mut reference_seed = crate::rendering::random_wave::RandomWaveSeed(0);
        let mut reference = RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut reference_seed);
        for _ in 0..50 {
            assert_eq!(
                light.tick(0.016, &mut seed),
                reference.update(0.016, &mut reference_seed)
            );
            assert_eq!(seed.0, reference_seed.0);
        }
        // Made once: the second tick keeps the first tick's controller.
        let made = light.flicker.clone().map(|f| f.0);
        light.tick(0.0, &mut seed);
        assert_eq!(light.flicker.map(|f| f.0), made);
    }

    /// The constructor's three draws (0x008155F0) are taken when the controller is made: a first tick within the
    /// cycle takes no more.
    #[test]
    fn making_the_controller_takes_three_draws() {
        let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
        sim(0.3).tick(0.0, &mut seed);
        let mut reference = crate::rendering::random_wave::RandomWaveSeed(0);
        RandomWave::new(1.0, 0.3, 0.075, 0.025, &mut reference);
        assert_ne!(seed.0, 0);
        assert_eq!(seed.0, reference.0);
    }

    #[test]
    fn a_cutscene_writes_radius_and_intensity_and_colour_unless_a_clip_holds_it() {
        let mut light = sim(0.0);
        let cut = Light {
            radius: Some(9.0),
            intensity: Some(2.0),
            colour: Some([1.0, 0.5, 0.0]),
        };
        light.apply_cut(&cut, &[(0, 24), (0, 25)]);
        assert_eq!((light.radius, light.intensity), (5.0, 2.0));
        assert_eq!(light.colour, [1.0; 4]);
        light.apply_cut(&cut, &[]);
        assert_eq!(light.radius, 9.0);
        assert_eq!(light.colour, [1.0, 0.5, 0.0, 1.0]);
    }

    #[test]
    fn set_intensity_stores_even_when_a_clip_holds_radius_and_colour() {
        let mut light = sim(0.0);
        let cut = Light {
            intensity: Some(3.0),
            ..Light::default()
        };
        light.apply_cut(&cut, &[(0, 24), (0, 25)]);
        assert_eq!(light.intensity, 3.0);
    }

    #[test]
    fn set_intensity_touches_nothing_else_on_the_light() {
        let mut light = sim(0.3);
        light.tint = [0.5, 0.5, 0.5, 1.0];
        let cut = Light {
            intensity: Some(4.0),
            ..Light::default()
        };
        light.apply_cut(&cut, &[]);
        assert_eq!(light.intensity, 4.0);
        assert_eq!((light.item, light.copy, light.domain), (0, 0, 0));
        assert_eq!(light.radius, 5.0);
        assert_eq!(light.colour, [1.0; 4]);
        assert_eq!(light.tint, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(light.wave, (0.3, 0.075, 0.025));
        assert!(light.flicker.is_none());
    }

    #[test]
    fn set_intensity_keeps_the_value_as_given() {
        for value in [0.0, -2.5, 1000.0, 0.125] {
            let mut light = sim(0.0);
            let cut = Light {
                intensity: Some(value),
                ..Light::default()
            };
            light.apply_cut(&cut, &[]);
            assert_eq!(light.intensity, value);
        }
    }

    #[test]
    fn get_export_value_tag_24_is_the_lights_colour() {
        let mut light = sim(0.0);
        assert!(light.get_export_value(tag::LIGHT_COLOUR, [0.25, 0.5, 0.75, 0.5]));
        assert_eq!(light.colour, [0.25, 0.5, 0.75, 0.5]);
        assert_eq!(light.radius, 5.0);
    }

    #[test]
    fn get_export_value_tag_25_is_the_lights_radius() {
        let mut light = sim(0.0);
        assert!(light.get_export_value(tag::LIGHT_RADIUS, [12.0, 7.0, 7.0, 7.0]));
        assert_eq!(light.radius, 12.0);
        assert_eq!(light.colour, [1.0; 4]);
    }

    #[test]
    fn get_export_value_other_tags_are_the_nodes_and_leave_the_light() {
        for parameter in [
            tag::ROTATION,
            tag::TRANSLATION,
            tag::SCALE,
            tag::BIRTH_RATE,
            tag::COLOUR_MULTIPLIER,
        ] {
            let mut light = sim(0.0);
            assert!(!light.get_export_value(parameter, [3.0, 3.0, 3.0, 3.0]), "{parameter}");
            assert_eq!((light.colour, light.radius, light.intensity), ([1.0; 4], 5.0, 1.0));
        }
    }

    #[test]
    fn light_channels_drive_only_point_lights_of_their_item() {
        let mut lights = vec![sim(0.0), sim(0.0), sim(0.0)];
        lights[1].item = 2;
        lights[2].item = 2;
        lights[2].copy = 1;
        // Item 1 is no light: nothing takes its channel.
        drive_lights(&mut lights, 1, tag::LIGHT_RADIUS, [9.0, 0.0, 0.0, 0.0]);
        assert!(lights.iter().all(|l| l.radius == 5.0));
        // Item 2's every copy takes it; item 0's light does not.
        drive_lights(&mut lights, 2, tag::LIGHT_RADIUS, [9.0, 0.0, 0.0, 0.0]);
        assert_eq!(lights.iter().map(|l| l.radius).collect::<Vec<_>>(), [5.0, 9.0, 9.0]);
    }

    #[test]
    fn get_export_value_gob_tags_are_not_the_lights() {
        // The base marks tags 2-5 and 26 as the owner's (0x0055DC51); the point light clears that mark (0x0053C8BE), and
        // none of them is the light's own.
        for parameter in [2, 3, tag::GOB_ROTATION, tag::GOB_TRANSLATION, 26] {
            let mut light = sim(0.0);
            assert!(!light.get_export_value(parameter, [2.0; 4]), "{parameter}");
            assert_eq!((light.colour, light.radius), ([1.0; 4], 5.0));
        }
    }

    #[test]
    fn a_light_with_variation_flickers_within_it() {
        let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        let seen: Vec<f32> = (0..200).map(|_| light.tick(0.016, &mut seed)).collect();
        assert!(seen.iter().all(|v| (0.7 - 1e-4..=1.3 + 1e-4).contains(v)));
        assert!(seen.windows(2).any(|w| w[0] != w[1]));
    }

    /// `MarkPriority` (0x0053CC30) stores only the mark byte: the light's colour, radius and intensity stay as they were.
    #[test]
    fn mark_priority_0x0053cc30_changes_nothing_else_on_the_light() {
        let mut light = sim(0.0);
        light.intensity = 2.0;
        light.apply_cut(&Light::default(), &[]);
        assert_eq!((light.colour, light.radius, light.intensity), ([1.0; 4], 5.0, 2.0));
    }

    /// `ObjectNodePointLight::SetRadius` (0x0053D0E0): an unbound light takes the cutscene's radius as given, with no clamp
    /// or check (0x0053D104).
    #[test]
    fn set_radius_0x0053d0e0_unbound_takes_the_cutscenes_radius() {
        for value in [7.25, 0.0, -2.0, 1000.0] {
            let mut light = sim(0.0);
            let cut = Light {
                radius: Some(value),
                ..Light::default()
            };
            light.apply_cut(&cut, &[]);
            assert_eq!(light.radius, value);
        }
    }

    /// `SetRadius` (0x0053D0E0) writes the same float a clip's radius channel drives: while the channel is bound, its next
    /// evaluation writes it again, so the clip's radius shows.
    #[test]
    fn set_radius_0x0053d0e0_bound_shows_the_clips_radius() {
        let mut light = sim(0.0);
        let cut = Light {
            radius: Some(9.0),
            ..Light::default()
        };
        let bound = [(0, tag::LIGHT_RADIUS)];
        for _ in 0..2 {
            drive_lights(
                std::slice::from_mut(&mut light),
                0,
                tag::LIGHT_RADIUS,
                [3.0, 0.0, 0.0, 0.0],
            );
            light.apply_cut(&cut, &bound);
            assert_eq!(light.radius, 3.0);
        }
    }

    /// `SetRadius` (0x0053D0E0) stores the radius alone: a colour channel bound on the item keeps colour and intensity.
    #[test]
    fn set_radius_0x0053d0e0_writes_only_the_radius() {
        let mut light = sim(0.0);
        light.intensity = 2.0;
        light.colour = [0.5, 0.5, 0.5, 1.0];
        let cut = Light {
            radius: Some(8.0),
            ..Light::default()
        };
        light.apply_cut(&cut, &[(0, tag::LIGHT_COLOUR)]);
        assert_eq!(light.radius, 8.0);
        assert_eq!((light.colour, light.intensity), ([0.5, 0.5, 0.5, 1.0], 2.0));
    }

    fn colour_cut(c: [f32; 3]) -> Light {
        Light {
            colour: Some(c),
            ..Light::default()
        }
    }

    /// `SetColor` (0x0053CE10): with no row bound to the colour, the given rgba is stored as given (0x0053CE2A-0x0053CE41);
    /// the cutscene's rgba is its three curves and 1.0 (`ActionLightColor::Update` 0x007D3580, FLD1 at 0x007D35D3).
    #[test]
    fn set_color_0x0053ce10_unbound_stores_the_cutscenes_colour_with_alpha_one() {
        for c in [[0.25, 0.5, 0.75], [0.0, 0.0, 0.0], [-1.0, 2.5, 100.0]] {
            let mut light = sim(0.0);
            light.colour = [0.1, 0.2, 0.3, 0.4];
            light.apply_cut(&colour_cut(c), &[]);
            assert_eq!(light.colour, [c[0], c[1], c[2], 1.0]);
        }
    }

    /// `SetColor` (0x0053CE10): a clip's colour channel bound on the light skips the store (JNZ 0x0053CE28), so the
    /// clip's colour stays, every time the cutscene writes.
    #[test]
    fn set_color_0x0053ce10_bound_keeps_the_clips_colour() {
        let mut light = sim(0.0);
        let bound = [(0, tag::LIGHT_COLOUR)];
        for _ in 0..2 {
            drive_lights(
                std::slice::from_mut(&mut light),
                0,
                tag::LIGHT_COLOUR,
                [0.2, 0.4, 0.6, 0.8],
            );
            light.apply_cut(&colour_cut([1.0, 0.0, 0.0]), &bound);
            assert_eq!(light.colour, [0.2, 0.4, 0.6, 0.8]);
        }
    }

    /// `SetColor` (0x0053CE10) searches this light's own object for its own colour field: a colour channel bound on
    /// another item, or a radius channel on this one, does not hold the colour.
    #[test]
    fn set_color_0x0053ce10_ignores_other_bindings() {
        for bound in [[(1, tag::LIGHT_COLOUR)], [(0, tag::LIGHT_RADIUS)]] {
            let mut light = sim(0.0);
            light.apply_cut(&colour_cut([0.5, 0.25, 0.125]), &bound);
            assert_eq!(light.colour, [0.5, 0.25, 0.125, 1.0]);
        }
    }

    /// `SetColor` (0x0053CE10) writes the colour alone (+0x1A0 to +0x1AC): radius and intensity stay, bound or not.
    #[test]
    fn set_color_0x0053ce10_writes_only_the_colour() {
        for bound in [&[][..], &[(0, tag::LIGHT_COLOUR)][..]] {
            let mut light = sim(0.0);
            light.intensity = 2.0;
            light.apply_cut(&colour_cut([0.5, 0.5, 0.5]), bound);
            assert_eq!((light.radius, light.intensity), (5.0, 2.0));
            assert_eq!(light.tint, [1.0; 4]);
        }
    }

    /// The light's colour as a Version 1 point light's score reads it (`ObjectNodeLight::Color` 0x0053CD90).
    struct Scored<'a>(&'a LightSim);

    impl crate::rendering::light_choice::PointLightNode for Scored<'_> {
        fn position(&self) -> crate::math::Vec3 {
            crate::math::Vec3::new(0.0, 0.0, 0.0)
        }
        fn reach(&self) -> f32 {
            self.0.radius
        }
        fn version(&self) -> u8 {
            1
        }
        fn color(&self) -> crate::math::Vec3 {
            let c = self.0.color();
            crate::math::Vec3::new(c[0], c[1], c[2])
        }
        fn intensity(&self) -> f32 {
            self.0.intensity
        }
        fn room(&self) -> Option<i32> {
            None
        }
    }

    /// `SetColor` (0x0053CE10) ends by refreshing the brightness (vcall 0x0053CE4E, `RefreshBrightness` 0x0053CE60, the
    /// mean of |r|, |g| and |b|): a Version 1 score takes the new colour at once, and a bound light's the clip's colour.
    #[test]
    fn set_color_0x0053ce10_refreshes_the_brightness_the_score_reads() {
        let at = crate::math::Vec3::new(0.0, 0.0, 0.0);
        let mut light = sim(0.0);
        light.apply_cut(&colour_cut([0.3, -0.6, 0.9]), &[]);
        // reach 5, distance 0: (5 - 0) / 5 * (0.3 + 0.6 + 0.9) / 3.
        let score = crate::rendering::light_choice::point_light_score(&Scored(&light), at, 0.0);
        assert!((score - 0.6).abs() < 1e-6, "{score}");

        let mut bound_light = sim(0.0);
        drive_lights(
            std::slice::from_mut(&mut bound_light),
            0,
            tag::LIGHT_COLOUR,
            [0.0, 0.0, 0.3, 1.0],
        );
        bound_light.apply_cut(&colour_cut([1.0, 1.0, 1.0]), &[(0, tag::LIGHT_COLOUR)]);
        let score = crate::rendering::light_choice::point_light_score(&Scored(&bound_light), at, 0.0);
        assert!((score - 0.1).abs() < 1e-6, "{score}");
    }

    /// `ObjectNodeLight::Color` (0x0053CD90): a light that takes no tint (+0x196 zero, 0x0053CD97) gives its colour as
    /// stored, alpha included (0x0053CD99-0x0053CDBD).
    #[test]
    fn color_0x0053cd90_untinted_gives_the_colour_as_stored() {
        let mut light = sim(0.0);
        light.colour = [0.25, -2.0, 7.5, 0.5];
        assert_eq!(light.color(), [0.25, -2.0, 7.5, 0.5]);
    }

    /// `ObjectNodeLight::Color` (0x0053CD90): a light that takes the tint (0x0053CDC3) multiplies each of its four by
    /// the tint's, alpha too (0x0053CDCF, 0x0053CDE6, 0x0053CDF2, 0x0053CDFE).
    #[test]
    fn color_0x0053cd90_tinted_multiplies_every_channel_alpha_too() {
        let mut light = sim(0.0);
        light.colour = [1.0, 2.0, 4.0, 0.5];
        light.tint = [0.5, 0.25, 2.0, 0.5];
        assert_eq!(light.color(), [0.5, 0.5, 8.0, 0.25]);
    }

    /// `ObjectNodeLight::Color` (0x0053CD90): channel by channel, unclamped: above 1, zero and negative products stay.
    #[test]
    fn color_0x0053cd90_is_per_channel_and_unclamped() {
        let mut light = sim(0.0);
        light.colour = [3.0, 1.0, -1.0, 2.0];
        light.tint = [2.0, 0.0, 3.0, 4.0];
        assert_eq!(light.color(), [6.0, 0.0, -3.0, 8.0]);
    }

    /// `ObjectNodeLight::Color` (0x0053CD90) only reads: the light's colour and tint stay.
    #[test]
    fn color_0x0053cd90_leaves_colour_and_tint() {
        let mut light = sim(0.0);
        light.colour = [0.2, 0.4, 0.6, 0.8];
        light.tint = [0.5, 0.5, 0.5, 0.5];
        light.color();
        assert_eq!((light.colour, light.tint), ([0.2, 0.4, 0.6, 0.8], [0.5; 4]));
    }

    /// `SetLightRadius` (0x007D0B80) walks the model's whole light list (0x007D0BA8-0x007D0BEF): every point light, each
    /// item and each copy of it, takes the same radius.
    #[test]
    fn set_light_radius_0x007d0b80_writes_every_light_of_the_model() {
        let mut lights = vec![sim(0.0), sim(0.0), sim(0.0)];
        lights[1].item = 2;
        lights[2].item = 2;
        lights[2].copy = 1;
        let cut = Light {
            radius: Some(6.5),
            ..Light::default()
        };
        for l in &mut lights {
            l.apply_cut(&cut, &[]);
        }
        assert!(lights.iter().all(|l| l.radius == 6.5));
    }

    /// `SetLightRadius` (0x007D0B80) writes the radius alone (+0x1B0): an unbound light keeps its colour, intensity,
    /// flicker and tint.
    #[test]
    fn set_light_radius_0x007d0b80_leaves_colour_intensity_and_flicker() {
        let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        light.tick(0.016, &mut seed);
        let flicker = light.flicker.clone().map(|f| f.0);
        light.colour = [0.2, 0.4, 0.6, 1.0];
        light.intensity = 3.0;
        light.apply_cut(
            &Light {
                radius: Some(2.0),
                ..Light::default()
            },
            &[],
        );
        assert_eq!(light.radius, 2.0);
        assert_eq!((light.colour, light.intensity), ([0.2, 0.4, 0.6, 1.0], 3.0));
        assert_eq!(light.tint, [1.0; 4]);
        assert_eq!(light.flicker.map(|f| f.0), flicker);
    }

    /// `SetLightColor` (0x007D0C00) walks the model's whole light list (0x007D0C28-0x007D0C6C): every point light, each
    /// item and each copy of it, takes the same r, g, b with alpha 1.0.
    #[test]
    fn set_light_color_0x007d0c00_writes_every_light_of_the_model() {
        let mut lights = vec![sim(0.0), sim(0.0), sim(0.0)];
        lights[1].item = 2;
        lights[2].item = 2;
        lights[2].copy = 1;
        for l in &mut lights {
            l.apply_cut(&colour_cut([0.1, 0.2, 0.3]), &[]);
        }
        assert!(lights.iter().all(|l| l.colour == [0.1, 0.2, 0.3, 1.0]));
    }

    /// `SetLightColor` (0x007D0C00): each light's `SetColor` checks its own binding, so a bound light keeps the clip's
    /// colour while the model's unbound lights take the cutscene's in the same pass.
    #[test]
    fn set_light_color_0x007d0c00_a_bound_light_does_not_hold_the_others() {
        let mut lights = vec![sim(0.0), sim(0.0)];
        lights[1].item = 1;
        let bound = [(0, tag::LIGHT_COLOUR)];
        drive_lights(&mut lights, 0, tag::LIGHT_COLOUR, [0.5, 0.5, 0.5, 0.5]);
        for l in &mut lights {
            l.apply_cut(&colour_cut([0.9, 0.8, 0.7]), &bound);
        }
        assert_eq!(lights[0].colour, [0.5, 0.5, 0.5, 0.5]);
        assert_eq!(lights[1].colour, [0.9, 0.8, 0.7, 1.0]);
    }

    /// `SetLightColor` (0x007D0C00) writes the colour alone: radius, intensity and flicker controller stay.
    #[test]
    fn set_light_color_0x007d0c00_leaves_radius_intensity_and_flicker() {
        let mut seed = crate::rendering::random_wave::RandomWaveSeed(0);
        let mut light = sim(0.3);
        light.tick(0.016, &mut seed);
        let flicker = light.flicker.clone().map(|f| f.0);
        light.intensity = 3.0;
        light.apply_cut(&colour_cut([0.2, 0.4, 0.6]), &[]);
        assert_eq!(light.colour, [0.2, 0.4, 0.6, 1.0]);
        assert_eq!((light.radius, light.intensity), (5.0, 3.0));
        assert_eq!(light.flicker.map(|f| f.0), flicker);
    }

    /// `SetLightIntensity` (0x007D0C80) walks the model's whole light list (0x007D0CA8-0x007D0CEF): every point light,
    /// each item and each copy of it, takes the same intensity.
    #[test]
    fn set_light_intensity_0x007d0c80_writes_every_light_of_the_model() {
        let mut lights = vec![sim(0.0), sim(0.0), sim(0.0)];
        lights[1].item = 2;
        lights[2].item = 2;
        lights[2].copy = 1;
        let cut = Light {
            intensity: Some(2.5),
            ..Light::default()
        };
        for l in &mut lights {
            l.apply_cut(&cut, &[]);
        }
        assert!(lights.iter().all(|l| l.intensity == 2.5));
    }

    /// `SetRadius` (0x0053D0E0): a radius channel bound on another item does not hold this light's radius.
    #[test]
    fn set_radius_0x0053d0e0_ignores_a_channel_bound_on_another_item() {
        let mut light = sim(0.0);
        let cut = Light {
            radius: Some(8.0),
            ..Light::default()
        };
        light.apply_cut(&cut, &[(1, tag::LIGHT_RADIUS)]);
        assert_eq!(light.radius, 8.0);
    }
}
