//! The data the game's rules ask of their host (core's `paragon_core::world::game::Data`), as the running game answers
//! it. The install's files are paragon-data's reading (`paragon_data::install_data::InstallData`: the data tables, the
//! talk tables, the templates, and cached projectile model boxes); [`InstallData`] here wraps that reader and adds
//! what only the app holds: the level being played (sight, the ground's height, the walk grid's free spots and safe
//! locations) and the player's DragonAge.ini (ui/options.rs).
//!
//! In the file's order: `InstallData`; the calls that give a rule the data with no script running (a save's restore, a
//! placeable's items, a body bag); and the trait, first the install's answers handed on to paragon-data's reader, then
//! the running game's own.

use bevy::log::info;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::world::World;
use paragon_core::world::game::Data;

/// Core's data for the running game: the install's files (`files`, paragon-data's reader) and, in the trait's own
/// methods below, the level being played.
pub(crate) struct InstallData<'a> {
    files: paragon_data::install_data::InstallData<'a>,
    /// The install itself, for what is read of a creature's own clips ([`Data::row_root_clip`]).
    install: &'a paragon_assets::Index,
    /// The game's talk tables, shared with the app's resource, for the order a leader's gender gives them
    /// ([`Data::set_talk_gender`]); none where the caller holds none.
    talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
}

/// Functions over the world with the install's data tables and no scripts: what the host's own work
/// (a save's restore) needs to ask the game's tables.
pub fn with_install_data<T>(
    world: &mut World,
    install: &paragon_assets::Index,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let data = InstallData::new(install, None);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.tables = &data;
    let answer = call(&mut functions);
    for line in functions.game.take_printed() {
        info!("script: {line}");
    }
    answer
}

/// A dead creature's lootable body bag ([`paragon_core::game::items::loot::lootable_body_bag`]) with the install's
/// state controllers.
pub(crate) fn lootable_body_bag(world: &World, install: &paragon_assets::Index, creature: u32) -> Option<u32> {
    let data = InstallData::new(install, None);
    paragon_core::game::items::loot::lootable_body_bag(world, &data, creature)
}

impl<'a> InstallData<'a> {
    pub(crate) fn new(
        install: &'a paragon_assets::Index,
        talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    ) -> Self {
        Self {
            files: paragon_data::install_data::InstallData::new(install, talks.map(std::ops::Deref::deref)),
            install,
            talks,
        }
    }

    /// The data of the install a world holds (`crate::world::level::Install::of`), none before it is read; core's
    /// rules take it through [`as_data`].
    pub(crate) fn of(install: Option<&'a paragon_assets::Index>) -> Option<Self> {
        install.map(|install| Self::new(install, None))
    }
}

/// An install's data where there is one ([`InstallData::of`]), as core's rules take it.
pub(crate) fn as_data<'d>(data: Option<&'d InstallData<'_>>) -> Option<&'d dyn Data> {
    data.map(|d| d as &dyn Data)
}

// The script host and ModTables must expose the same installed table reads,
// including raw cell types, hashed columns, row enumeration and talk strings.
macro_rules! forward_tables {
    ($($reader:tt)+) => {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            self.$($reader)+.m2da_int(table, column, row, file)
        }

        fn m2da_bool(&self, table: i32, column: &str, row: i32) -> Option<bool> {
            self.$($reader)+.m2da_bool(table, column, row)
        }

        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            self.$($reader)+.m2da_float(table, column, row, file)
        }

        fn m2da_cell_is_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<bool> {
            self.$($reader)+.m2da_cell_is_float(table, column, row, file)
        }

        fn m2da_cell_is_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<bool> {
            self.$($reader)+.m2da_cell_is_float_hashed(table, column_hash, row)
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            self.$($reader)+.m2da_string(table, column, row, file)
        }

        fn string(&self, id: i32) -> Option<String> {
            self.$($reader)+.string(id)
        }

        fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
            self.$($reader)+.m2da_rows(table, file)
        }

        fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
            self.$($reader)+.m2da_row_id(table, index, file)
        }

        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            self.$($reader)+.m2da_int_hashed(table, column_hash, row)
        }

        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            self.$($reader)+.m2da_float_hashed(table, column_hash, row)
        }

        fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
            self.$($reader)+.m2da_string_hashed(table, column_hash, row)
        }

        fn m2da_columns(&self, table: i32) -> Option<i32> {
            self.$($reader)+.m2da_columns(table)
        }
    };
}
pub(crate) use forward_tables;

