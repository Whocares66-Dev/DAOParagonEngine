//! The scheduled cursor pick and the changes it makes to the cursor and highlighted objects.

use super::picking::cursor_pick;
use super::{Creatures, PickScene, Pointer};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::Interface;
use paragon_core::input::pick::Picked;
use paragon_core::world::state::object::{ObjectType, model_state::ModelState};

/// What is under the cursor this frame (`GameModeExplore::UpdateCursor` 0x0070F270, ID 16280, each frame from the
/// mode's update 0x00712F90 at 0x0071306A): the cursor object (explore +0xCC), with no record, else the ground record
/// (+0xD0) with its own walkable byte (+0x18) and whether `GameModeExplore::CanMoveTo` (0x0070C840) lets it be walked
/// to (+0xD4). The attribute `GUITargetedPlayer`
/// (0x00C35FF0), a portrait's rollover, stands for the object when neither 0 nor -1 (0x0070F2A2-0x0070F2C0). The pick
/// answers nothing over the interface (0x0070EAAC). Read by the act button's release, the cursor's shape (cursor.rs)
/// and the hover's glow (glow.rs).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub enum UnderCursor {
    #[default]
    Nothing,
    Object(u32),
    /// The ground met, in the game's axes, the record's walkable byte, and `CanMoveTo`'s answer for it.
    Ground {
        at: Vec3,
        walkable: bool,
        can_move: bool,
    },
}

impl UnderCursor {
    /// The cursor object (explore +0xCC), a portrait's creature among them.
    pub fn object(self) -> Option<u32> {
        match self {
            Self::Object(id) => Some(id),
            _ => None,
        }
    }

    /// The ground record's point and the ground's walkable flag (+0xD4, `CanMoveTo`'s answer).
    pub fn ground(self) -> Option<(Vec3, bool)> {
        match self {
            Self::Ground { at, can_move, .. } => Some((at, can_move)),
            _ => None,
        }
    }
}

/// The id the pick keeps from one pick to the next (`GameModeExplore` +0x6E8, -1 for none; core's `pick` says what
/// writes it): of two living creatures whose selection actors the ray meets, the one the last pick took stays picked.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPick(pub Option<u32>);

/// The mode's update's pick ([`update_cursor`]), after the frame's click messages (`EclipseGame::Update` 0x00412EB0:
/// the input's dispatch, then `FrameUpdate`, whose mode update calls `UpdateCursor` 0x0070F270): a click acts on the
/// pick the last update made.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pick;

/// What the pick reads of the app, and the countdown it keeps between its runs.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CursorFrame<'w, 's> {
    time: Res<'w, Time<crate::frame::Frame>>,
    mode: Res<'w, GameModeController>,
    party: Res<'w, PartyData>,
    countdown: Local<'s, paragon_core::input::cursor::PickCountdowns>,
    pointer: Pointer<'w, 's>,
    inputs: Res<'w, crate::input::Inputs>,
    over: Res<'w, crate::ui::hud::PointerOverGui>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: Creatures<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    scene: PickScene<'w, 's>,
}

/// The cursor and highlight writes, after the core pick's read-only world access ends.
#[derive(SystemParam)]
pub struct CursorWrites<'w, 's> {
    under: ResMut<'w, UnderCursor>,
    last: ResMut<'w, LastPick>,
    kinds: ResMut<'w, paragon_core::input::pick::RecordKinds>,
    interface: Option<ResMut<'w, Interface>>,
    models: Query<'w, 's, &'static mut ModelState>,
}

