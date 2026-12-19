use super::sampling::sample;
use crate::conversation::cutscene::{ANIMATION, Playing, kind_number};
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::follower_ani_hack::{AniHackRow, AniHacks, FOLLOWER_ANI_HACK_TABLE};
use paragon_formats::cutscene::Kind;
use paragon_formats::gda;
use paragon_formats::m2da::{Named, Store};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Default)]
struct AnimNameIds(OnceLock<HashMap<String, i32>>);

/// The map 0x00C38E10 (core's [`AniHacks::load`]) from the install's table 289 and the list tables its rows name.
pub(in super::super) fn ani_hacks(install: &paragon_assets::Index) -> AniHacks {
    let tables = paragon_assets::GdaTables::of(install);
    ani_hacks_in(tables.store(install))
}

/// Reads table 289 and each row's `AllowedList` table through `GdaStore::FindTableByName` (0x004E0590) and
/// row-index iteration (`GetStringByIndices`), matching `EC::Cutscene::Actor::FindFollowerAniHackEntry` (0x007E2210).
fn ani_hacks_in(store: &Store) -> AniHacks {
    let Some(table) = store.find_table(FOLLOWER_ANI_HACK_TABLE) else {
        return AniHacks::default();
    };
    let col_tag = table.find_column(gda::hash("Tag"));
    let col_list = table.find_column(gda::hash("AllowedList"));
    let col_idle = table.find_column(gda::hash("IdleAnimation"));
    let animation = gda::hash("Animation");
    let rows = (0..table.row_count()).map(|row| AniHackRow {
        tag: table.string_at(row, col_tag),
        allowed_list: table.string_at(row, col_list),
        idle: table.string_at(row, col_idle),
    });
    AniHacks::load(rows, |list| match store.find_table_by_name(list) {
        Some(Named::Worksheet(_, sub)) => {
            let col = sub.find_column(animation);
            (0..sub.row_count()).filter_map(|row| sub.string_at(row, col)).collect()
        }
        Some(Named::File(sub)) => {
            let Some(col) = sub.find_column(animation) else {
                return Vec::new();
            };
            (0..sub.row_count()).filter_map(|row| sub.string(row, col)).collect()
        }
        None => Vec::new(),
    })
}

fn anim_name_ids_in<'a>(cache: &'a OnceLock<HashMap<String, i32>>, store: &Store) -> Option<&'a HashMap<String, i32>> {
    if let Some(map) = cache.get() {
        return Some(map);
    }
    let table = store.find_table(paragon_core::tables::TABLE_ANIMATIONS)?;
    let col = table.find_column(gda::hash("AnimName"));
    Some(cache.get_or_init(|| {
        paragon_core::animation::rows::load_anim_names((0..table.row_count()).filter_map(|row| {
            let id = table.int(row, 0)?;
            Some((id, table.string_at(row, col)))
        }))
    }))
}

