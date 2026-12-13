//! The frame effects: the screen-wide passes over the finished picture (the area's bloom and colour grade, the blur
//! behind the book, a conversation's depth of field, a cut's keyed effect), as the game decides them. This is the
//! game's side: which effect instances exist, in which list, whether each is on, what its parameters hold, and what
//! changes that. How an effect draws (its targets, materials and shaders) is the renderer's: this hands it one
//! [`FramePlan`] a frame.
//!
//! **The lists, in the order a frame runs them** (`TriggerEvent` 0x00456E70):
//! 1. The loaded list (0x00C1EAB0): the effects other effects and materials require, each loaded once and shared
//!    ([`requirements`]).
//! 2. The current area's list (the pointer 0x00C1E8B0): each area owns one, made from its layout's `.arl` and its row
//!    of the area table; which one is current is the areas' flows ([`areas`]).
//! 3. The screen list (0x00C1EAC4): the effects the game itself puts up: the book's blur and the colour fade
//!    ([`screen_fade`]), a conversation's depth of field ([`dialogue_dof`]), a cut's actions ([`cut_actions`]).
//!
//! A list whose switch is off sends nothing; otherwise each of its effects, in the list's order ([`list`]), runs when
//! it may ([`effect::Effect::runs`]). An effect that runs gets the frame's begin, which moves its effect time and its
//! ramps by the frame's real seconds ([`FrameEffects::begin_frame`]), and its end-of-frame steps, which are what the
//! plan draws ([`FrameEffects::plan`]). An effect's file is read by the host and made a [`effect_file::Program`].
//!
//! The effects are kept here by [`EffectId`]; a list holds ids, and each owner its own effect's id, as the exe's lists
//! and owners hold pointers. A save keeps none of this (no save function reads or writes it): a load drops every area's
//! list ([`FrameEffects::drop_area_lists`]) and the areas made again read their files.

pub mod areas;
pub mod cut_actions;
pub mod dialogue_dof;
pub mod effect;
pub mod effect_file;
pub mod list;
pub mod requirements;
pub mod screen_fade;

#[cfg(test)]
mod contract_tests;

use crate::frame_target;
use effect::Effect;
use effect_file::{EffectFiles, Program, Runtime, Source, Step, Surface, TargetSize, Texture, loaded};
pub use list::EffectId;
use list::EffectList;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Every effect alive, by its id: what a list's ids name.
type Effects = BTreeMap<EffectId, Effect>;

/// `scene_focalplane` as the exe's data holds it before any frame has cached a camera's far plane (the float at
/// 0x00BF2200).
pub const FOCAL_PLANE_AT_START: f32 = 1000.0;
/// The detail level as the exe's data holds it at the start (the dword at 0x00BF22C8).
pub const DETAIL_AT_START: i32 = 2;

/// The values the engine feeds the effects each frame, which their draws read.
#[derive(Clone, Copy, Debug)]
struct EngineValues {
    /// ApplicationTime (`g_graphics+0x40`): seconds from the start, held while the game is paused.
    application_time: f64,
    /// FrameTime (`g_graphics+0x3C`): the last frame's real seconds, paused or not (0x0052AE8B).
    frame_time: f32,
    /// The scene camera's near plane, which the host's depth of field turns its depth into a distance with.
    near: f32,
    /// `scene_focalplane` (0x00BF2200): the scene camera's far plane as last cached (`Renderer::CacheFrameParameters`
    /// 0x00455D50), kept as it was in a frame with no camera.
    focal_plane: f32,
}

