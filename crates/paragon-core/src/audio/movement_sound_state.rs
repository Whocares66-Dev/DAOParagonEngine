//! A creature's movement-sound state in its turn of the frame: `CCCreature::UpdateMovementSoundState` (0x006AD8F0),
//! which the creature's client update (`CCCreature::AIUpdate` 0x006BD4D0) calls past its throttle (CALL at 0x006BD53A),
//! before the clip events' hand-out (`DispatchAnimationEvents`, CALL at 0x006BD543) and the movement (slot 0x110, CALL
//! at 0x006BD55A); and the vegetation's rustle of a position change (`CCCreature::OnPositionChanged` 0x006B5EF0), which
//! the movement makes. The rules decide and draw here; what they choose to play is told to the host
//! ([`VegetationSound`], [`EmitterReverb`], [`World::tell`]), which plays it with what it holds (the mixer, the
//! emitters' sounds, the area's reverb regions).
//!
//! - [`update_movement_sound_state`]: `UpdateSoundEmitters` (0x006AA4D0), then the gait (+0x954,
//!   [`movement_sound_gait`]). In a conversation or a cutscene, a creature with an animation is at its animation's
//!   place, where, in an area, the cell's sound byte is read and the vegetation's rustle runs
//!   ([`update_vegetation_sound`]); then the reverb's countdown (+0xA04, [`EmitterReverbCountdown`]), one `rand()` of
//!   the CRT stream as it runs out, after which a creature in an area that is not the controlled one has both emitters
//!   take the reverb preset of the body emitter's place ([`EmitterReverb`]). The emitters' places themselves are the
//!   host's, which holds the models ([`crate::audio::emitters::body_emitter_at`],
//!   [`crate::audio::emitters::weapon_emitter_at`]).
//! - [`update_position_sound`]: `OnPositionChanged`'s part of it: in an area, the cell's sound byte at the new place, 0
//!   where the area has no grid, then the rustle at the creature's own place.
//!
//! The host runs both for each creature whose client update runs, in the client pass's order, the state's and then the
//! position's: a creature's draws of the CRT stream (a conversation's rustle, the reverb's countdown, a walk's rustle)
//! all come in its own turn, in that order, before the next creature's (#577).

use crate::audio::emitters::{EmitterReverbCountdown, body_emitter_at, emitters_take_reverb};
use crate::audio::materials::{sound_size, vegetation, vegetation_of};
use crate::game::creature_update::{Rustle, movement_sound_gait, should_play_movement_sound};
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// A creature's members its movement sounds keep, a component of its entity made at its first update: the gait
/// (+0x954), the rustle's place and threshold (+0x9F0, +0xA00), the reverb's countdown (+0xA04) and the sound byte of
/// the cell it was last found in (+0xB6C). Each begins as `CCCreature::InitMembers` (0x006B4070) sets it: the byte 0
/// (0x006B4143), the rustle at the origin with a threshold of 1 (0x006B42F2, 0x006B42F9, [`Rustle::default`]), the
/// countdown 0 (0x006B4304).
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MovementSoundState {
    /// The walk/run parameter of its footsteps and foley, 0 to 1 ([`movement_sound_gait`]).
    pub gait: f32,
    pub rustle: Rustle,
    pub reverb: EmitterReverbCountdown,
    /// The ground's sound byte under it (`GetCellData` 0x00A46870's sound out parameter): the low nibble the footstep
    /// surface, the high the vegetation (`GetVegetationSoundRow` 0x006A05A0, [`vegetation_of`]).
    pub surface: u8,
    /// The place its last position change was heard at ([`update_position_sound`]), none before the first: a place the
    /// host's steps wrote without a SetPosition call is heard at the creature's next turn where it differs.
    pub heard: Option<Vec3>,
}

/// The vegetation's rustle a creature made (`SoundManager::PlayOneShot(path, &position, false, null)`, CALL 0x006A5644
/// in `UpdateVegetationSound` 0x006A5510), told to the host ([`World::tell`]): the event `path` played once at `at`.
#[derive(Clone, Debug, PartialEq, bevy_ecs::message::Message)]
pub struct VegetationSound {
    pub creature: u32,
    pub path: String,
    pub at: Vec3,
}

