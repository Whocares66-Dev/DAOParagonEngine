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
                sample(x, 0, t),
                t,
            );
            if let Some((weight, clip_time)) = weighed {
                out.push((i, weight, clip_time));
            }
        }
        out
    }
}
