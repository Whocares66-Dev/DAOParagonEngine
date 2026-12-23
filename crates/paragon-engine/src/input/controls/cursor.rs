//! The scheduled cursor pick and the changes it makes to the cursor and highlighted objects.

use super::picking::cursor_pick;
use super::{Creatures, PickScene, Pointer};
use crate::movement::ground::Ground;
use crate::movement::walkgrid::SceneOf;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::input::pick::Picked;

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
    controller: Option<Res<'w, crate::input::controller::ControllerState>>,
}

/// The cursor's writes, after the core pick's read-only world access ends.
#[derive(SystemParam)]
pub struct CursorWrites<'w> {
    under: ResMut<'w, UnderCursor>,
    last: ResMut<'w, LastPick>,
    kinds: ResMut<'w, paragon_core::input::pick::RecordKinds>,
}

/// Part of `GameModeExplore::UpdateCursor` (0x0070F270): the host's ray cast and pick, then core's `update_cursor`
/// ([`UnderCursor`]). At most 15 times a second, as the mode's update's countdown
/// lets it ([`paragon_core::input::cursor::PickCountdowns`]: +0x6E4, 0x0071302D..0x007130A6, the explore and combat
/// modes' each their own), by the mode's seconds, which run while the game is paused (the frame clock,
/// [`crate::frame::Frame`]: a paused move order needs the pick, #519), at every frame while an ability is aimed, and on
/// the frame after one with no pointer in the window. Between runs the last answer stands, and so do the cursor shape's
/// and the look-at hover's (their own dt is the frame's: INFERRED, that `UpdateCursorShape` is called every frame).
/// The pick reads the scene in parallel; its resulting writes are applied together, and the highlight is core's
/// `update_highlighted_object` on the cursor object.
pub fn update_cursor(
    mut frame: Option<CursorFrame>,
    mut access: ParamSet<((&World, Res<LastPick>), CursorWrites)>,
    mut commands: Commands,
) {
    let Some(f) = &mut frame else { return };
    let (found, kept, kinds, highlight) = {
        let (world, last_pick) = access.p0();
        let w = paragon_core::world::World::from_ecs(world);
        // `AxisPair(CursorPosition)` (input 0x2B, 0x0071308F): -1 on both with the cursor held or out of the client
        // area.
        let point = f
            .inputs
            .axis_pair(paragon_core::input::tables::NumberedInput::CursorPosition);
        let aiming = f.scene.aiming();
        let gamepad_aiming = aiming
            && f.controller
                .as_deref()
                .is_some_and(crate::input::controller::ControllerState::is_gamepad);
        let dt = f.time.delta_secs();
        let mode = f.mode.mode();
        if !gamepad_aiming && !f.countdown.of(mode).explore_update(dt, aiming, point) {
            return;
        }
        // CanMoveTo's mover: the controlled creature's safe-location probe (its movement parameters' +4 and the other
        // creatures' controllers), read from the world and the install's tables.
        let controlled = paragon_core::game::party::selection::controlled(&f.party);
        // The id the pick keeps ([`LastPick`]), where this pick set it.
        let (mut kept, mut kinds) = (None, None);
        let active_camera = f.cameras.iter().find(|(c, _)| c.is_active);
        let picked = 'pick: {
            // The pick answers nothing with the pointer over the interface (MouseOverInterface, 0x0070EAAC).
            // In Gamepad AoE aiming mode the hidden mouse pointer is ignored in favor of camera-center aiming.
            if !gamepad_aiming && f.over.over {
                break 'pick Picked::Nothing;
            }
            kept = Some(None); // a pick of no records (no pointer or camera: 0x0070B590) clears it (0x0070EDF2)
            let cursor = if gamepad_aiming {
                let Some(center) = f.pointer.center() else {
                    break 'pick Picked::Nothing;
                };
                center
            } else {
                // `CastCursorRay` (0x0070B590): the ray is cast from `AxisPair(CursorPosition)` (input 0x2B,
                // 0x00892670), the window's pixels as ints; a negative one casts nothing (core
                // `input::cursor::cast_cursor_ray`). The point is -1 on both with the cursor held or out of the
                // client area (`OnWindowMessage` 0x00414970, `bindings::held_cursor_point`).
                let (x, y) = point;
                if f.pointer.physical().is_none() || !paragon_core::input::cursor::cast_cursor_ray(point) {
                    break 'pick Picked::Nothing;
                }
                f.pointer.logical(x, y)
            };
            let Some((camera, eye)) = active_camera else {
                break 'pick Picked::Nothing;
            };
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
        // In Gamepad AoE targeting mode, guarantee a valid ground point along the camera's forward aim even when
        // screen-center hits a creature that a ground-only AoE cannot lock onto, or hits sky/walls (`Picked::Nothing`).
        let picked = if gamepad_aiming && let Some(aim) = w.input().aim.aim() {
            match picked {
                Picked::Object(id) if !paragon_core::gui::explore_targeting::valid_target(w, id, aim.target_type) => {
                    w.place(id).map_or(Picked::Nothing, |p| Picked::Ground {
                        walkable: true,
                        at: [p.position.x, p.position.y, p.position.z],
                    })
                }
                Picked::Nothing => gamepad_fallback_aim_point(w, controlled, aim.reach, active_camera.map(|(_, e)| e)),
                other => other,
            }
        } else {
            picked
        };
        // `UpdateCursor`'s rule (core `input::pick::update_cursor`): the portrait's creature over the pick, the pick's
        // ground judged by CanMoveTo. The attribute's id is the object as it stands: the exe does not look it up
        // (0x0070F2C0).
        let mover = w.get(controlled).is_some();
        let grid = crate::movement::walk::shown_grid_in(world);
        let targeted_player = if gamepad_aiming { None } else { f.over.targeted_player };
        let (picked, can_move) = paragon_core::input::pick::update_cursor(targeted_player, picked, |at, byte| {
            can_move_to(byte, mover, at, grid, f.scene.scene(), || {
                let tables = crate::scripting::install_data::InstallData::new(&f.install.0, None);
                paragon_core::world::placement::safe_probe(w, &tables, controlled, false)
            })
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
        let highlight = mode.is_explore_or_combat().then(|| found.object());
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
    // `UpdateHighlightedObject` (0x0070D6E0), right on the pick (0x00713071): core's rule, on the cursor object.
    if let Some(cursor) = highlight {
        commands.queue(move |world: &mut World| {
            paragon_core::input::pick::update_highlighted_object(
                paragon_core::world::World::from_ecs_mut(world),
                cursor,
            );
        });
    }
}

/// Fallback ground aim point in front of `caster` along the camera's (or caster's) horizontal forward vector
/// when screen-center raycast during Gamepad AoE targeting misses walkable terrain (e.g. pitched toward sky/wall).
fn gamepad_fallback_aim_point(
    w: &paragon_core::world::World,
    caster: u32,
    reach: f32,
    eye: Option<&GlobalTransform>,
) -> Picked {
    let Some(place) = w.place(caster) else {
        return Picked::Nothing;
    };
    let cam_fwd = eye
        .map(|t| {
            let fwd_game = crate::coords::to_game(*t.forward());
            Vec2::new(fwd_game.x, fwd_game.y)
        })
        .filter(|v| v.length_squared() > 1e-4)
        .map(Vec2::normalize);
    let hero_fwd = Vec2::new(place.orientation.x, place.orientation.y);
    let dir = cam_fwd.unwrap_or_else(|| {
        if hero_fwd.length_squared() > 1e-4 {
            hero_fwd.normalize()
        } else {
            Vec2::Y
        }
    });
    let dist = (if reach > 0.5 { reach } else { 6.0 }).clamp(2.5, 8.0) * 0.6;
    Picked::Ground {
        walkable: true,
        at: [
            place.position.x + dir.x * dist,
            place.position.y + dir.y * dist,
            place.position.z,
        ],
    }
}

/// `GameModeExplore::CanMoveTo` (0x0070C840) for the pick's ground record: the record is ground (kind 1) and its
/// walkable byte (+0x18) set, the party and a controlled creature with its area and movement exist, and
/// `CCArea::IsLocationSafe` (0x0073DE70, creatureCheck 0) passes for the controlled creature's movement: the grid's
/// IsFree at the point ([`paragon_core::ai::pathfinding::grid::WalkGrid::is_location_safe_in`], the mover's radius half its movement parameters'
/// +4) and the ray across its footprint over the level's shapes and the other creatures' controllers. A level with no
/// walk grid has no IsFree to fail.
fn can_move_to(
    walkable_byte: bool,
    mover_exists: bool,
    at: [f32; 3],
    grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
    ground: Option<&Ground>,
    probe: impl FnOnce() -> paragon_core::world::placement::SafeProbe,
) -> bool {
    walkable_byte
        && mover_exists
        && grid.is_none_or(|g| {
            g.is_location_safe_in(
                Some(&SceneOf(ground)),
                paragon_core::math::Vec3::from_array(at),
                &probe(),
            )
        })
}
#[cfg(test)]
mod tests {
    use super::super::with_hero;
    use super::*;
    use crate::vector::ToCore;
    use paragon_core::world::state::object::ObjectType;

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
        let ground = Ground::empty();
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
                can_move_to(byte, mover, at, Some(&grid), Some(&ground), || probe.clone()),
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
        let ground = Ground::empty();
        assert!(!can_move_to(true, true, free, Some(&grid), None, || probe.clone()));
        assert!(can_move_to(true, true, free, Some(&grid), Some(&ground), || probe.clone()));
        let with_disc = paragon_core::world::placement::SafeProbe {
            discs: vec![paragon_core::world::placement::Disc {
                id: other,
                centre: paragon_core::math::Vec2::new(free[0], free[1]),
                radius: 0.5,
            }],
            ..probe
        };
        assert!(!can_move_to(true, true, free, Some(&grid), Some(&ground), || with_disc));
    }
}
