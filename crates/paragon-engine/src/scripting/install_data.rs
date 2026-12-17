//! The data the game's rules ask of their host (core's `paragon_core::world::game::Data`), as the running game answers
//! it. The install's files are paragon-data's reading (`paragon_data::install_data::InstallData`: the data tables, the
//! talk tables, the templates, and cached projectile model boxes); [`InstallData`] here wraps that reader and adds
//! what only the app holds: the level being played (sight, the ground's height, the walk grid's free spots and safe
//! locations) and the player's DragonAge.ini (ui/options.rs).
//!
//! In the file's order: `InstallData`; the calls that give a rule the data with no script running (a save's restore, a
//! placeable's items, a body bag); and the trait, first the install's answers handed on to paragon-data's reader, then
//! the running game's own.

use crate::vector::ToGlam;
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

    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.files.m2da_int(table, column, row, file)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.files.m2da_float(table, column, row, file)
    }

    fn m2da_cell_is_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<bool> {
        self.files.m2da_cell_is_float(table, column, row, file)
    }

    fn m2da_cell_is_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<bool> {
        self.files.m2da_cell_is_float_hashed(table, column_hash, row)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.files.m2da_string(table, column, row, file)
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

    fn string(&self, id: i32) -> Option<String> {
        self.files.string(id)
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        self.files.m2da_rows(table, file)
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.files.m2da_row_id(table, index, file)
    }

    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.files.m2da_int_hashed(table, column_hash, row)
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.files.m2da_float_hashed(table, column_hash, row)
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.files.m2da_string_hashed(table, column_hash, row)
    }

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        self.files.m2da_columns(table)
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

    fn line_of_sight(&self, from: CoreVec3, to: CoreVec3) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.line_of_sight(from.to_array(), to.to_array()))
    }

    fn attack_line_of_sight(
        &self,
        from: CoreVec3,
        to: CoreVec3,
        ignore: u32,
        end: CoreVec3,
        mask: u32,
    ) -> Option<bool> {
        crate::movement::ground::current()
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

    fn has_animation(&self, world: &paragon_core::world::World, creature: u32, row: i32) -> Option<bool> {
        // The creature's body as it is drawn: its pause, the clips its performer holds and the files its trees name.
        let drawing = crate::scripting::objects::drawing_in(world.ecs(), creature)?;
        let performer = world.ecs().get::<crate::scripting::performer::Performer>(drawing)?;
        let tree = world.ecs().get::<crate::world::level::ClipTree>(drawing)?;
        Some(
            row == paragon_core::game::performing::PAUSE_ROW
                || performer.clips.contains_key(&row)
                || crate::scripting::performer::clips::row_file(self.install, *tree, performer, row).is_some(),
        )
    }

    fn animation_step_length(&self, world: &paragon_core::world::World, creature: u32, row: i32) -> i32 {
        use crate::scripting::performer::clips::{clip_event_ms, row_file};
        let Some(drawing) = crate::scripting::objects::drawing_in(world.ecs(), creature) else {
            return 0;
        };
        let (Some(performer), Some(tree)) = (
            world.ecs().get::<crate::scripting::performer::Performer>(drawing),
            world.ecs().get::<crate::world::level::ClipTree>(drawing),
        ) else {
            return 0;
        };
        let file = |r: i32| row_file(self.install, *tree, performer, r).map(|(file, _)| file);
        let length = |r: i32| {
            let held = performer.clips.get(&r).map(|c| c.1);
            held.or_else(|| {
                let clip = paragon_data::animation_clips::read_clip(self.install, &file(r)?).ok()?;
                Some(clip.length)
            })
        };
        let lengths = paragon_core::game::performing::death_chain_lengths(self, row, length);
        let trees = world
            .playing_rows(creature)
            .map(paragon_core::animation::playing::PlayingRows::trees);
        // The clip events `AnimationStepLength` asks (0x1F, 0x20: the killer's rows' lengths added).
        let events = |r: i32, id: i32| clip_event_ms(self.install, &file(r)?, id as u32);
        paragon_core::animation::animation_step_length(
            &paragon_core::animation::StepRows {
                length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                has_node: &|r| lengths.contains_key(&r),
                loops: &|r| paragon_core::animation::body_animation_loops(self, trees, r),
                transition_to: &|r| paragon_core::game::performing::row_transition(self, r),
                event_ms: &events,
                killer: paragon_core::game::effects::death::killer_rows(world, creature),
            },
            row,
        )
    }

    fn room_views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.views(world, a, b))
    }

    fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> Option<paragon_core::world::rooms::RoomMask> {
        crate::movement::ground::current().map(|g| g.rooms_seen(world, id))
    }

    fn ground_height(&self, at: CoreVec3) -> Option<f32> {
        crate::movement::ground::current().map(|g| g.height(at.to_array()))
    }

    fn free_formation_spot(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        spot: CoreVec3,
        toward: CoreVec3,
    ) -> Option<CoreVec3> {
        // `SlotLocation`'s cleanup as the follow makes it: `IsFree` (`CircleClear`, CALL 0x00A46FC0 at 0x00A62AD4) then
        // `NearestFree`.
        grid.and_then(|grid| crate::movement::follow::free_toward(grid, spot, toward)) // CALL 0x0073E7F0 at 0x00760703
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

    fn safe_search_beyond(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        min_radius: f32,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // `PartyFollow::SlotLocation`'s call (0x007607CD): reachable 1, snap 0; the radius the probe's.
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius,
            max_radius,
            reachable: true,
            snap: false,
        };
        grid.map(|grid| crate::movement::walk::safe_location::get_safe_location(grid, at.to_array(), ask, probe))
    }

    fn safe_location(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        match self.safe_search(grid, at, max_radius, probe)? {
            paragon_core::world::placement::SafeSearch::Found(spot) => Some(Some(spot)),
            paragon_core::world::placement::SafeSearch::Stopped(_)
            | paragon_core::world::placement::SafeSearch::Nothing => Some(None),
        }
    }

    fn safe_search(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // Reachable 1: the callers through here are a safe SetPosition, a jump and GETSAFELOCATION.
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius: 0.0,
            max_radius,
            reachable: true,
            snap: true,
        };
        grid.map(|grid| crate::movement::walk::safe_location::get_safe_location(grid, at.to_array(), ask, probe))
    }

    fn snap_location(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        max_radius: f32,
        toward: Option<CoreVec2>,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        grid.map(|grid| {
            crate::movement::walk::safe_location::safe_spot(
                grid,
                at.to_array(),
                max_radius,
                false,
                toward.glam(),
                probe,
            )
            .map(CoreVec3::from_array)
        })
    }

    fn location_safe(
        &self,
        grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>,
        at: CoreVec3,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<bool> {
        grid.map(|grid| crate::movement::walk::safe_location::is_location_safe(grid, at.to_array(), probe))
    }

    fn capsule_overlaps(&self, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.overlaps_capsule(feet.to_array(), radius, height, above))
    }

    fn controller_extents_overlap(&self, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.controller_extents_overlap(feet.to_array(), radius, height, above))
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
