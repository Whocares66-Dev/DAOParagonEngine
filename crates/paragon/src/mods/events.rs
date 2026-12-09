//! Bridges core modding events, cursor picks, 2DA tables, and walkmesh pathfinding into
//! [`paragon_plugin`] ECS resources and messages.

use std::sync::Arc;

use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::modding::ModCoreEvents;
use paragon_core::random::Randoms;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::game::Data;
use paragon_plugin::combat::{
    ClassMeta, ModPathfinder, ModTableProvider, ModTables, PathProvider, PathResult, PropertyMeta, TABLE_PROPERTIES,
    TABLE_RULES_CLASSES,
};
use paragon_plugin::hooks::{
    AreaChanged, CombatStateChanged, CommandEnded, CooldownStarted, CreatureDied, DamageDealt, DialogueLine,
    EffectApplied, EffectRemoved, GameLoaded, SpellCast,
};
use paragon_plugin::physics::{ModPhysics, PhysicsProvider, SurfaceHit};
use paragon_plugin::world_draw::ModCursorTarget;

use crate::conversation::dialogue::talks::Talks;
use crate::input::controls::UnderCursor;
use crate::movement::ground::walk_scene;
use crate::movement::walkgrid::SceneOf;
use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use crate::world::level::Install;

/// Owned `ModTableProvider` that serves 2DA and talk-table reads directly from `Install` + `Talks`.
struct OwnedTableProvider {
    install: Arc<Index>,
    talks: Talks,
}

impl OwnedTableProvider {
    fn reader(&self) -> paragon_data::install_data::InstallData<'_> {
        paragon_data::install_data::InstallData::new(&self.install, Some(&self.talks))
    }
}

impl Data for OwnedTableProvider {
    fn m2da_int(&self, table: i32, column: &str, row: i32, default: &str) -> Option<i32> {
        self.reader().m2da_int(table, column, row, default)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, default: &str) -> Option<f32> {
        self.reader().m2da_float(table, column, row, default)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, default: &str) -> Option<String> {
        self.reader().m2da_string(table, column, row, default)
    }
}

impl ModTableProvider for OwnedTableProvider {
    fn as_data(&self) -> &dyn Data {
        self
    }

    fn talk_string(&self, strref: u32) -> Option<String> {
        self.talks.string(strref)
    }

    fn property_table(&self) -> Vec<PropertyMeta> {
        let data = self.reader();
        let mut out = Vec::new();
        for row in 0..128 {
            let name_ref = data.m2da_int(TABLE_PROPERTIES, "NameStrID", row, "");
            let stat_name = data.m2da_string(TABLE_PROPERTIES, "Stat", row, "");
            if name_ref.is_none() && stat_name.is_none() {
                continue;
            }
            let label = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(|r| self.talks.string(r))
                .filter(|s| !s.is_empty())
                .or(stat_name)
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            let precision = data.m2da_int(TABLE_PROPERTIES, "Precision", row, "").unwrap_or(0);
            let ui_mapping = data.m2da_int(TABLE_PROPERTIES, "UIMapping", row, "").unwrap_or(0);
            out.push(PropertyMeta {
                id: row,
                label,
                precision,
                ui_mapping,
            });
        }
        out
    }

    fn class_table(&self) -> Vec<ClassMeta> {
        let data = self.reader();
        let mut out = Vec::new();
        for row in 0..64 {
            let name_ref = data.m2da_int(TABLE_RULES_CLASSES, "NameStrRef", row, "");
            let fallback_label = data.m2da_string(TABLE_RULES_CLASSES, "Label", row, "");
            if name_ref.is_none() && fallback_label.is_none() {
                continue;
            }
            let name = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(|r| self.talks.string(r))
                .filter(|s| !s.is_empty())
                .or(fallback_label)
                .unwrap_or_default();
            let base_class = data.m2da_int(TABLE_RULES_CLASSES, "BaseClass", row, "").unwrap_or(0);
            let starting_ability = data
                .m2da_int(TABLE_RULES_CLASSES, "StartingAbility1", row, "")
                .unwrap_or(0);
            let icon = data
                .m2da_string(TABLE_RULES_CLASSES, "Icon", row, "")
                .unwrap_or_default();
            if !name.is_empty() || starting_ability > 0 {
                out.push(ClassMeta {
                    id: row,
                    name,
                    base_class,
                    starting_ability,
                    icon,
                });
            }
        }
        out
    }
}

struct HostPathProvider {
    install: Arc<Index>,
}