impl paragon_core::world::game::Data for InstallData<'_> {
    // -- The install's files: paragon-data's answers, handed on. Every method its `InstallData` answers is handed on
    // here; one it gains is added here too, else the running game gives the trait's default for it.

    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        self.files.list_scripts()
    }

    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        self.files.animation_length(appearance, gender, row)
    }

    fn visual_clip_seconds(&self, row: i32) -> Option<paragon_core::rendering::visual_effect::phases::ClipLengths> {
        self.files.visual_clip_seconds(row)
    }

    fn clip_loops(
        &self,
        trees: &paragon_core::animation::trees::TreeSet,
        row: i32,
    ) -> paragon_core::animation::ClipNodeLoops {
        self.files.clip_loops(trees, row)
    }

    fn tree_clip(&self, tree: &str, row: i32) -> Option<String> {
        self.files.tree_clip(tree, row)
    }

    fn clip_ability_impact_events(&self, clip: &str) -> Option<Vec<String>> {
        self.files.clip_ability_impact_events(clip)
    }

    fn clip_length(&self, clip: &str) -> Option<f32> {
        self.files.clip_length(clip)
    }

    fn clip_cast_seconds(&self, clip: &str) -> Option<f32> {
        self.files.clip_cast_seconds(clip)
    }

    fn anim_cast_seconds(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        self.files.anim_cast_seconds(appearance, gender, row)
    }

    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        self.files.model_takes_appearance(first, new)
    }

    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.files.placeable_state(appearance, state)
    }

    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.files.placeable_state_count(appearance)
    }

    fn walk_patch(
        &self,
        appearance: i32,
        state: i32,
    ) -> Option<paragon_core::ai::pathfinding::placeable_patch::WalkPatch> {
        self.files.walk_patch(appearance, state)
    }

    fn placeable_groups_mask(&self, appearance: i32) -> Option<u32> {
        self.files.placeable_groups_mask(appearance)
    }

    fn placeable_animation_length(&self, appearance: i32, row: i32) -> Option<f32> {
        self.files.placeable_animation_length(appearance, row)
    }

    fn placeable_transition(
        &self,
        appearance: i32,
        from: i32,
        to: i32,
    ) -> Option<paragon_core::world::game::PlaceableTransition> {
        self.files.placeable_transition(appearance, from, to)
    }

    fn use_points(&self, appearance: i32) -> Vec<CoreVec3> {
        self.files.use_points(appearance)
    }

    fn model_box(&self, model: &str) -> Option<[CoreVec3; 2]> {
        self.files.model_box(model)
    }

    fn prc(&self) -> Option<std::sync::Arc<paragon_core::app::add_ins::Prc>> {
        self.files.prc()
    }

    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        self.files.decay_behaviour(appearance)
    }

    forward_tables!(files);

    fn set_talk_gender(&self, female: bool) -> bool {
        // The tables are the app's own behind their lock (`Talks`), so the order holds for every reader at once: the
        // rest of the calling script (`Data::string`), the screens, the conversations.
        let Some(talks) = self.talks else {
            return false;
        };
        talks.set_gender(female);
        true
    }

    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        self.files.projectile_length(projectile)
    }

    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        self.files.projectile_width(projectile)
    }

    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        self.files.projectile_model_loads(projectile)
    }

    fn conversation_opens(&self, name: &str) -> bool {
        self.files.conversation_opens(name)
    }

    fn cutscene_area_required(&self, name: &str) -> Option<bool> {
        self.files.cutscene_area_required(name)
    }

    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        self.files.object_template(resref)
    }

    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn paragon_core::world::state::record::Source),
    ) -> bool {
        self.files.with_template_fields(resref, read)
    }

    fn store_template(&self, resref: &str) -> Option<paragon_core::game::store::StoreTemplate> {
        self.files.store_template(resref)
    }

    fn item_template(&self, resref: &str) -> Option<paragon_core::game::items::ItemTemplate> {
        self.files.item_template(resref)
    }

    fn creature_items(&self, resref: &str) -> Option<paragon_core::game::items::TemplateItems> {
        self.files.creature_items(resref)
    }

    fn placeable_items(&self, resref: &str) -> Vec<paragon_core::game::items::TemplateItem> {
        self.files.placeable_items(resref)
    }

    // -- The running game's own: the player's settings and the level being played.

    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        crate::ui::options::game_ini_value(section, key)
    }

    fn line_of_sight(&self, world: &World, from: CoreVec3, to: CoreVec3) -> Option<bool> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.line_of_sight(from.to_array(), to.to_array()))
    }

    fn attack_line_of_sight(
        &self,
        world: &World,
        from: CoreVec3,
        to: CoreVec3,
        ignore: u32,
        end: CoreVec3,
        mask: u32,
    ) -> Option<bool> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.attack_sight(from.to_array(), to.to_array(), ignore, end.to_array(), mask))
    }

    fn row_root_clip(
        &self,
        world: &paragon_core::world::World,
        creature: u32,
        row: i32,
    ) -> Option<paragon_core::ai::movement::root_motion::Clip> {
        // The creature's body as it is drawn: the clips its performer and its tree name.
        let drawing = crate::scripting::objects::drawing_in(world.ecs(), creature)?;
        let performer = world.ecs().get::<crate::scripting::performer::Performer>(drawing)?;
        let tree = world.ecs().get::<crate::world::level::ClipTree>(drawing)?;
        crate::scripting::performer::clips::row_root_clip(self.install, *tree, performer, row)
    }

    fn party_motion(&self, world: &World, creature: u32) -> Option<paragon_core::game::party::follow::Motion> {
        crate::movement::follow::live_motion(world, creature)
    }

    fn controller_motion(&self, world: &World, creature: u32) -> Option<paragon_core::ai::movement::Motion> {
        Some(crate::movement::follow::live_controller(world, creature)?.1)
    }

    fn has_animation(&self, world: &paragon_core::world::World, creature: u32, row: i32) -> Option<bool> {
        if world.placeable(creature).is_some() {
            let trees = world.playing_rows(creature)?.trees();
            return Some(super::performer::clips::tree_clip(self.install, trees, row).is_some());
        }
        // A cached graph node may belong to a Replacement. Only the current trees can say whether
        // the requested row exists. Core's play_target applies Replacement once, after this test.
        let drawing = crate::scripting::objects::drawing_in(world.ecs(), creature)?;
        let performer = world.ecs().get::<crate::scripting::performer::Performer>(drawing)?;
        world.ecs().get::<crate::world::level::ClipTree>(drawing)?;
        Some(
            row == paragon_core::game::performing::PAUSE_ROW
                || super::performer::stepping::node_file(self.install, performer, row).is_some(),
        )
    }

    fn animation_step_length(&self, world: &paragon_core::world::World, creature: u32, row: i32) -> i32 {
        if world.placeable(creature).is_some()
            && let Some(rows) = world.playing_rows(creature)
        {
            return super::performer::stepping::step_length_ms(
                self.install,
                self,
                &|r| super::performer::clips::tree_clip(self.install, rows.trees(), r),
                row,
                &|r| paragon_core::animation::body_animation_loops(self, Some(rows.trees()), r),
                None,
            );
        }
        // The creature's body as it is drawn: its performer's own nodes; none, no model (0 at 0x006957A6).
        let Some(drawing) = crate::scripting::objects::drawing_in(world.ecs(), creature) else {
            return 0;
        };
        let Some(performer) = world.ecs().get::<crate::scripting::performer::Performer>(drawing) else {
            return 0;
        };
        let looping = |r| paragon_core::game::effects::animation::object_animation_loops(world, self, creature, r);
        crate::scripting::performer::stepping::step_length_ms(
            self.install,
            self,
            &|r| crate::scripting::performer::stepping::node_file(self.install, performer, r),
            row,
            &looping,
            paragon_core::game::effects::death::killer_rows(world, creature),
        )
    }

    fn room_views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> Option<bool> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.views(world, a, b))
    }

    fn room_masks(&self, world: &paragon_core::world::World, id: u32) -> paragon_core::world::rooms::RoomMasks {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map_or(paragon_core::world::rooms::RoomMasks::ALL, |g| {
                g.room_masks(world, id).unwrap_or_default()
            })
    }

    fn ground_height(&self, world: &World, at: CoreVec3) -> Option<f32> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.height(at.to_array()))
    }

    fn walk_straight(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        from: CoreVec3,
        to: CoreVec3,
        mover: paragon_core::ai::pathfinding::area_grids::PathfinderMover,
    ) -> Option<bool> {
        // `MovementPath::Direct(1, 1)` (0x00A626F0 over `CanWalkStraight` 0x00A46710): both flags set.
        grid.map(|grid| grid.straight_walk(from, to, mover.size, mover.class, true, true))
    }

    fn get_safe_location(
        &self,
        world: &World,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        ask: paragon_core::ai::pathfinding::placement::SafeLocationAsk,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // Part of `CCArea::GetSafeLocation` (0x0073E370): the one search over the area's scene, as core's caller asks.
        let ground = world.ecs().get_resource::<crate::movement::ground::Ground>();
        let scene = crate::movement::walkgrid::SceneOf(ground);
        grid.map(|grid| grid.get_safe_location(Some(&scene), at, ask, probe))
    }

    fn nearest_free(
        &self,
        world: &World,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        dir: CoreVec2,
        reach: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // Part of `CCArea::NearestFree` (0x0073E7F0): the one search over the area's scene, as core's caller asks.
        let ground = world.ecs().get_resource::<crate::movement::ground::Ground>();
        let scene = crate::movement::walkgrid::SceneOf(ground);
        grid.map(|grid| grid.nearest_free(Some(&scene), at, dir, reach, probe))
    }

    fn location_safe(
        &self,
        world: &World,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<bool> {
        let ground = world.ecs().get_resource::<crate::movement::ground::Ground>();
        let scene = crate::movement::walkgrid::SceneOf(ground);
        grid.map(|grid| grid.is_location_safe_in(Some(&scene), at, probe))
    }

    fn capsule_overlaps(&self, world: &World, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.overlaps_capsule(feet.to_array(), radius, height, above))
    }

    fn controller_extents_overlap(
        &self,
        world: &World,
        feet: CoreVec3,
        radius: f32,
        height: f32,
        above: f32,
    ) -> Option<bool> {
        world
            .ecs()
            .get_resource::<crate::movement::ground::Ground>()
            .map(|g| g.controller_extents_overlap(feet.to_array(), radius, height, above))
    }

    fn controllers_overlap(
        &self,
        a: paragon_core::world::placement::Placed,
        b: paragon_core::world::placement::Placed,
    ) -> Option<bool> {
        Some(a.controller.overlaps(a.feet, &b.controller, b.feet))
    }
}