/// Part of `GameModeExplore::UpdateCursor` (0x0070F270): the host's ray cast and pick, then core's `update_cursor`
/// ([`UnderCursor`]). At most 15 times a second, as the mode's update's countdown
/// lets it ([`paragon_core::input::cursor::PickCountdowns`]: +0x6E4, 0x0071302D..0x007130A6, the explore and combat
/// modes' each their own), by the mode's seconds, which run while the game is paused (the frame clock,
/// [`crate::frame::Frame`]: a paused move order needs the pick, #519), at every frame while an ability is aimed, and on
/// the frame after one with no pointer in the window. Between runs the last answer stands, and so do the cursor shape's
/// and the look-at hover's (their own dt is the frame's: INFERRED, that `UpdateCursorShape` is called every frame).
/// The pick reads the scene in parallel; its resulting cursor and highlight writes are applied together.
pub fn update_cursor(
    mut frame: Option<CursorFrame>,
    mut access: ParamSet<((&World, Res<LastPick>, Res<Interface>), CursorWrites)>,
) {
    let Some(f) = &mut frame else { return };
    let (found, kept, kinds, highlight) = {
        let (world, last_pick, interface) = access.p0();
        let w = paragon_core::world::World::from_ecs(world);
        // `AxisPair(CursorPosition)` (input 0x2B, 0x0071308F): -1 on both with the cursor held or out of the client
        // area.
        let point = f
            .inputs
            .axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
        let aiming = f.scene.aiming();
        let dt = f.time.delta_secs();
        let mode = f.mode.mode();
        if !f.countdown.of(mode).explore_update(dt, aiming, point) {
            return;
        }
        // CanMoveTo's mover: the controlled creature's safe-location probe (its movement parameters' +4 and the other
        // creatures' controllers), read from the world and the install's tables.
        let controlled = paragon_core::game::party::selection::controlled(&f.party);
        // The id the pick keeps ([`LastPick`]), where this pick set it.
        let (mut kept, mut kinds) = (None, None);
        let picked = 'pick: {
            // The pick answers nothing with the pointer over the interface (MouseOverInterface, 0x0070EAAC).
            if f.over.over {
                break 'pick Picked::Nothing;
            }
            kept = Some(None); // a pick of no records (no pointer or camera: 0x0070B590) clears it (0x0070EDF2)
            // `CastCursorRay` (0x0070B590): the ray is cast from `AxisPair(CursorPosition)` (input 0x2B, 0x00892670),
            // the window's pixels as ints; a negative one casts nothing (core `input::cursor::cast_cursor_ray`). The
            // point is -1 on both with the cursor held or out of the client area (`OnWindowMessage` 0x00414970,
            // `bindings::held_cursor_point`).
            let (x, y) = point;
            let (true, Some((camera, eye))) = (
                f.pointer.physical().is_some() && paragon_core::input::cursor::cast_cursor_ray(point),
                f.cameras.iter().find(|(c, _)| c.is_active),
            ) else {
                break 'pick Picked::Nothing;
            };
            let cursor = f.pointer.logical(x, y);
            let Some(cast) =
                crate::camera::projection::cursor_segment(camera, eye, cursor, f.scene.aspect.0, *f.scene.clip)
            else {
                break 'pick Picked::Nothing;
            };
            // With no scene in reach the pick has no records: no object and no ground (0x0070EB21 -> 0x0070EDF2), so
            // nothing is under the cursor and a click finds nowhere to walk (clicks.rs). No walk grid, mesh or terrain
            // is asked in its place.
            let Some(collision) = f.scene.scene() else {
                break 'pick Picked::Nothing;
            };
            let mut last = last_pick.0;
            let mut records = *world.resource::<paragon_core::input::pick::RecordKinds>();
            let picked = cursor_pick(
                w,
                &f.install.0,
                cast,
                &mut last,
                &mut records,
                collision,
                &f.scene,
                &f.creatures,
                None,
            );
            kept = Some(last);
            kinds = Some(records);
            picked
        };
        // `UpdateCursor`'s rule (core `input::pick::update_cursor`): the portrait's creature over the pick, the pick's
        // ground judged by CanMoveTo. The attribute's id is the object as it stands: the exe does not look it up
        // (0x0070F2C0).
        let mover = w.get(controlled).is_some();
        let grid = crate::movement::walk::shown_grid_in(world);
        let (picked, can_move) =
            paragon_core::input::pick::update_cursor(f.over.targeted_player, picked, |at, byte| {
                if !byte || !mover {
                    return false;
                }
                let tables = crate::scripting::install_data::InstallData::new(&f.install.0, None);
                let probe = paragon_core::world::placement::safe_probe(w, &tables, controlled, false);
                can_move_to(byte, mover, at, &probe, grid)
            });
        let found = match picked {
            Picked::Object(target) => UnderCursor::Object(target),
            Picked::Ground { walkable, at } => UnderCursor::Ground {
                at: Vec3::from(at),
                walkable,
                can_move,
            },
            Picked::Nothing => UnderCursor::Nothing,
        };
        // UpdateHighlightedObject (0x0070D6E0) resolves each id first. If both are missing, keep the stored id.
        let highlight = if mode.is_explore_or_combat() {
            let old = interface.highlighted_object.filter(|&id| w.get(id).is_some());
            let new = found.object().filter(|&id| w.get(id).is_some());
            (old != new).then(|| {
                (
                    old.map_or([None; 2], |id| highlighted_models(w, id)),
                    new.map_or([None; 2], |id| highlighted_models(w, id)),
                    new,
                )
            })
        } else {
            None
        };
        (found, kept, kinds, highlight)
    };
    let mut write = access.p1();
    if let Some(kept) = kept {
        write.last.set_if_neq(LastPick(kept));
    }
    if let Some(kinds) = kinds {
        write.kinds.set_if_neq(kinds);
    }
    write.under.set_if_neq(found);
    if let Some((old, new, id)) = highlight {
        for (entities, highlighted) in [(old, false), (new, true)] {
            for entity in entities.into_iter().flatten() {
                if let Ok(mut model) = write.models.get_mut(entity) {
                    model.highlighted = highlighted;
                }
            }
        }
        if let Some(interface) = &mut write.interface {
            interface.highlighted_object = id;
        }
    }
}