/// An animation's row by its `AnimName` for a stripped follower's idle: the clip of the creature's own trees
/// (`ApplyFollowerAniHack` 0x007E3618 empties the actor's tree name +0x45C, so `AnimBase::PlayAnimationByName`
/// 0x00A5F860 falls back to `FindTreeNameForClip`).
pub(in super::super) fn idle_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    idle: &str,
) -> Option<String> {
    // Fetch both `Index::kept` entries sequentially so `GdaTables::of` is never called under `Index::kept`'s lock.
    let cache = install.kept(AnimNameIds::default);
    let tables = paragon_assets::GdaTables::of(install);
    let row = anim_name_ids_in(&cache.0, tables.store(install))?
        .get(&idle.to_ascii_lowercase())
        .copied()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};
    use std::sync::Arc;

    fn gda_table(columns: &[&str], rows: &[Vec<(i32, Option<&str>)>]) -> Arc<gda::Table> {
        let mut w = Writer::new("G2DA", "V0.2");
        let col = w.add_template(
            "colm",
            &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
        );
        let row_fields: Vec<Field> = columns
            .iter()
            .enumerate()
            .map(|(i, _)| {
                Field::scalar(
                    gda::FIRST_CELL + i as u32,
                    if i == 0 { Type::S32 } else { Type::String },
                )
            })
            .collect();
        let row = w.add_template("rows", &row_fields);
        let root = w.root(
            "gtop",
            &[Field::of_struct(10002, col, LIST), Field::of_struct(10003, row, LIST)],
        );
        for (at, (i, name)) in w
            .structs(root, 10002, columns.len())
            .into_iter()
            .zip(columns.iter().enumerate())
        {
            w.u32(at, 10001, gda::hash(name));
            w.u8(at, 10999, u8::from(i == 0));
        }
        for (at, cells) in w.structs(root, 10003, rows.len()).into_iter().zip(rows) {
            for (i, &(num, text)) in cells.iter().enumerate() {
                let label = gda::FIRST_CELL + i as u32;
                if let Some(text) = text {
                    w.string(at, label, text);
                } else {
                    w.i32(at, label, num);
                }
            }
        }
        Arc::new(gda::Table::parse(w.save()).unwrap())
    }

    fn text_row<'a>(id: i32, cols: &[&'a str]) -> Vec<(i32, Option<&'a str>)> {
        std::iter::once((id, None))
            .chain(cols.iter().map(|&s| (0, Some(s))))
            .collect()
    }

    /// `EC::Cutscene::Actor::FindFollowerAniHackEntry` (0x007E2210) resolves `AllowedList` via
    /// `GdaStore::FindTableByName` (trims `" \t"`, prefers worksheets over standalone files) and iterates rows by
    /// index, so a standalone file's duplicate Row IDs are preserved; a worksheet keeps one row per ID
    /// (`M2DA::InsertRowForId` 0x004EC910 answers -1 for an ID it has), so table 289's rows have their own IDs.
    #[test]
    fn ani_hacks_in_uses_find_table_by_name_trims_whitespace_and_reads_duplicate_ids_by_index() {
        let base = gda_table(
            &["ID", "Worksheet"],
            &[
                text_row(0, &["anim_base"]),
                text_row(FOLLOWER_ANI_HACK_TABLE, &["follower_ani_hack_tags"]),
                text_row(900, &["ws_list"]),
            ],
        );
        let tags = gda_table(
            &["ID", "Tag", "AllowedList", "IdleAnimation"],
            &[
                text_row(0, &["dog", " \tws_list\t ", "dog_idle"]),
                text_row(1, &["shale", " file_list ", "shale_idle"]),
            ],
        );
        let ws_list = gda_table(&["ID", "Animation"], &[text_row(0, &["from_worksheet"])]);
        let colliding_file = gda_table(&["ID", "Animation"], &[text_row(0, &["from_file_shadowed"])]);
        let file_list = gda_table(
            &["ID", "Animation"],
            &[
                text_row(0, &["first_dup"]),
                // Duplicate Row ID 0 in a standalone file must still be read by row index.
                text_row(0, &["second_dup"]),
            ],
        );
        let anims = gda_table(&["ID", "AnimName"], &[text_row(7, &[" \tpause\t "])]);

        let listing = [
            "m2da_base.gda",
            "anim_base.gda",
            "follower_ani_hack_tags.gda",
            "ws_list.gda",
        ];
        let mut store = Store::load(&listing, |name| match name {
            "m2da_base.gda" => Some(Arc::clone(&base)),
            "anim_base.gda" => Some(Arc::clone(&anims)),
            "follower_ani_hack_tags.gda" => Some(Arc::clone(&tags)),
            "ws_list.gda" => Some(Arc::clone(&ws_list)),
            _ => None,
        });
        store.load_files(&["ws_list.gda", "file_list.gda"], |name| match name {
            "ws_list.gda" => Some(Arc::clone(&colliding_file)),
            "file_list.gda" => Some(Arc::clone(&file_list)),
            _ => None,
        });

        let loaded = ani_hacks_in(&store);
        let dog = loaded.find_follower_ani_hack_entry(Some("dog")).expect("dog entry");
        assert_eq!(dog.idle, "dog_idle");
        assert!(dog.keeps("from_worksheet.ani"), "worksheet wins over standalone file");
        assert!(!dog.keeps("from_file_shadowed.ani"));

        let shale = loaded.find_follower_ani_hack_entry(Some("shale")).expect("shale entry");
        assert_eq!(shale.idle, "shale_idle");
        assert!(shale.keeps("first_dup.ani"));
        assert!(shale.keeps("second_dup.ani"), "duplicate row ID preserved by index");

        let cache = OnceLock::new();
        let ids = anim_name_ids_in(&cache, &store).expect("anim_base loaded");
        assert_eq!(ids.get("pause").copied(), Some(7));
        assert_eq!(ids.get("missing").copied(), None);
    }
}
