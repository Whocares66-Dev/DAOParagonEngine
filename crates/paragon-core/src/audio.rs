//! Audio rules: pure audio modules live in `paragon-audio`; `materials` and `movement_sound_state` bridge audio to
//! `World`.

pub mod materials;
pub mod movement_sound_state;

pub use paragon_audio::{
    categories, clip_sounds, ducking, emitters, event, event_parameters, event_properties, listener, mixer,
    movement_sounds, music_controller, music_ducks, music_theme, music_volume_trigger, occlusion, playback_limits,
    reverb, reverb_groups, reverb_regions, sound_manager, sound_object, sound_object_pannable, voice, voice_play,
};

pub mod sound_set {
    pub use paragon_audio::sound_set::*;

    /// The projects' steps told, in order, among the sound's requests.
    #[cfg(test)]
    pub(crate) fn steps_told(requests: Vec<crate::gui::sound::SoundRequest>) -> Vec<ProjectStep> {
        requests
            .into_iter()
            .filter_map(|request| match request {
                crate::gui::sound::SoundRequest::Project(step) => Some(step),
                _ => None,
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn loads_asked(world: &crate::world::World) -> Vec<(u32, String)> {
        steps_told(world.told::<crate::gui::sound::SoundRequest>())
            .into_iter()
            .filter_map(|step| match step {
                ProjectStep::Load(creature, set) => Some((creature, set)),
                ProjectStep::Unload(_) => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod core_audio_tests {
    use crate::game::creature_update::{Rustle, should_play_movement_sound};
    use crate::gui::GameMode;
    use crate::math::Vec3;

    #[test]
    fn set_sound_set_disable_2da_probabilities_flag_is_raised_and_stays() {
        use crate::world::World;
        use crate::world::creature::set_sound_set::{
            ignores_2da_probabilities, set_ignores_2da_probabilities, set_sound_set,
        };
        let mut world = World::default();
        let hero = world.hero();
        assert!(!ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_mhuman_wise", false);
        set_ignores_2da_probabilities(&mut world, hero);
        assert!(ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_default", false);
        assert!(ignores_2da_probabilities(&world, hero));
        assert!(!ignores_2da_probabilities(&world, 999_999));
    }

    #[test]
    fn vegetation_rustle_is_due_by_the_squared_3d_distance_0x006a55c9() {
        let mut r = Rustle::default();
        r.rustled(Vec3::ZERO, 50);
        assert!((r.threshold - 1.0).abs() < 1e-6);
        assert!(!r.due(Vec3::new(0.9, 0.0, 0.0), 3));
        assert!(r.due(Vec3::new(0.9, 0.0, 0.5), 3));
        assert!(!r.due(Vec3::new(1.0, 0.0, 0.0), 3));
        assert!(!r.due(Vec3::ZERO, 3));
    }

    #[test]
    fn vegetation_rustle_renews_only_in_vegetation_0x006a55da() {
        let mut r = Rustle::default();
        assert!(!r.due(Vec3::new(5.0, 0.0, 0.0), 0));
        assert_eq!(r, Rustle::default());
        assert!(r.due(Vec3::new(5.0, 0.0, 0.0), 2));
        r.rustled(Vec3::new(5.0, 0.0, 0.0), 32767 + 7);
        assert_eq!(r.last, Vec3::new(5.0, 0.0, 0.0));
        assert!((r.threshold - (0.8 + 0.004 * 74.0)).abs() < 1e-6);
    }

    #[test]
    fn movement_sound_drops_at_far_lod_outside_conversations_and_cutscenes() {
        assert!(!should_play_movement_sound("Medium", 3, GameMode::Explore));
        assert!(should_play_movement_sound("Medium", 3, GameMode::Cutscene));
        assert!(should_play_movement_sound("Large", 3, GameMode::Explore));
        assert!(should_play_movement_sound("Small", 2, GameMode::Explore));
    }
}