/// The game's frame effects: every effect alive, the lists, the current area's list and colour curve, the game's own
/// effects, the option and the detail level, and the engine's values.
#[derive(Debug, bevy_ecs::resource::Resource)]
pub struct FrameEffects {
    /// The programs read, by their file's name in lower case; none for a name no file gave. Paragon reads a file once
    /// where the exe reads it at each load; each load still has its own unshared targets ([`loaded`]).
    library: HashMap<String, Option<Arc<Program>>>,
    /// The shared targets registered by name (0x00C1EA80) and the count of textures made (0x00C1EDAC).
    shared_targets: frame_target::SharedTargets,
    effects: Effects,
    next_id: u32,
    loaded: EffectList,
    areas: HashMap<String, areas::AreaEffects>,
    /// The area whose list is current (`g_currentFrameBufferEffects` 0x00C1E8B0), by its tag; none before any area's
    /// scene is made active, and after an area is destroyed.
    current: Option<String>,
    /// The colour curve in force (`g_areaColorCurveTexture` 0x00C1EB18), by its texture's name; none: the default
    /// `da_defaultcc` (0x00C1EB20, `GetColorCurveTextureRef` 0x004560D0).
    curve: Option<String>,
    screen: EffectList,
    screen_fade: screen_fade::ScreenFade,
    dialogue_dof: Option<EffectId>,
    cut_actions: Vec<(cut_actions::CutAction, EffectId)>,
    /// The frame effects option (0x00C1E8B5, VideoOptions.EnableFrameBufferEffects; the render script's switch
    /// `SSFBEffectsEnabled::IsEnabled` 0x0046F670 reads it too).
    on: bool,
    /// The detail level (0x00BF22C8) an effect's detail floor is held against.
    detail: i32,
    engine: EngineValues,
}

impl Default for FrameEffects {
    fn default() -> Self {
        Self {
            library: HashMap::new(),
            shared_targets: frame_target::SharedTargets::default(),
            effects: Effects::new(),
            next_id: 0,
            loaded: EffectList::default(),
            areas: HashMap::new(),
            current: None,
            curve: None,
            screen: EffectList::default(),
            screen_fade: screen_fade::ScreenFade::default(),
            dialogue_dof: None,
            cut_actions: Vec::new(),
            on: true,
            detail: DETAIL_AT_START,
            engine: EngineValues {
                application_time: 0.0,
                frame_time: 0.0,
                near: paragon_camera::AREA_NEAR,
                focal_plane: FOCAL_PLANE_AT_START,
            },
        }
    }
}

/// A value a draw's uniform takes once the frame's size is known.
#[derive(Clone, Debug, PartialEq)]
pub enum PlannedValue {
    Literal(f32),
    Width,
    Height,
    TargetWidth(Arc<str>),
    TargetHeight(Arc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedDraw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<PlannedValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlannedStep {
    Copy { source: Surface, destination: Surface },
    Draw(PlannedDraw),
}

/// This frame's effects, for what draws them: the targets they name and their steps in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FramePlan {
    pub targets: Vec<TargetSize>,
    pub steps: Vec<PlannedStep>,
}

impl FramePlan {
    /// The target named, where no target of its name is yet.
    fn name_target(&mut self, target: &TargetSize) {
        if !self.targets.iter().any(|t| t.name == target.name) {
            self.targets.push(target.clone());
        }
    }
}

impl FrameEffects {
    /// An effect by its id.
    pub fn effect(&self, id: EffectId) -> &Effect {
        &self.effects[&id]
    }

    /// The first effect of that name (without regard to case) in the screen list.
    pub fn screen_effect(&self, name: &str) -> Option<&Effect> {
        self.screen.find(name, &self.effects).map(|id| self.effect(id))
    }

    fn effect_mut(&mut self, id: EffectId) -> &mut Effect {
        self.effects.get_mut(&id).expect("an effect kept")
    }

    /// An effect's file by its name, for one instance: the file read once and kept ([`EffectFiles::load_effect_file`]),
    /// each load with its own unshared targets ([`loaded`]). None where the game has no such file.
    fn program(&mut self, name: &str, files: &mut dyn EffectFiles) -> Option<Arc<Program>> {
        let read = if name.bytes().all(|b| !b.is_ascii_uppercase()) {
            if let Some(found) = self.library.get(name) {
                found.clone()
            } else {
                let read = files.load_effect_file(name, &mut self.shared_targets);
                self.library.insert(name.to_owned(), read.clone());
                read
            }
        } else {
            let key = name.to_ascii_lowercase();
            if let Some(found) = self.library.get(&key) {
                found.clone()
            } else {
                let read = files.load_effect_file(name, &mut self.shared_targets);
                self.library.insert(key, read.clone());
                read
            }
        };
        read.map(|program| loaded(program, &mut self.shared_targets))
    }