impl PathProvider for HostPathProvider {
    fn find_path(&self, world: &RulesWorld, from: CoreVec3, to: CoreVec3, _toward_object: Option<u32>) -> PathResult {
        let area = world.place(world.hero()).map_or(0, |p| p.area);
        let grids = world.ecs().get_resource::<AreaGrids>();
        let grid = grids.and_then(|g| g.get(area));
        let Some(grid) = grid else {
            let len = CoreVec2::new(from.x, from.y).distance(CoreVec2::new(to.x, to.y));
            return PathResult {
                reachable: true,
                waypoints: vec![from, to],
                length: len,
                blocked_by_door: None,
            };
        };
        let ground = walk_scene();
        let mut rng = Randoms::default();
        let from2 = CoreVec2::new(from.x, from.y);
        let to2 = CoreVec2::new(to.x, to.y);
        if let Some(path) = grid.find_path(from2, to2, Some(&SceneOf(ground.as_ref())), &mut rng) {
            let data = InstallData::new(&self.install, None);
            let mut waypoints = Vec::with_capacity(path.len());
            let mut length = 0.0_f32;
            for (idx, pt) in path.iter().enumerate() {
                if idx > 0 {
                    length += path[idx - 1].distance(*pt);
                }
                let probe = CoreVec3::new(pt.x, pt.y, from.z.max(to.z) + 1.0);
                let z = data.ground_height(probe).unwrap_or_else(|| {
                    let t = if path.len() > 1 {
                        idx as f32 / (path.len() - 1) as f32
                    } else {
                        1.0
                    };
                    from.z + (to.z - from.z) * t
                });
                waypoints.push(CoreVec3::new(pt.x, pt.y, z));
            }
            PathResult {
                reachable: !waypoints.is_empty(),
                waypoints,
                length,
                blocked_by_door: None,
            }
        } else {
            PathResult {
                reachable: false,
                waypoints: Vec::new(),
                length: 0.0,
                blocked_by_door: None,
            }
        }
    }

    fn line_of_sight(&self, world: &RulesWorld, a: u32, b: u32) -> bool {
        let (Some(pa), Some(pb)) = (world.place(a), world.place(b)) else {
            return false;
        };
        let data = InstallData::new(&self.install, None);
        data.line_of_sight(pa.position + CoreVec3::Z * 1.4, pb.position + CoreVec3::Z * 1.4)
            .unwrap_or(true)
    }

    fn room_shown(&self, world: &RulesWorld, object: u32) -> Option<bool> {
        let ground = walk_scene()?;
        let obj_room = ground.room_of(world, object)?;
        let seen = ground.rooms_seen(world, world.hero());
        Some(seen.intersects(paragon_core::world::rooms::RoomMask::from_index(obj_room)))
    }
}

struct HostPhysicsProvider;

impl PhysicsProvider for HostPhysicsProvider {
    fn ground_height(&self, at: CoreVec3) -> Option<f32> {
        let ground = walk_scene()?;
        ground.ground_height([at.x, at.y, at.z]).map(|h| h.point[2])
    }

    fn trace_ground_surface(&self, at: CoreVec3) -> Option<SurfaceHit> {
        let ground = walk_scene()?;
        let hit = ground.first_cast(
            [at.x, at.y, at.z + 2.0],
            [at.x, at.y, at.z - 20.0],
            crate::movement::ground::SIGHT_MASK,
        )?;
        Some(SurfaceHit {
            point: CoreVec3::from_array(hit.point),
            normal: CoreVec3::from_array(hit.normal),
            distance: hit.distance,
        })
    }

    fn line_of_sight(&self, from: CoreVec3, to: CoreVec3) -> bool {
        let Some(ground) = walk_scene() else {
            return true;
        };
        ground.line_of_sight([from.x, from.y, from.z], [to.x, to.y, to.z])
    }

    fn raycast(&self, from: CoreVec3, to: CoreVec3) -> Option<SurfaceHit> {
        let ground = walk_scene()?;
        let hit = ground.first_cast(
            [from.x, from.y, from.z],
            [to.x, to.y, to.z],
            crate::movement::ground::SIGHT_MASK,
        )?;
        Some(SurfaceHit {
            point: CoreVec3::from_array(hit.point),
            normal: CoreVec3::from_array(hit.normal),
            distance: hit.distance,
        })
    }
}

/// Ensures [`ModTables`], [`ModPathfinder`], and [`ModPhysics`] are installed once `Install` & `Talks` exist.
pub(super) fn sync_providers(
    install: Option<Res<Install>>,
    talks: Option<Res<Talks>>,
    mut mod_tables: ResMut<ModTables>,
    mut mod_pathfinder: ResMut<ModPathfinder>,
    mut mod_physics: ResMut<ModPhysics>,
    mut installed: Local<bool>,
) {
    if !mod_physics.is_available() {
        *mod_physics = ModPhysics::new(Arc::new(HostPhysicsProvider));
    }
    if *installed {
        return;
    }
    let (Some(install), Some(talks)) = (install, talks) else {
        return;
    };
    *mod_tables = ModTables::new(Arc::new(OwnedTableProvider {
        install: install.0.clone(),
        talks: talks.clone(),
    }));
    *mod_pathfinder = ModPathfinder::new(Arc::new(HostPathProvider {
        install: install.0.clone(),
    }));
    *installed = true;
}