/// Build a small worksheet that goes through the same GDA reader as installed data.
#[cfg(test)]
pub(crate) fn test_table(names: &[&str], rows: &[&[paragon_formats::gda::Cell]]) -> Vec<u8> {
    use paragon_formats::gda::{Cell, hash};
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    let mut table = Writer::new("G2DA", "V0.2");
    let column = table.add_template(
        "colm",
        &[FieldSpec::scalar(10001, Type::U32), FieldSpec::scalar(10999, Type::U8)],
    );
    let kind = |cell: &Cell| match cell {
        Cell::Text(_) => (Type::String, 0),
        Cell::Int(_) => (Type::S32, 1),
        Cell::Float(_) => (Type::F32, 2),
    };
    let fields: Vec<_> = rows[0]
        .iter()
        .enumerate()
        .map(|(i, c)| FieldSpec::scalar(10005 + i as u32, kind(c).0))
        .collect();
    let row = table.add_template("rows", &fields);
    let root = table.root(
        "gtop",
        &[
            FieldSpec::of_struct(10002, column, LIST),
            FieldSpec::of_struct(10003, row, LIST),
        ],
    );
    for (i, col) in table.structs(root, 10002, names.len()).into_iter().enumerate() {
        table.u32(col, 10001, hash(names[i]));
        table.u8(col, 10999, kind(&rows[0][i]).1);
    }
    for (at, cells) in table.structs(root, 10003, rows.len()).into_iter().zip(rows) {
        assert_eq!(cells.len(), names.len());
        for (field, cell) in fields.iter().zip(*cells) {
            match cell {
                Cell::Int(n) => table.i32(at, field.label, *n as i32),
                Cell::Float(n) => table.f32(at, field.label, *n as f32),
                Cell::Text(s) => table.string(at, field.label, s),
            }
        }
    }
    table.save()
}