    /// An effect made from its file, off, with what it requires loaded and linked (`LoadFrameBufferEffects` 0x004558F0:
    /// the file read, then its requests processed); none where the game has no such file.
    fn make(&mut self, name: &str, files: &mut dyn EffectFiles) -> Option<EffectId> {
        let program = self.program(name, files)?;
        let requires = self.load_requirements(&program, files);
        let id = EffectId(self.next_id);
        self.next_id += 1;
        self.effects.insert(id, Effect::new(program, requires));
        Some(id)
    }

    /// An effect let go by its owner, out of every list already (`~FrameBufferEffect` 0x004614B0:
    /// `UpdateDependencies(6)`, its requirements released, then detached by `DetachFromRequirements` 0x0045F680, which
    /// here is its leaving the store the dependents are found in).
    fn let_go(&mut self, id: EffectId) {
        self.release_requirements(id);
        self.effects.remove(&id);
    }

    /// The frame effects option (0x00C1E8B5), as the options last gave it.
    pub fn frame_effects_enabled(&self) -> bool {
        self.on
    }

    /// The detail level (0x00BF22C8).
    pub fn detail(&self) -> i32 {
        self.detail
    }

    /// The frame effects' part of `CClientOptions::ApplyChangedOptions` (0x005E1370), given the two options as they now
    /// stand: a changed `EnableFrameBufferEffects` is stored as the option (0x005E1A23), a changed
    /// `GraphicsDetailLevel` through `SetGraphicsDetailLevel` (0x00458ED3). True where either was stored.
    pub fn apply_changed_options(&mut self, on: bool, detail: i32) -> bool {
        if on == self.on && detail == self.detail {
            return false;
        }
        self.on = on;
        self.detail = detail;
        true
    }

    /// The lists that send events this frame, in their order (`TriggerEvent` 0x00456E70): the loaded list, the current
    /// area's where it is switched on, the screen list.
    fn sending_lists(&self) -> impl Iterator<Item = &EffectList> {
        let area = self.current_list().filter(|l| l.switched_on());
        [Some(&self.loaded), area, Some(&self.screen)].into_iter().flatten()
    }

    /// The effects that run this frame, in the order they run.
    fn running(&self) -> impl Iterator<Item = &Effect> {
        let (on, detail) = (self.on, self.detail);
        self.sending_lists()
            .flat_map(|list| list.ids().iter())
            .map(|id| &self.effects[id])
            .filter(move |effect| effect.runs(on, detail))
    }

    /// The names of the effects that run this frame, in the order they draw.
    pub fn running_names(&self) -> Vec<&str> {
        self.running().map(Effect::name).collect()
    }

    /// The frame's begin (event 2 of `TriggerEvent` 0x00456E70): every effect that runs moves its effect time and its
    /// ramps on by the frame's real seconds; the application time adds them too, held while the game is paused
    /// (`AdvanceApplicationTime` 0x0052AE80).
    pub fn begin_frame(&mut self, real: f32, paused: bool) {
        self.engine.frame_time = real;
        if !paused {
            self.engine.application_time += f64::from(real);
        }
        let (on, detail) = (self.on, self.detail);
        let area = self
            .current
            .as_deref()
            .and_then(|tag| self.areas.get(tag))
            .map(areas::AreaEffects::list)
            .filter(|list| list.switched_on());
        let effects = &mut self.effects;
        for list in [Some(&self.loaded), area, Some(&self.screen)].into_iter().flatten() {
            for &id in list.ids() {
                let effect = effects.get_mut(&id).expect("an effect kept");
                if effect.runs(on, detail) {
                    effect.begin_frame(real);
                }
            }
        }
    }

