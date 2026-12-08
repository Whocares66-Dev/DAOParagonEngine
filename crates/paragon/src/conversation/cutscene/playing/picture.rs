use super::sampling::value_at;
use crate::conversation::cutscene::{DEFAULT_FOV, Playing};
use crate::vector::ToGlam;
use paragon_core::conversation::cutscene as rules;
use paragon_core::rendering::frame_effects::cut_actions::{CutEffect, CutParameter};
use paragon_formats::cutscene::Kind;

impl Playing {
    /// The fog the latest SetFog (46) put on the atmosphere's global override (0x005389B0), none where its flag is
    /// clear or before one; gone with the cut (its Reset passes none, 0x007CD3F0). [`super::super::picture::set_fog_override`]
    /// gives each change to the renderer.
    pub(in super::super) fn fog(&self) -> Option<&paragon_formats::cutscene::Fog> {
        let (a, n) = self.fog_action?;
        match &self.cut.actors[a].actions[n].kind {
            Kind::SetFog(fog) => Some(fog),
            _ => None,
        }
    }
    /// What the actors' state shows at t: the frame effects live (each its own instance, 0x007D4500) and the camera.
    pub(super) fn derive(&mut self, t: f32) {
        let camera_id = self.camera_id;
        // Keep live instances in file order. Only new effects need to copy the name and parameter definitions.
        self.frame_effects.retain(|effect| {
            let action = &self.cut.actors[effect.actor].actions[effect.action];
            rules::player::frame_effect_live(action.start, action.stop, t)
        });
        let mut slot = 0;
        for (actor_at, actor) in self.cut.actors.iter().enumerate() {
            for (action_at, action) in actor.actions.iter().enumerate() {
                let Kind::FrameBufferEffect(effect) = &action.kind else {
                    continue;
                };
                // At the exact stop the effect is removed (0x007D47AF-0x007D47E0).
                if !rules::player::frame_effect_live(action.start, action.stop, t) {
                    continue;
                }
                let matches = self
                    .frame_effects
                    .get(slot)
                    .is_some_and(|current| (current.actor, current.action) == (actor_at, action_at));
                if !matches {
                    self.frame_effects.insert(
                        slot,
                        CutEffect {
                            actor: actor_at,
                            action: action_at,
                            effect: effect.effect.clone(),
                            // A negative curve or element denotes an absent index.
                            parameters: effect
                                .parameters
                                .iter()
                                .map(|p| CutParameter {
                                    name: p.name.clone(),
                                    value: p.value,
                                    curve: usize::try_from(p.curve).ok(),
                                    element: usize::try_from(p.element).ok(),
                                })
                                .collect(),
                            curves: vec![0.0; action.curves.len()],
                            ..Default::default()
                        },
                    );
                }
                let current = &mut self.frame_effects[slot];
                current.enabled = actor.master || camera_id == Some(actor.id);
                current.time = t - action.start;
                for (value, curve) in current.curves.iter_mut().zip(&action.curves) {
                    *value = value_at(curve, t);
                }
                slot += 1;
            }
        }
        self.camera = camera_id.and_then(|id| {
            let at = self.cut.actors.iter().position(|a| a.id == id)?;
            let acted = &self.actors[at];
            let eye = acted.position.glam()?;
            // Already turned toward its camera target by the crossing of category 50 (core's `step::cross_fifty`).
            let turn = acted.orientation.glam().unwrap_or(self.stage().1);
            Some((eye, turn, acted.fov.unwrap_or(DEFAULT_FOV)))
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::conversation::cutscene::tests_support::{acting, curve, cut_of, play, timed, vertex};
    use paragon_formats::cutscene::{EffectParameter, FrameBufferEffect, Kind};

    #[test]
    fn frame_effects_keep_live_values_in_file_order_when_the_window_changes() {
        let effect = |name: &str, start, stop| {
            let mut action = timed(
                Kind::FrameBufferEffect(FrameBufferEffect {
                    effect: name.into(),
                    parameters: vec![EffectParameter {
                        name: name.into(),
                        value: 0.0,
                        curve: 0,
                        element: -1,
                    }],
                }),
                start,
                stop,
            );
            action.curves = vec![curve(0.0, vec![vertex(0.0, 0.0, 1), vertex(4.0, 4.0, 1)])];
            action
        };
        let mut playing = play(cut_of(
            4.0,
            vec![acting(vec![effect("late", 2.0, 4.0), effect("early", 0.0, 3.0)])],
        ));
        for (time, names) in [
            (1.0, &["early"][..]),
            (2.0, &["late", "early"][..]),
            (3.0, &["late"][..]),
            (2.5, &["late", "early"][..]),
            (4.0, &[][..]),
        ] {
            playing.derive(time);
            assert!(
                playing
                    .frame_effects
                    .iter()
                    .map(|effect| effect.effect.as_str())
                    .eq(names.iter().copied())
            );
            for effect in &playing.frame_effects {
                assert_eq!(effect.parameters[0].name, effect.effect);
                assert_eq!(effect.curves, [time]);
            }
        }
    }
}
