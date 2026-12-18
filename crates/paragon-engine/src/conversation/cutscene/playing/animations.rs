use super::sampling::sample;
use crate::conversation::cutscene::{ANIMATION, Playing, kind_number};
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::follower_ani_hack::AniHacks;
use paragon_data::tables::Tables;
use paragon_formats::cutscene::Kind;

/// The map 0x00C38E10 (core's [`AniHacks::load`]) from the install's table 289 and the list tables its rows name.
pub(in super::super) fn ani_hacks(install: &paragon_assets::Index) -> AniHacks {
    const TABLE: i32 = paragon_core::conversation::cutscene::follower_ani_hack::FOLLOWER_ANI_HACK_TABLE;
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let rows = install
        .worksheet_rows(TABLE)
        .unwrap_or_default()
        .into_iter()
        .map(
            |row| paragon_core::conversation::cutscene::follower_ani_hack::AniHackRow {
                tag: cell(row, "Tag"),
                allowed_list: cell(row, "AllowedList"),
                idle: cell(row, "IdleAnimation"),
            },
        );
    AniHacks::load(rows, |list| {
        let file = format!("{list}.gda");
        install
            .table_rows(&file)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| {
                install
                    .table_cell(&file, id, "Animation")
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            })
            .collect()
    })
}

/// An animation's row by its AnimName, for the hack's idle: the clip of the creature's own trees (the actor's tree name
/// +0x45C is emptied, 0x007E3618; inferred that an empty one means those).
pub(in super::super) fn idle_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    idle: &str,
) -> Option<String> {
    const ANIMATIONS: i32 = 0;
    let row = install.worksheet_rows(ANIMATIONS).ok()?.into_iter().find(|&row| {
        install
            .worksheet_cell(ANIMATIONS, row, "AnimName")
            .ok()
            .is_some_and(|c| c.text().is_some_and(|n| n.eq_ignore_ascii_case(idle)))
    })?;
    install.anim_clip(tree.appearance, tree.gender, row)
}

impl Playing {
    /// The emitter sweep follows the times of [`rules::step::step_substeps`]. Each PlayAnimation
    /// update runs even on seeks, independently of pose weight and sound flags.
    pub(super) fn collect_bursts(&mut self, before: f32, times: &[f32]) {
        for &i in &self.step_order {
            let acted = &mut self.actors[i];
            for (&n, clip) in &acted.vfx_clips {
                if clip.events.is_empty() {
                    continue;
                }
                let action = &self.cut.actors[i].actions[n];
                let Kind::PlayAnimation(anim) = &action.kind else {
                    continue;
                };
                let mut previous = before;
                for &t in times {
                    let dt = t - previous;
                    previous = t;
                    if !rules::actor::live(action.start, action.stop, t) {
                        continue;
                    }
                    let time = rules::player::animation_time(
                        action.start,
                        action.stop,
                        anim.speed,
                        anim.start_offset,
                        (anim.link_to_movement, &anim.link_distances),
                        t,
                    );
                    for event in clip.events.iter() {
                        // TriggerEmitterBurst sets a bit. Repeated hits before simulation arm it once.
                        if !event.text.is_empty()
                            && rules::player::emitter_event_at(time, event.time, dt)
                            && !acted.bursts.iter().any(|name| name.eq_ignore_ascii_case(&event.text))
                        {
                            acted.bursts.push(event.text.clone());
                        }
                    }
                }
            }
        }
    }

    /// An actor's animations live at t, each its action, weight and clip time.
    pub(in super::super) fn weights(&self, actor: usize) -> Vec<(usize, f32, f32)> {
        let t = self.stepped;
        let mut out = Vec::new();
        for (i, x) in self.cut.actors[actor].actions.iter().enumerate() {
            if kind_number(x, self.actors.get(actor), i) != ANIMATION {
                continue;
            }
            let Kind::PlayAnimation(animation) = &x.kind else {
                continue;
            };
            let link = (animation.link_to_movement, animation.link_distances.as_slice());
            let weighed = rules::player::animation_weight(
                x.start,
                x.stop,
                animation.speed,
                animation.start_offset,
                link,
                || sample(x, 0, t),
                t,
            );
            if let Some((weight, clip_time)) = weighed {
                out.push((i, weight, clip_time));
            }
        }
        // In the exe (`ActionPlayAnimation::Update` 0x007DB400 / `RemoveAnimationsNotCovering` 0x007D6080),
        // an actor's recorded non-overlay clip remains on its animation tree until replaced by a later
        // non-overlay clip (or dropped by `UpdateFollowerAniHack` when the actor has a pose). Cutscenes
        // rely on this via 0-length initial-pose actions (`start == stop == 0.0`, e.g. `cs_bryce.hn_intro__2`
        // in `bhn100cs_intro`) to hold an actor's stance before its first timed animation starts.
        if let Some(acted) = self.actors.get(actor) {
            for &i in &acted.state.recorded {
                if out.iter().any(|&(n, _, _)| n == i) {
                    continue;
                }
                if acted.clips.get(&i).is_some_and(super::super::actor::Clip::overlay) {
                    continue;
                }
                let Some(x) = self.cut.actors[actor].actions.get(i) else {
                    continue;
                };
                if kind_number(x, Some(acted), i) != ANIMATION {
                    continue;
                }
                let Kind::PlayAnimation(animation) = &x.kind else {
                    continue;
                };
                let t_clamped = t.clamp(x.start, x.stop.max(x.start));
                let link = (animation.link_to_movement, animation.link_distances.as_slice());
                if let Some((weight, clip_time)) = rules::player::held_animation_weight(
                    x.start,
                    x.stop,
                    animation.speed,
                    animation.start_offset,
                    link,
                    sample(x, 0, t_clamped),
                    t,
                ) {
                    out.push((i, weight, clip_time));
                }
            }
        }
        out
    }
}