    /// `Renderer::CacheFrameParameters` (0x00455D50) with a scene camera: its far plane is `scene_focalplane`; Paragon
    /// keeps its near plane beside it for its depth of field. A frame with no camera leaves both.
    pub fn cache_camera(&mut self, near: f32, far: f32) {
        self.engine.near = near;
        self.engine.focal_plane = far;
    }

    /// The scene's focal plane as last cached.
    pub fn focal_plane(&self) -> f32 {
        self.engine.focal_plane
    }

    /// The application time (ApplicationTime).
    pub fn application_time(&self) -> f64 {
        self.engine.application_time
    }

    fn runtime_value(&self, effect: &Effect, runtime: Runtime) -> PlannedValue {
        match runtime {
            Runtime::BackBufferWidth => PlannedValue::Width,
            Runtime::BackBufferHeight => PlannedValue::Height,
            Runtime::EffectTime => PlannedValue::Literal(effect.time()),
            Runtime::FocalPlane => PlannedValue::Literal(self.engine.focal_plane),
            Runtime::ApplicationTime => PlannedValue::Literal(self.engine.application_time as f32),
            Runtime::FrameTime => PlannedValue::Literal(self.engine.frame_time),
            Runtime::CameraNear => PlannedValue::Literal(self.engine.near),
        }
    }

    fn value_of(&self, effect: &Effect, source: &Source, out: &mut Vec<PlannedValue>) {
        match source {
            Source::Literal(v) => out.push(PlannedValue::Literal(*v)),
            Source::Float(at) => out.push(PlannedValue::Literal(effect.float_value(*at))),
            Source::Vector(at) => out.extend(effect.vector_value(*at).map(PlannedValue::Literal)),
            Source::TargetSize(name, true) => out.push(PlannedValue::TargetHeight(name.clone())),
            Source::TargetSize(name, false) => out.push(PlannedValue::TargetWidth(name.clone())),
            Source::Runtime(runtime) => out.push(self.runtime_value(effect, *runtime)),
        }
    }

    fn literal_prefix<const N: usize>(&self, effect: &Effect, sources: &[Source]) -> Option<[f32; N]> {
        let mut values = [0.0; N];
        let mut filled = 0;
        for source in sources {
            if filled == N {
                break;
            }
            values[filled] = match source {
                Source::Literal(v) => *v,
                Source::Float(at) => effect.float_value(*at),
                Source::Vector(at) => {
                    let count = (N - filled).min(4);
                    values[filled..filled + count].copy_from_slice(&effect.vector_value(*at)[..count]);
                    filled += count;
                    continue;
                }
                Source::TargetSize(..) => return None,
                Source::Runtime(runtime) => {
                    let PlannedValue::Literal(value) = self.runtime_value(effect, *runtime) else {
                        return None;
                    };
                    value
                }
            };
            filled += 1;
        }
        (filled == N).then_some(values)
    }

    /// The first `N` literals of the last matching running draw that supplies them, without allocating a plan.
    /// A shorter draw or a deferred dimension in its prefix leaves an earlier match intact.
    pub fn active_semantic_literals<const N: usize>(
        &self,
        semantic_matches: impl Fn(usize) -> bool,
    ) -> Option<[f32; N]> {
        let mut found = None;
        for effect in self.running() {
            for step in &effect.program().steps {
                if let Step::Draw(draw) = step
                    && semantic_matches(draw.semantic)
                    && let Some(values) = self.literal_prefix(effect, &draw.values)
                {
                    found = Some(values);
                }
            }
        }
        found
    }