/// A creature's two emitters to take the reverb preset of its body emitter's place `at`
/// (`CCArea::GetReverbPresetAtPoint` CALL 0x006AA776, then `SoundEmitter::SetReverbPresetName` on the body's emitter
/// and the weapon's, CALLs 0x006AA787 and 0x006AA796), told to the host ([`World::tell`]), which holds the area's
/// reverb regions and the emitters' sounds.
#[derive(Clone, Copy, Debug, PartialEq, bevy_ecs::message::Message)]
pub struct EmitterReverb {
    pub creature: u32,
    pub at: Vec3,
}

/// What the host holds of a creature for its movement sounds this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementSoundHost {
    /// Its place (+0x120) as the host holds it now.
    pub place: Vec3,
    /// Its animation's place (`AnimBase::GetPosition` 0x00A5D9B0, CALL at 0x006AA57B), none for a creature with no
    /// animation (`GetAnimation`, slot of +0x70, CALL at 0x006AA561, answering null).
    pub animation: Option<Vec3>,
    /// Its mover's state byte (+0xB20, `MovementController::SetState` 0x00A63800's), 0 for a creature with none.
    pub mover_state: u8,
}

impl World {
    /// The movement-sound state of the creature `id`, none before its first update and for an id naming no creature.
    pub fn movement_sound_state(&self, id: u32) -> Option<&MovementSoundState> {
        self.part(id)
    }
}

/// The creature's state taken to work on: its own, or the members' first values; none for an id naming no creature.
fn taken(world: &World, id: u32) -> Option<MovementSoundState> {
    world.creature(id)?;
    Some(world.part::<MovementSoundState>(id).copied().unwrap_or_default())
}

/// The state given back to the creature.
fn put(world: &mut World, id: u32, state: MovementSoundState) {
    if let Some(kept) = world.made_part(id, MovementSoundState::default) {
        *kept = state;
    }
}

/// The creature's area (`GetArea`, slot 0xA0): the area object its place names, none where it names no area.
fn area_of(world: &World, id: u32) -> Option<u32> {
    let area = world.place(id)?.area;
    world.get(area).filter(|a| a.kind == ObjectType::Area).map(|_| area)
}

/// `Pathfinding::World::GetCellData` (0x00A46870)'s sound out parameter at `at` in `area`: the byte of the cell the
/// point is in on the area's grid (`AreaGridMap::Find` by the location's area id), none where the area has no grid or a
/// grid of no rows or columns (0x00A4688B, 0x00A46891), the call's false.
fn cell_sound(world: &World, area: u32, at: Vec3) -> Option<u8> {
    world
        .walk_grid(area)
        .filter(|g| g.columns > 0 && g.rows > 0)
        .map(|g| g.sound_byte(Vec2::new(at.x, at.y)))
}

/// `CCCreature::UpdateVegetationSound` (0x006A5510) for the creature `id` at `position`, its state `state`: where its
/// movement sounds play (`Audio::ShouldPlayMovementSound` 0x007C4A80, CALL at 0x006A554D: its size, its model's level
/// and the game's mode) and its rustle is due over vegetation ([`Rustle::due`], the row from the byte its last cell
/// gave, `GetVegetationSoundRow` 0x006A05A0), the row is looked up under its size in sound_vegetation_type (table 0x9B,
/// its slot 0x20 at 0x006A5629) and the rustle renewed with one `rand()` of the world's CRT stream (CALL 0x006A5655),
/// whether a sound was found or not. A sound found is told ([`VegetationSound`]).
///
/// Left: the null rules (`g_rules`, tested at 0x006A55E5) and the table not found (`GdaStore::FindTable` CALL
/// 0x006A55F5, tested at 0x006A55FC), which end the call before the draw: the rules are there through play and the
/// install has the table.
fn update_vegetation_sound(
    world: &mut World,
    data: &dyn Data,
    id: u32,
    state: &mut MovementSoundState,
    position: Vec3,
) {
    // The distance and surface checks are independent of the size. Skip even the appearance
    // lookup when the creature cannot rustle.
    let row = vegetation_of(state.surface);
    if !state.rustle.due(position, row) {
        return;
    }
    let Some(model) = world.model_state(id) else {
        return;
    };
    let size = sound_size(data, model.appearance);
    if !should_play_movement_sound(
        &size,
        world.get_model_lod_level(id),
        world.game_mode_controller().mode(),
    ) {
        return;
    }
    if let Some(path) = vegetation(data, &size, row) {
        world.tell(VegetationSound {
            creature: id,
            path,
            at: position,
        });
    }
    state.rustle.rustled(position, world.random_mut().crt_rand());
}