/// The object's highlight also goes to its recorded body bag if the object has a model and the bag still exists.
fn highlighted_models(w: &paragon_core::world::World, id: u32) -> [Option<Entity>; 2] {
    let entity = w.entity_of(id).filter(|_| w.model_state(id).is_some());
    let bag = entity
        .filter(|_| w.get(id).is_some_and(|o| o.kind == ObjectType::Creature))
        .and_then(|_| w.creature(id))
        .map(|c| {
            c.corpse
                .body_bag
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID)
        })
        .filter(|&bag| {
            w.get(bag).is_some_and(|o| o.kind == ObjectType::Placeable)
                && w.placeable(bag).is_some_and(|p| p.container.is_body_bag != 0)
        })
        .and_then(|bag| w.entity_of(bag));
    [entity, bag]
}

/// `GameModeExplore::CanMoveTo` (0x0070C840) for the pick's ground record: the record is ground (kind 1) and its
/// walkable byte (+0x18) set, the party and a controlled creature with its area and movement exist, and
/// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) passes for the controlled creature's movement: the grid's
/// IsFree at the point ([`crate::movement::walk::is_location_safe`], the mover's radius half its movement parameters'
/// +4) and the ray across its footprint over the level's shapes and the other creatures' controllers. A level with no
/// walk grid has no IsFree to fail.
fn can_move_to(
    walkable_byte: bool,
    mover_exists: bool,
    at: [f32; 3],
    probe: &paragon_core::world::placement::SafeProbe,
    grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
) -> bool {
    walkable_byte
        && mover_exists
        && grid.is_none_or(|g| crate::movement::walk::safe_location::is_location_safe(g, at, probe))
}
#[cfg(test)]
mod tests {
    use super::super::with_hero;
    use super::*;
    use crate::vector::ToCore;

    /// A 10 by 10 grid with one blocked cell (kind 9), a free spot, the blocked cell's spot, and a mover's probe of
    /// half 0.35.
    fn can_move_to_fixture() -> (
        paragon_core::ai::pathfinding::grid::WalkGrid,
        [f32; 3],
        [f32; 3],
        paragon_core::world::placement::SafeProbe,
    ) {
        let mut bytes = vec![0u8; 100];
        bytes[5 * 10 + 5] = 9;
        let grid = crate::movement::walkgrid::tests::test_grid(bytes, 10);
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.35,
            ..Default::default()
        };
        (grid, [1.25, 1.25, 0.0], [2.75, 2.75, 0.0], probe)
    }

    /// `GameModeExplore::CanMoveTo` 0x0070C840, row by row.
    #[test]
    fn can_move_to_0x0070c840_takes_a_safe_spot_with_its_byte_and_a_mover() {
        let (grid, free, blocked, probe) = can_move_to_fixture();
        let rows = [
            // 0x0070C859 -> 0x0070C8ED: a ground record with its walkable byte (+0x18) clear is refused, though the
            // spot is free.
            (false, true, free, false),
            // 0x0070C89F -> 0x0070C8ED: with no controlled creature the ground is refused, though the byte is set and
            // the spot free.
            (true, false, free, false),
            // 0x0070C8D5, 0x0070C8E3: IsLocationSafe answering 0 refuses: a spot on a blocked cell fails IsFree though
            // the record's byte is set and the mover exists.
            (true, true, blocked, false),
            // 0x0070C8E6: the byte set, a mover, and a free spot with a clear ray answer 1.
            (true, true, free, true),
        ];
        for (byte, mover, at, expected) in rows {
            assert_eq!(
                can_move_to(byte, mover, at, &probe, Some(&grid)),
                expected,
                "{byte} {mover} {at:?}"
            );
        }
    }

    /// PUSH 0 at 0x0070C8CB: IsLocationSafe is asked with creatureCheck 0. The controlled creature's probe carries no
    /// creature discs though another creature stands at the spot, and so the spot is taken; a disc there, which
    /// creatureCheck 1 would test (0x0073D780), would refuse it.
    #[test]
    fn can_move_to_0x0070c840_asks_is_location_safe_without_the_creature_check() {
        let (grid, free, _, probe) = can_move_to_fixture();
        let (mut w, hero, area) = with_hero();
        let other = w.add(
            ObjectType::Creature,
            "other",
            "other",
            area,
            Vec3::from_array(free).core(),
        );
        w.activity_mut(other).unwrap().active = true;
        assert!(
            paragon_core::world::placement::safe_probe(&w, &paragon_core::game::NoTables, hero, false)
                .discs
                .is_empty()
        );
        assert!(can_move_to(true, true, free, &probe, Some(&grid)));
        let with_disc = paragon_core::world::placement::SafeProbe {
            discs: vec![paragon_core::world::placement::Disc {
                id: other,
                centre: paragon_core::math::Vec2::new(free[0], free[1]),
                radius: 0.5,
            }],
            ..probe
        };
        assert!(!can_move_to(true, true, free, &with_disc, Some(&grid)));
    }
}