    /// The frame's steps: those of every effect that runs, in the order they run, with their values now; and the
    /// targets they name. An unshared target is its instance's own texture, made at its load (`Create` 0x00461C00 at
    /// 0x00461D03) and kept as long as the instance is, running or not, so every live effect's unshared targets are
    /// named too.
    pub fn plan(&self) -> FramePlan {
        let mut plan = FramePlan::default();
        for effect in self.running() {
            let program = effect.program();
            // An effect with no end-of-frame steps (da_distortion here) makes no target of this plan.
            if program.steps.is_empty() {
                continue;
            }
            for target in &program.targets {
                plan.name_target(target);
            }
            plan.steps.reserve(program.steps.len());
            for step in &program.steps {
                plan.steps.push(match step {
                    Step::Copy { source, destination } => PlannedStep::Copy {
                        source: source.clone(),
                        destination: destination.clone(),
                    },
                    Step::Draw(draw) => {
                        let value_count: usize = draw
                            .values
                            .iter()
                            .map(|source| if matches!(source, Source::Vector(_)) { 4 } else { 1 })
                            .sum();
                        let mut values = Vec::with_capacity(value_count);
                        for source in &draw.values {
                            self.value_of(effect, source, &mut values);
                        }
                        PlannedStep::Draw(PlannedDraw {
                            semantic: draw.semantic,
                            into: draw.into.clone(),
                            inputs: draw.inputs.clone(),
                            values,
                        })
                    }
                });
            }
        }
        for target in self.effects.values().flat_map(|e| &e.program().targets) {
            if !target.shared {
                plan.name_target(target);
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::effect::tests::program;
    use super::*;

    /// Files each copying the back buffer into the shared target `Shared` at the size its name gives (`a`: 4 by 8), or
    /// drawing semantic 0 with the effect time, the focal plane and the application time.
    struct Files;

    impl EffectFiles for Files {
        fn load_effect_file(&mut self, name: &str, _: &mut frame_target::SharedTargets) -> Option<Arc<Program>> {
            let mut file = Program::clone(&program(name, &[]));
            if name == "prefix" {
                file.vectors.push(("rgba".into(), [2.0, 3.0, 4.0, 5.0]));
                let draw = |semantic, values| {
                    Step::Draw(effect_file::Draw {
                        semantic,
                        into: Surface::BackBuffer,
                        inputs: [Texture::None, Texture::None],
                        values,
                    })
                };
                file.steps = vec![
                    draw(0, vec![Source::Vector(0)]),
                    draw(0, vec![Source::Literal(1.0), Source::Vector(0)]),
                    draw(
                        1,
                        [false, true]
                            .map(|height| Source::TargetSize("half".into(), height))
                            .to_vec(),
                    ),
                    draw(
                        2,
                        [Runtime::BackBufferWidth, Runtime::BackBufferHeight]
                            .map(Source::Runtime)
                            .to_vec(),
                    ),
                    draw(3, vec![Source::Literal(9.0)]),
                ];
                return Some(Arc::new(file));
            }
            if name == "draw" {
                file.steps = vec![Step::Draw(effect_file::Draw {
                    semantic: 0,
                    into: Surface::BackBuffer,
                    inputs: [Texture::None, Texture::None],
                    values: [Runtime::EffectTime, Runtime::FocalPlane, Runtime::ApplicationTime]
                        .map(Source::Runtime)
                        .to_vec(),
                })];
                return Some(Arc::new(file));
            }
            let (width, height, layer) = match name {
                "a" => ("4", "8", 0),
                "b" => ("16", "32", 1),
                _ => ("2", "64", 2),
            };
            file.layer = layer;
            file.steps = vec![Step::Copy {
                source: Surface::BackBuffer,
                destination: Surface::Target("Shared".into()),
            }];
            file.targets = vec![TargetSize {
                name: "Shared".into(),
                width: width.to_owned(),
                height: height.to_owned(),
                shared: true,
                own_texture: true,
            }];
            Some(Arc::new(file))
        }
    }

    /// Effects naming one shared target (`RegisterSharedTarget` 0x00458E50, `AdoptShared` 0x00461B30) make one target
    /// of the frame, at the first one's size, which each copies into, in the order they run.
    #[test]
    fn effects_naming_one_target_share_it() {
        let mut e = FrameEffects::default();
        for name in ["a", "b", "c"] {
            e.load_named_by_material(name, &mut Files);
        }
        let plan = e.plan();
        assert_eq!(plan.targets.len(), 1);
        assert_eq!(
            (plan.targets[0].width.as_str(), plan.targets[0].height.as_str()),
            ("4", "8")
        );
        assert_eq!(plan.steps.len(), 3);
        assert!(plan.steps.iter().all(|s| matches!(
            s,
            PlannedStep::Copy { destination: Surface::Target(t), .. } if t.as_ref() == "Shared"
        )));
    }

    /// A draw's engine values are this frame's: the effect's time, the cached focal plane (0x00BF2200, its start value
    /// before any camera), the application time (held while paused, `AdvanceApplicationTime` 0x0052AE80).
    #[test]
    fn a_draw_takes_the_engines_values_now() {
        let mut e = FrameEffects::default();
        e.load_named_by_material("draw", &mut Files);
        let values = |e: &FrameEffects| match &e.plan().steps[0] {
            PlannedStep::Draw(d) => d.values.clone(),
            PlannedStep::Copy { .. } => panic!("a draw"),
        };
        let literal = PlannedValue::Literal;
        assert_eq!(values(&e), [literal(0.0), literal(FOCAL_PLANE_AT_START), literal(0.0)]);
        e.begin_frame(0.5, false);
        e.begin_frame(0.25, true);
        e.cache_camera(0.1, 300.0);
        assert_eq!(values(&e), [literal(0.75), literal(300.0), literal(0.5)]);
        assert_eq!(e.active_semantic_literals::<3>(|s| s == 0), Some([0.75, 300.0, 0.5]));
        assert_eq!(e.active_semantic_literals::<3>(|s| s == 1), None);
    }

    #[test]
    fn literal_prefix_keeps_the_last_complete_match_and_defers_dimensions() {
        use PlannedValue::{Height, TargetHeight, TargetWidth, Width};
        let mut e = FrameEffects::default();
        e.load_named_by_material("prefix", &mut Files);
        assert_eq!(e.active_semantic_literals::<0>(|s| s == 1), Some([]));
        assert_eq!(e.active_semantic_literals::<0>(|s| s == 4), None);
        assert_eq!(e.active_semantic_literals::<3>(|_| true), Some([1.0, 2.0, 3.0]));
        assert_eq!(e.active_semantic_literals::<1>(|_| true), Some([9.0]));
        assert_eq!(e.active_semantic_literals::<1>(|s| s == 1 || s == 2), None);
        assert_eq!(e.active_semantic_literals::<2>(|s| s == 3), None);
        let effect = e.running().next().unwrap();
        let inputs = [Source::Vector(0), Source::Float(usize::MAX)];
        assert_eq!(e.literal_prefix::<2>(effect, &inputs), Some([2.0, 3.0]));
        let plan = e.plan();
        let [PlannedStep::Draw(target), PlannedStep::Draw(back)] = &plan.steps[2..4] else {
            panic!("expected dimension draws");
        };
        assert_eq!(target.values, [TargetWidth("half".into()), TargetHeight("half".into())]);
        assert_eq!(back.values, [Width, Height]);
    }

    #[test]
    fn application_time_is_narrowed_only_after_accumulation() {
        let mut e = FrameEffects::default();
        e.load_named_by_material("draw", &mut Files);
        for dt in [16_777_216.0, 1.0, 1.0, 1.0] {
            e.begin_frame(dt, false);
        }
        assert_eq!(e.application_time(), 16_777_219.0);
        let expected = 16_777_220.0_f32;
        let PlannedStep::Draw(draw) = &e.plan().steps[0] else {
            panic!()
        };
        assert_eq!(draw.values[2], PlannedValue::Literal(expected));
        assert_eq!(
            e.active_semantic_literals::<3>(|_| true).unwrap()[2].to_bits(),
            expected.to_bits()
        );
    }
}