/// `CCCreature::UpdateMovementSoundState` (0x006AD8F0) for the creature `id`, its client update's `dt` seconds, with
/// what the host holds of it ([`MovementSoundHost`]): `UpdateSoundEmitters` (CALL 0x006AD8FB), then the mover's state
/// copied (+0x958, 0x006AD906) and the gait stepped by it (the switch at 0x006AD914, [`movement_sound_gait`]).
///
/// `UpdateSoundEmitters` (0x006AA4D0), the rules' part of it:
/// - its place is its own (+0x120); in a conversation or a cutscene (`GameModeController::GetGameMode` CALL 0x006AA543,
///   4 or 5 at 0x006AA548 and 0x006AA54D) one with an animation is at the animation's place (0x006AA57B), and there, in
///   an area (`GetArea` CALL 0x006AA592), the cell's sound byte is read (`GetCellData` CALL 0x006AA5DE, kept only where
///   it is read, 0x006AA5EB) and the vegetation's rustle runs at that place (CALL 0x006AA5F8);
/// - the body emitter's place is that place raised by half the creature's height (0x006AA61C, [`body_emitter_at`]);
/// - the countdown loses `dt` (0x006AA6D8) and, once below 0, is drawn again from the CRT stream (`rand` CALL
///   0x006AA6FE), for every creature, before its area (`GetArea` CALL 0x006AA72F) and the controlled creature
///   (`GetControlledCreatureId` CALL 0x006AA747) are asked; for a creature in an area that is not the controlled one
///   both emitters take the preset of the body's place ([`EmitterReverb`], [`emitters_take_reverb`]).
///
/// The emitters' places, and the sounds they hold moved with them, are the host's (it holds the models and the main
/// hand's). Nothing for an id naming no creature.
pub fn update_movement_sound_state(world: &mut World, data: &dyn Data, id: u32, dt: f32, host: MovementSoundHost) {
    let Some(mut state) = taken(world, id) else {
        return;
    };
    let mut position = host.place;
    let in_conversation_or_cut = matches!(
        world.game_mode_controller().mode(),
        GameMode::Dialog | GameMode::Cutscene
    );
    if in_conversation_or_cut && let Some(animation) = host.animation {
        position = animation;
        if let Some(area) = area_of(world, id) {
            if let Some(byte) = cell_sound(world, area, position) {
                state.surface = byte; // 0x006AA5EB
            }
            update_vegetation_sound(world, data, id, &mut state, position); // 0x006AA5F8
        }
    }
    let height = crate::world::objects::get_height(world, data, id, true); // 0x006AA61C
    let body = body_emitter_at(position, Some(height));
    let random = world.random_mut();
    let ran_out = state.reverb.update(dt, || random.crt_rand()); // 0x006AA6FE
    let controlled = crate::game::party::selection::controlled(world.party_state()) == id; // 0x006AA747
    if ran_out && emitters_take_reverb(area_of(world, id).is_some(), controlled) {
        world.tell(EmitterReverb { creature: id, at: body }); // 0x006AA776
    }
    state.gait = movement_sound_gait(host.mover_state, state.gait, dt); // 0x006AD914
    put(world, id, state);
}