#[cfg(test)]
mod movement_tests {
    use super::*;
    use crate::scripting::objects::spawn_drawing;
    use crate::world::level::Walker;
    use paragon_core::ai::movement::Motion;
    use paragon_core::ai::pathfinding::grid::{Grid, WalkGrid};
    use paragon_core::game::{Game, combat::aoe, party::follow::group_move, traps};
    use paragon_core::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A script can cancel a walk and move the creature before the client pass. Both
    /// RaisePlaceableCollisionEvent (0x0074DAFD) and PlaceObstacle (0x006A3BDA) read +0xB20 then.
    #[test]
    fn a_cancelled_walk_is_idle_for_collisions_and_stamps_before_the_next_client_pass() {
        let index =
            Arc::new(paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap());
        let tables = InstallData::new(&index, None);
        let mut w = World::default();
        let id = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), CoreVec3::ZERO);
        w.put_in_area(id, area);
        let door = w.add(ObjectType::Placeable, "door", "", area, CoreVec3::ZERO);
        let mut game = Game::bare(&mut w);
        game.tables = &tables;
        group_move(&mut game, CoreVec3::X * 10.0, true);
        w.start_next(id, &tables).unwrap();
        let mut walker = Walker::default();
        walker.set_moving(true);
        let drawing = spawn_drawing(w.ecs_mut(), id, walker);
        w.clear_all_commands(&tables, id);
        assert_eq!(w.ecs().get::<Walker>(drawing).unwrap().motion, Motion::Moving);
        assert!(w.command_ends(id).iter().any(|e| e.drop_walk));
        traps::raise_placeable_collision_event(&mut w, &tables, door, id);
        assert!(
            !w.pending_events()
                .into_iter()
                .any(|(target, queued)| { target == door && queued.event.kind == traps::PLACEABLE_COLLISION })
        );

        let grid = WalkGrid::new(Grid {
            columns: 2,
            rows: 2,
            cell_size: 1.0,
            cells: vec![0; 4],
            heights: vec![0; 4],
            sounds: vec![0; 4],
            ..Default::default()
        });
        w.set_walk_grid(
            area,
            grid,
            Arc::new(paragon_data::placeable_types::InstallPlaceableTypes::new(index.clone())),
        );
        let mut game = Game::bare(&mut w);
        game.tables = &tables;
        aoe::carry_attached(&mut game, id);
        assert!(!w.walk_grid(area).unwrap().creature_stamp(id).unwrap().soft);
        paragon_core::world::placement::put_with_snap(&mut w, &tables, id, CoreVec3::X);
        assert!(!w.walk_grid(area).unwrap().creature_stamp(id).unwrap().soft);
        assert_eq!(tables.controller_motion(&w, id), Some(Motion::Idle));
        assert!(w.command_ends(id).iter().any(|e| e.drop_walk));
    }
}