/// Mirrors Paragon's live [`UnderCursor`] pick into [`ModCursorTarget`].
pub(super) fn mirror_cursor_target(under: Option<Res<UnderCursor>>, mut target: ResMut<ModCursorTarget>) {
    let Some(under) = under else {
        *target = ModCursorTarget::Nothing;
        return;
    };
    *target = match *under {
        UnderCursor::Nothing => ModCursorTarget::Nothing,
        UnderCursor::Object(id) => ModCursorTarget::Object(id),
        UnderCursor::Ground { at, walkable } => ModCursorTarget::Ground {
            at: at.core(),
            walkable,
        },
    };
}

/// Drains [`ModCoreEvents`] from `paragon-core` into typed Bevy messages for mods.
#[expect(clippy::too_many_arguments, reason = "drains all core event channels in one system")]
pub(super) fn drain_core_events(
    events: Option<ResMut<ModCoreEvents>>,
    mut cmd_ended: MessageWriter<CommandEnded>,
    mut cd_started: MessageWriter<CooldownStarted>,
    mut damage_dealt: MessageWriter<DamageDealt>,
    mut spell_cast: MessageWriter<SpellCast>,
    mut effect_applied: MessageWriter<EffectApplied>,
    mut effect_removed: MessageWriter<EffectRemoved>,
    mut creature_died: MessageWriter<CreatureDied>,
    mut game_loaded: MessageWriter<GameLoaded>,
) {
    let Some(mut events) = events else {
        return;
    };
    for rec in events.take_command_ended() {
        cmd_ended.write(CommandEnded::from(rec));
    }
    for rec in events.take_cooldown_set() {
        cd_started.write(CooldownStarted::from(rec));
    }
    for rec in events.take_damage_dealt() {
        damage_dealt.write(DamageDealt::from(rec));
    }
    for rec in events.take_spell_cast() {
        spell_cast.write(SpellCast::from(rec));
    }
    for rec in events.take_effect_applied() {
        effect_applied.write(EffectApplied::from(rec));
    }
    for rec in events.take_effect_removed() {
        effect_removed.write(EffectRemoved::from(rec));
    }
    for rec in events.take_creature_died() {
        creature_died.write(CreatureDied::from(rec));
    }
    if events.take_game_loaded() {
        game_loaded.write(GameLoaded);
    }
}

/// Emits high-level state-transition messages ([`AreaChanged`], [`CombatStateChanged`], [`DialogueLine`])
/// observed from Paragon's live ECS state.
#[expect(
    clippy::too_many_arguments,
    reason = "observes area, combat, and dialogue transitions"
)]
pub(super) fn emit_world_state_events(
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    objects: Option<Res<paragon_core::world::state::object_table::Objects>>,
    places: Query<&paragon_core::world::state::object::place::Place>,
    base_objects: Query<&paragon_core::world::state::object::Object>,
    mode: Option<Res<State<paragon_core::gui::GameMode>>>,
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    talks: Option<Res<Talks>>,
    mut area_changed: MessageWriter<AreaChanged>,
    mut combat_changed: MessageWriter<CombatStateChanged>,
    mut dialogue_line: MessageWriter<DialogueLine>,
    mut last_area: Local<Option<u32>>,
    mut last_combat: Local<Option<bool>>,
    mut last_line: Local<Option<(u32, u32)>>,
) {
    if let (Some(hero), Some(objects)) = (hero, objects)
        && let Some(entity) = objects.entity(hero.0)
        && let Ok(place) = places.get(entity)
        && place.area != 0
        && *last_area != Some(place.area)
    {
        let area_tag = objects
            .entity(place.area)
            .and_then(|ae| base_objects.get(ae).ok())
            .map_or_default(|o| o.tag.clone());
        area_changed.write(AreaChanged {
            previous_area: *last_area,
            area: place.area,
            area_tag,
        });
        *last_area = Some(place.area);
    }

    if let Some(mode) = mode {
        let in_combat = *mode.get() == paragon_core::gui::GameMode::Combat;
        if *last_combat != Some(in_combat) {
            if last_combat.is_some() {
                combat_changed.write(CombatStateChanged { in_combat });
            }
            *last_combat = Some(in_combat);
        }
    }

    if let Some(dialogue) = dialogue {
        if let (Some(speaker), Some(line), Some(file)) =
            (dialogue.speaker(), dialogue.mode.shown_line(), dialogue.mode.file())
        {
            let current = (speaker, line);
            if *last_line != Some(current) {
                let text = file
                    .line(line)
                    .and_then(|npc| talks.as_deref().and_then(|t| t.string(npc.text)))
                    .unwrap_or_default();
                dialogue_line.write(DialogueLine { speaker, text });
                *last_line = Some(current);
            }
        } else if last_line.is_some() {
            *last_line = None;
        }
    }
}