/// Sample the creature's new cell (0x006B6084) and update vegetation at its feet
/// (0x006B60F8). A missing grid gives surface zero, while no area keeps the old surface.
/// Placement calls this immediately. A drawn walk samples its unheard steps in client order.
pub fn update_position_sound(world: &mut World, data: &dyn Data, id: u32, place: Vec3) {
    let Some(mut state) = taken(world, id) else {
        return;
    };
    state.heard = Some(place);
    if let Some(area) = area_of(world, id) {
        state.surface = cell_sound(world, area, place).unwrap_or(0);
    }
    update_vegetation_sound(world, data, id, &mut state, place);
    put(world, id, state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::{Grid, WalkGrid};
    use std::sync::Arc;

    /// Fixture: the vegetation row of the grid's cells, and the event its row gives a creature of no listed size.
    const GRASS: i32 = 3;
    const RUSTLE: &str = "fx/veg/grass";
    /// Fixture: a cell's side in metres, and the grid's side in cells.
    const CELL: f32 = 2.0;
    const SIDE: i32 = 10;

    /// sound_vegetation_type's one row, under the size a creature with no apr_base cell reads ("Unknown").
    struct Tables;

    impl Data for Tables {
        fn m2da_string(&self, _: i32, column: &str, row: i32, file: &str) -> Option<String> {
            (file == "sound_vegetation_type" && row == GRASS && column.eq_ignore_ascii_case("Unknown"))
                .then(|| RUSTLE.to_owned())
        }
    }

    /// No placeable types: the test's area has no placeables.
    struct NoTypes;

    impl crate::world::objects::walk_patch::PlaceableTypes for NoTypes {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<crate::ai::pathfinding::placeable_patch::WalkPatch>>> {
            None
        }

        fn removed_when_dead(&self, _: i32) -> bool {
            false
        }
    }

    /// A world with an area whose grid is grass everywhere, and `count` creatures in it at the origin: (world, area,
    /// creatures).
    fn grassland(count: usize) -> (World, u32, Vec<u32>) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let cells = (SIDE * SIDE) as usize;
        let grid = WalkGrid::new(Grid {
            columns: SIDE,
            rows: SIDE,
            cell_size: CELL,
            padding: CELL / 2.0,
            cells: vec![0; cells],
            heights: vec![0; cells],
            sounds: vec![(GRASS << 4) as i8; cells],
            ..Grid::default()
        });
        w.set_walk_grid(area, grid, Arc::new(NoTypes));
        // Each sized as its template's read sizes it (`SizeFromAprBase` 0x00748A40): no row, 1.8 m.
        let creatures = (0..count)
            .map(|_| {
                let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
                crate::world::creature::appearance::size_from_apr_base(&mut w, &Tables, c);
                c
            })
            .collect();
        (w, area, creatures)
    }

    /// The host's view of a creature standing at `place`, with no animation and no mover.
    fn standing(place: Vec3) -> MovementSoundHost {
        MovementSoundHost {
            place,
            animation: None,
            mover_state: 0,
        }
    }

    /// Fixture: a place far enough from the origin that a creature's first rustle there is due (a squared distance past
    /// the first threshold of 1).
    const AWAY: Vec3 = Vec3::new(5.0, 5.0, 0.0);
    /// Fixture: a frame's seconds, which run out a countdown at 0 (0 itself is not below 0) and no drawn one (0.3 s and
    /// up).
    const FRAME: f32 = 0.016;

    /// Reject any equipment or footstep lookup during a rustle.
    struct Small;

    impl Data for Small {
        fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            panic!("unexpected material lookup {column}")
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            if table == 2 {
                assert_eq!(column, "Sound_Monster_Size");
                return Some(" Small\t".into());
            }
            assert_eq!((file, row, column), ("sound_vegetation_type", GRASS, "Small"));
            Some(RUSTLE.into())
        }
    }

    #[test]
    fn update_vegetation_sound_0x006a5510_a_refused_movement_sound_does_nothing() {
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        w.insert_model_level(c, crate::game::creature_update::MOVEMENT_SOUND_QUIET_LEVEL);
        let before = *w.random();
        update_position_sound(&mut w, &Small, c, AWAY);
        assert_eq!(w.movement_sound_state(c).unwrap().rustle, Rustle::default());
        assert_eq!(*w.random(), before);
        assert!(w.told::<VegetationSound>().is_empty());
    }

    #[test]
    fn update_vegetation_sound_0x006a5510_needs_the_squared_3d_distance_past_the_threshold() {
        let (mut w, _, creatures) = grassland(1);
        let mut state = MovementSoundState {
            surface: (GRASS << 4) as u8,
            ..Default::default()
        };
        let before = *w.random();
        for at in [Vec3::X, Vec3::new(0.5, 0.5, 0.0), Vec3::new(f32::NAN, 0.0, 0.0)] {
            update_vegetation_sound(&mut w, &Tables, creatures[0], &mut state, at);
            assert_eq!(state.rustle, Rustle::default());
        }
        assert_eq!(*w.random(), before);
        let at = Vec3::new(0.9, 0.0, 0.5);
        update_vegetation_sound(&mut w, &Tables, creatures[0], &mut state, at);
        assert_eq!(w.told::<VegetationSound>()[0].at, at);
    }

    #[test]
    fn update_vegetation_sound_0x006a5510_a_row_of_0_or_less_renews_nothing() {
        let (mut w, _, creatures) = grassland(1);
        let mut state = MovementSoundState::default();
        assert!(!state.rustle.due(AWAY, -1));
        let before = *w.random();
        update_vegetation_sound(&mut w, &Tables, creatures[0], &mut state, AWAY);
        assert_eq!(state.rustle, Rustle::default());
        assert_eq!(*w.random(), before);
        state.surface = (GRASS << 4) as u8;
        update_vegetation_sound(&mut w, &Tables, creatures[0], &mut state, AWAY);
        assert_eq!(w.told::<VegetationSound>()[0].at, AWAY);
    }

    #[test]
    fn update_vegetation_sound_0x006a5510_looks_the_row_up_and_answers_its_sound() {
        let (mut w, _, creatures) = grassland(1);
        update_position_sound(&mut w, &Small, creatures[0], AWAY);
        assert_eq!(w.told::<VegetationSound>()[0].path, RUSTLE);
    }

    #[test]
    fn update_vegetation_sound_0x006a5510_renews_with_one_draw_sound_or_not() {
        let (mut w, _, creatures) = grassland(1);
        for row in [GRASS, GRASS + 1] {
            let mut state = MovementSoundState {
                surface: (row << 4) as u8,
                ..Default::default()
            };
            let mut expected = *w.random();
            let draw = expected.crt_rand();
            update_vegetation_sound(&mut w, &Tables, creatures[0], &mut state, AWAY);
            assert_eq!(w.take_told::<VegetationSound>().len(), usize::from(row == GRASS));
            assert_eq!(*w.random(), expected);
            assert_eq!(state.rustle.last, AWAY);
            assert_eq!(state.rustle.threshold, (draw % 100) as f32 * 0.004 + 0.8);
        }
    }

    /// A frame's client update of each creature in turn, as the host runs it: the state's part with the frame's
    /// seconds, then the position's at `place`.
    fn turns(w: &mut World, creatures: &[u32], dt: f32, place: Vec3) {
        for &c in creatures {
            update_movement_sound_state(w, &Tables, c, dt, standing(place));
            update_position_sound(w, &Tables, c, place);
        }
    }

    /// When a frame's client pass runs two creatures that have just walked into grass, each with its reverb's countdown
    /// run out, the CRT stream shall be drawn in the creatures' order, each creature's draws in its own turn: the
    /// first's reverb countdown (`UpdateSoundEmitters` 0x006AA4D0, `rand` at 0x006AA6FE, from
    /// `UpdateMovementSoundState` at 0x006BD53A), then its rustle (`OnPositionChanged` 0x006B5EF0 from its movement,
    /// `UpdateVegetationSound` 0x006A5510, `rand` at 0x006A5655), then the second's two the same, so each takes the
    /// draws the exe gives it.
    #[test]
    fn a_frames_movement_sound_draws_are_each_creatures_in_its_turn_reverb_then_rustle() {
        let (mut w, _, creatures) = grassland(2);
        // CRT seed 1 yields 41, 18467, 6334, 26500, then 19169.
        w.random_mut().crt_srand(1);
        turns(&mut w, &creatures, FRAME, AWAY);
        let [first, second] = [creatures[0], creatures[1]].map(|c| *w.movement_sound_state(c).unwrap());
        assert_eq!(first.reverb.0, 0.382_000_03);
        assert_eq!(
            first.rustle,
            Rustle {
                last: AWAY,
                threshold: 67.0 * 0.004 + 0.8, // 18467 % 100, rounded at each operation
            }
        );
        assert_eq!(second.reverb.0, 0.368_000_03);
        assert_eq!(
            second.rustle,
            Rustle {
                last: AWAY,
                threshold: 0.8
            }
        );
        assert_eq!(w.random_mut().crt_rand(), 19169);
        let told: Vec<u32> = w.told::<VegetationSound>().iter().map(|s| s.creature).collect();
        assert_eq!(told, creatures, "each rustle told in its creature's turn");
    }

    /// In a conversation or a cutscene, `UpdateSoundEmitters` (0x006AA4D0) runs the rustle at the animation's place
    /// itself (0x006AA5F8), before the reverb's draw (0x006AA6FE): a creature with an animation, its countdown run out,
    /// draws its rustle and then its reverb in that order; in the explore mode the same creature draws only the reverb
    /// there.
    #[test]
    fn in_a_conversation_the_animations_rustle_comes_before_the_reverb() {
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
        let host = MovementSoundHost {
            animation: Some(AWAY),
            ..standing(Vec3::ZERO)
        };
        w.random_mut().crt_srand(1);
        update_movement_sound_state(&mut w, &Tables, c, FRAME, host);
        let state = *w.movement_sound_state(c).unwrap();
        // The first draw (41) belongs to vegetation, the second (18467) to reverb.
        assert_eq!(
            state.rustle,
            Rustle {
                last: AWAY,
                threshold: 0.964
            }
        );
        assert_eq!(state.reverb.0, 0.434_000_02);
        assert_eq!(w.random_mut().crt_rand(), 6334);
        assert_eq!(
            w.told::<VegetationSound>(),
            [VegetationSound {
                creature: c,
                path: RUSTLE.into(),
                at: AWAY
            }]
        );

        let (mut explore, _, creatures) = grassland(1);
        let mut stream = *explore.random();
        update_movement_sound_state(&mut explore, &Tables, creatures[0], FRAME, host);
        stream.crt_rand();
        assert_eq!(
            *explore.random(),
            stream,
            "the reverb's draw alone outside a conversation or a cut"
        );
        assert!(explore.told::<VegetationSound>().is_empty());
    }

    /// `UpdateSoundEmitters` (0x006AA6D8..0x006AA735) draws the countdown for every creature as it runs out and asks
    /// for the preset only of one in an area (0x006AA733) that is not the controlled one: the preset of the body
    /// emitter's place, the creature's raised by half its height (0x006AA61C); a countdown not run out draws nothing
    /// and asks nothing.
    #[test]
    fn the_reverb_is_asked_at_the_body_emitters_place_of_a_creature_in_an_area() {
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        update_movement_sound_state(&mut w, &Tables, c, FRAME, standing(AWAY));
        // No apr_base height (0x00748A40) gives 1.8 m, so the body is 0.9 m above ground.
        assert_eq!(
            w.take_told::<EmitterReverb>(),
            [EmitterReverb {
                creature: c,
                at: Vec3::new(5.0, 5.0, 0.9)
            }]
        );
        let after = *w.random();
        update_movement_sound_state(&mut w, &Tables, c, FRAME, standing(AWAY));
        assert_eq!(
            *w.random(),
            after,
            "a countdown drawn at 0.3 s or more not run out by a frame draws nothing"
        );
        assert!(w.told::<EmitterReverb>().is_empty());

        let mut nowhere = World::default();
        let c = nowhere.add(ObjectType::Creature, "c", "c", nowhere.module(), Vec3::ZERO);
        let mut stream = *nowhere.random();
        update_movement_sound_state(&mut nowhere, &Tables, c, FRAME, standing(AWAY));
        stream.crt_rand();
        assert_eq!(*nowhere.random(), stream, "drawn in no area too");
        assert!(nowhere.told::<EmitterReverb>().is_empty(), "but no preset asked");

        // 0x006AA747..0x006AA74C: the controlled creature (`GetControlledCreatureId`, the selection's first) draws and
        // asks nothing of the area's reverb.
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        crate::game::party::selection::set_selection(&mut w, c, false);
        let mut stream = *w.random();
        update_movement_sound_state(&mut w, &Tables, c, FRAME, standing(AWAY));
        stream.crt_rand();
        assert_eq!(
            *w.random(),
            stream,
            "the controlled creature's countdown drawn all the same"
        );
        assert!(w.told::<EmitterReverb>().is_empty(), "and no preset asked of it");
    }

    /// `CCObject::SetPosition` (0x00695540) runs `OnPositionChanged` (0x006B5EF0) inside the call, and its rustle
    /// (`UpdateVegetationSound`, CALL 0x006B60F8) hears every change: a creature moved into grass and back before its
    /// next turn has rustled at each place.
    #[test]
    fn out_and_back_rustles_between_turns() {
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        crate::world::placement::set_position(&mut w, &Tables, c, AWAY, false);
        crate::world::placement::set_position(&mut w, &Tables, c, Vec3::ZERO, false);
        let heard: Vec<Vec3> = w.take_told::<VegetationSound>().iter().map(|s| s.at).collect();
        assert_eq!(heard, [AWAY, Vec3::ZERO]);
    }

    /// `OnPositionChanged` (0x006B5EF0) reads the cell under the new place (0x006B6084) and rustles there (0x006B60F8):
    /// a creature that has not moved past its threshold since its last rustle neither draws nor plays, and one on bare
    /// ground (row 0) neither, its threshold kept.
    #[test]
    fn a_position_change_rustles_only_past_the_threshold_and_over_vegetation() {
        let (mut w, area, creatures) = grassland(1);
        let c = creatures[0];
        crate::world::placement::set_position(&mut w, &Tables, c, AWAY, false);
        let once = *w.random();
        let near = Vec3::new(AWAY.x + 0.1, AWAY.y, 0.0);
        crate::world::placement::set_position(&mut w, &Tables, c, near, false);
        assert_eq!(*w.random(), once, "within the threshold: no draw");
        assert_eq!(w.take_told::<VegetationSound>().len(), 1);

        let cells = (SIDE * SIDE) as usize;
        let bare = WalkGrid::new(Grid {
            columns: SIDE,
            rows: SIDE,
            cell_size: CELL,
            padding: CELL / 2.0,
            cells: vec![0; cells],
            heights: vec![0; cells],
            sounds: vec![0; cells],
            ..Grid::default()
        });
        w.set_walk_grid(area, bare, Arc::new(NoTypes));
        let before = *w.movement_sound_state(c).unwrap();
        crate::world::placement::set_position(&mut w, &Tables, c, Vec3::ZERO, false);
        assert_eq!(*w.random(), once, "bare ground: no draw");
        assert_eq!(w.movement_sound_state(c).unwrap().rustle, before.rustle);
        assert!(w.told::<VegetationSound>().is_empty());
    }

    /// `UpdateMovementSoundState` (0x006AD8F0) steps the gait by the mover's state after the emitters, with the
    /// update's seconds: a run builds it up.
    #[test]
    fn the_gait_is_stepped_by_the_movers_state_in_the_turn() {
        let (mut w, _, creatures) = grassland(1);
        let c = creatures[0];
        let running = MovementSoundHost {
            mover_state: 2,
            ..standing(Vec3::ZERO)
        };
        update_movement_sound_state(&mut w, &Tables, c, 0.25, running);
        assert_eq!(w.movement_sound_state(c).unwrap().gait, 0.25);
        assert_eq!(
            w.movement_sound_state(c).unwrap().surface,
            0,
            "no cell read outside a conversation or a cut"
        );
    }
}