#[cfg(test)]
mod death_loot_tests {
    use super::InstallData;

    /// The install's own values the fight rules read (skipped where there is no install): the difficulty table's
    /// bonuses for the party (Normal +5 attack and defence, applied to CREATURE_RANK_PLAYER alone: core_difficulty_h),
    /// and the clips the engine's animation lengths give (DAOLib COMBAT.md, "An instant effect with an animation
    /// becomes temporary"; PARTY.md, "Activating with an animation queues a Wait").
    #[test]
    fn the_installs_difficulty_and_animation_lengths() {
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_float(211, "DefenseBonus", 1, ""), Some(5.0));
        assert_eq!(data.m2da_float(211, "AttackBonus", 1, ""), Some(5.0));
        // The Harrowing's demon (apr_base 27) appears over 4.1667 s (row 648); a male human's knockdown clip is 1.367
        // s.
        let appear = data.animation_length(27, 1, 648).expect("the demon's appear clip");
        assert!((appear - 4.1667).abs() < 0.01, "{appear}");
        let fall = data.animation_length(1, 1, 148).expect("a human's knockdown clip");
        assert!((fall - 1.367).abs() < 0.01, "{fall}");
        // The Harrowing's rage demon is knocked down for 1.166 s in the original (Eluvian, ability 90019): its own
        // tree's clip.
        let demon_fall = data.animation_length(27, 1, 148).expect("the demon's knockdown clip");
        assert!((demon_fall - 7.0 / 6.0).abs() < 0.01, "{demon_fall}");
        // The Harrowing bear's Rage (CastAnim 2023): its cast impact is the clip's event (1.25 s in Eluvian).
        let file = index.anim_clip(9, 1, 2023).expect("the bear's rage file");
        let impact =
            crate::scripting::abilities::cast_events(&index, &file)[0].expect("the rage clip's cast impact event");
        assert!((impact - 1.25).abs() < 0.1, "{impact}");
    }

    /// The arrow's embedding in vanilla was measured at 0.6845 m (roll 0) to 0.4584 m (roll 99): 0.75 and 0.5 of a
    /// model length of 0.9126 m, the box of its chunks along Y (`LoadModel` 0x007E7390). The value is the point.
    #[test]
    fn the_arrows_length_is_what_vanilla_embeds_it_by() {
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let arrow = InstallData::new(&index, None)
            .projectile_length(1)
            .expect("prj_base row 1's model");
        assert!((arrow - 0.9126).abs() < 1e-3, "{arrow}");
    }
}
