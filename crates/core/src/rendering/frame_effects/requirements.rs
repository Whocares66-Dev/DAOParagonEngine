//! What an effect requires, and switching an effect on and off. An effect's file names other effects in `<requires>`;
//! each is loaded once into the loaded list, shared by every effect that requires it, and linked both ways
//! (`ProcessFBEffectRequests` 0x004578D0, `MergeLoadedFBEffects` 0x00457430). Switching an effect on switches on what it
//! requires; switching it off, or letting it go, switches off each requirement no other enabled effect still needs
//! (`SetEnabled` 0x0045FA10, `UpdateDependencies` 0x0045F870).
//!
//! In order, when an effect is made: its file's requirements are loaded, the last one its file writes first (the request
//! queue is drained from its back), each one's own before it, each added to the loaded list and the list sorted. When it
//! is switched on: the start event, then each requirement that is off switched on, and theirs. When it is switched off:
//! each requirement released unless another enabled effect requires it, and its own requirements released after it.

use super::effect_file::{EffectFiles, Program};
use super::{EffectId, FrameEffects};

impl FrameEffects {
    /// The requirements of an effect being made, loaded into the loaded list where they are not there yet, and given back
    /// to link (its +0x70). `ProcessFBEffectRequests` 0x004578D0 takes the queue from its last request to its first (the
    /// index counting down, 0x00457989 to 0x00457A48), so the last `<requires>` of the file is loaded and sorted in first;
    /// each one's own requirements are loaded before it (`LoadFrameBufferEffects` 0x004558F0 processes the requests its file
    /// queued before `MergeLoadedFBEffects` adds it at 0x004579FD). An effect already in the loaded list by name (without
    /// regard to case) is linked, not loaded again (`ApplyFBEffectRequestToLoaded` 0x00457590); a name no file gives links
    /// nothing. A request names only its effect (`FBEffectRequest` 0x00455C70); Paragon's reader gives one effect a file,
    /// named after it.
    pub(super) fn load_requirements(&mut self, program: &Program, files: &mut dyn EffectFiles) -> Vec<EffectId> {
        let mut linked = Vec::new();
        for name in program.requires.iter().rev() {
            let found = self.loaded.find(name, |id| &self.effects[&id]);
            let required = match found {
                Some(id) => Some(id),
                None => self.make(name, files).inspect(|&id| {
                    self.loaded.add(id, true, |e| self.effects[&e].program().layer);
                }),
            };
            linked.extend(required);
        }
        linked
    }

    /// A material's effect parameter at its load (`MaterialEffectParamTemp::Build` 0x00509FB0): the effect it names
    /// loaded into the loaded list where it is not there (0x00457AA0, 0x004578D0), found again by name without regard to
    /// case (`FindFrameBufferEffect` 0x00456E60), and switched on (`SetEnabled(true)` at 0x0050A015), which switches on
    /// what it requires. The renderer's start does this for `DistortionMaskDiffuse.mat`'s da_distortion
    /// (`LoadStandardMaterials` 0x004F8500). A name no file gives switches nothing.
    pub fn load_named_by_material(&mut self, name: &str, files: &mut dyn EffectFiles) {
        if self.loaded.find(name, |id| &self.effects[&id]).is_none()
            && let Some(id) = self.make(name, files)
        {
            self.loaded.add(id, true, |e| self.effects[&e].program().layer);
        }
        if let Some(id) = self.loaded.find(name, |id| &self.effects[&id]) {
            self.set_enabled(id, true);
        }
    }

    /// The first effect of that name (without regard to case) in the loaded list (`FindFrameBufferEffect` 0x00456E60).
    pub fn loaded_effect(&self, name: &str) -> Option<&super::effect::Effect> {
        self.loaded
            .find(name, |id| &self.effects[&id])
            .map(|id| self.effect(id))
    }

    /// `FrameBufferEffect::SetEnabled` 0x0045FA10: the byte stored, and nothing more where it did not change. On a rising
    /// edge the start event (which `Run` 0x004600B0 passes on by the detail floor alone, not by the option or the list's
    /// switch) puts the effect time to 0, then `UpdateDependencies(1)` switches its requirements on; on a falling edge
    /// `UpdateDependencies(2)` releases them (the stop event reaches nothing, the byte being cleared first).
    pub(super) fn set_enabled(&mut self, id: EffectId, enabled: bool) {
        let detail = self.detail;
        if !self.effect_mut(id).store_enabled(enabled, detail) {
            return;
        }
        if enabled {
            self.enable_requirements(id);
        } else {
            self.release_requirements(id);
        }
    }

    /// `EnableDependencies` 0x0045F310: each requirement that is off (0x0045F355) switched on, and its own requirements.
    fn enable_requirements(&mut self, id: EffectId) {
        for required in self.effect(id).requires().to_vec() {
            if !self.effect(required).enabled() {
                self.set_enabled(required, true);
                self.enable_requirements(required);
            }
        }
    }

    /// `ReleaseRequirements` 0x0045FAE0: each requirement that no enabled effect but this one requires (the scan of its
    /// dependents, skipping this one, 0x0045FB87) switched off, and its own requirements released, even where it was off
    /// already.
    pub(super) fn release_requirements(&mut self, id: EffectId) {
        for required in self.effect(id).requires().to_vec() {
            if !self.required_by_another(required, id) {
                self.set_enabled(required, false);
                self.release_requirements(required);
            }
        }
    }

    /// Whether an enabled effect other than `except` requires `required`: its dependents are every live effect that
    /// requires it, listed or not (+0x60).
    fn required_by_another(&self, required: EffectId, except: EffectId) -> bool {
        self.effects
            .iter()
            .any(|(&id, e)| id != except && e.enabled() && e.requires().contains(&required))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::frame_effects::effect::tests::program;
    use crate::rendering::frame_target::SharedTargets;
    use std::sync::Arc;

    /// Effect files by name: each its layer and what it requires; and how many times a file was asked for.
    #[derive(Default)]
    struct Files {
        files: Vec<(&'static str, u32, &'static [&'static str])>,
        asked: usize,
    }

    impl EffectFiles for Files {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            self.asked += 1;
            let &(id, layer, requires) = self.files.iter().find(|(id, ..)| *id == name)?;
            let mut file = Program::clone(&program(id, &[]));
            file.layer = layer;
            file.requires = requires.iter().map(|r| (*r).to_owned()).collect();
            Some(Arc::new(file))
        }
    }

    fn loaded_names(e: &FrameEffects) -> Vec<&str> {
        e.loaded.ids().iter().map(|id| e.effect(*id).name()).collect()
    }

    fn id_of(e: &FrameEffects, name: &str) -> EffectId {
        *e.effects.iter().find(|(_, x)| x.name() == name).expect("made").0
    }

    /// `ProcessFBEffectRequests` 0x004578D0 drains its queue from the back, each request's own requirements loaded before
    /// it (0x004579FD), each add sorting the loaded list (0x00457571); a request no file gives adds nothing and the drain
    /// goes on (0x00457A48); an effect already loaded is linked, not loaded again (0x00457590). The loaded list after a
    /// material names `e`, case by case.
    #[test]
    fn requirements_load_last_first_each_ones_own_before_it() {
        type Case = (
            &'static str,
            Vec<(&'static str, u32, &'static [&'static str])>,
            Vec<&'static str>,
        );
        let cases: Vec<Case> = vec![
            (
                "the last written first",
                vec![("e", 5, &["x", "y"]), ("x", 5, &[]), ("y", 5, &[])],
                vec!["e", "y", "x"],
            ),
            (
                "a requirement's own first",
                vec![("e", 5, &["r"]), ("r", 5, &["q"]), ("q", 5, &[])],
                vec!["e", "q", "r"],
            ),
            (
                "past a file that gives nothing",
                vec![("e", 5, &["x", "missing"]), ("x", 5, &[])],
                vec!["e", "x"],
            ),
            (
                "three of one layer",
                vec![("e", 5, &["a", "b", "c"]), ("a", 5, &[]), ("b", 5, &[]), ("c", 5, &[])],
                vec!["e", "b", "c", "a"],
            ),
        ];
        for (case, files, want) in cases {
            let mut e = FrameEffects::default();
            e.load_named_by_material("e", &mut Files { files, asked: 0 });
            assert_eq!(loaded_names(&e), want, "{case}");
            assert!(e.running_names().len() == want.len(), "{case}: all on with e");
        }
    }

    /// Two effects requiring one share it (0x00457590); a file read once for all its loads, the one that gave nothing too
    /// (0x004579E3, 0x00456280).
    #[test]
    fn a_requirement_is_loaded_once_and_its_file_read_once() {
        let mut files = Files {
            files: vec![
                ("a", 1, &["shared", "missing"]),
                ("b", 2, &["shared", "missing"]),
                ("shared", 0, &[]),
            ],
            asked: 0,
        };
        let mut e = FrameEffects::default();
        e.load_named_by_material("a", &mut files);
        e.load_named_by_material("b", &mut files);
        e.load_named_by_material("B", &mut files);
        assert_eq!(loaded_names(&e), ["shared", "a", "b"]);
        assert_eq!(files.asked, 4, "a, shared, missing, b: each once");
    }

    /// `ReleaseRequirements` 0x0045FAE0 carries down a chain through a link already off, and weighs each requirement on its
    /// own (the loop over +0x74): one another enabled dependent holds stays on.
    #[test]
    fn a_release_carries_down_and_weighs_each_requirement() {
        for mid_on in [true, false] {
            let mut e = FrameEffects::default();
            let mut files = Files {
                files: vec![("a", 0, &["mid"]), ("mid", 0, &["base"]), ("base", 0, &[])],
                asked: 0,
            };
            e.load_named_by_material("a", &mut files);
            let (a, mid, base) = (id_of(&e, "a"), id_of(&e, "mid"), id_of(&e, "base"));
            e.effect_mut(mid).store_enabled(mid_on, 0);
            e.set_enabled(a, false);
            assert!(
                !e.effect(mid).enabled() && !e.effect(base).enabled(),
                "mid on: {mid_on}"
            );
        }
        let mut e = FrameEffects::default();
        let mut files = Files {
            files: vec![
                ("a", 0, &["shared", "own"]),
                ("b", 0, &["shared"]),
                ("shared", 0, &[]),
                ("own", 0, &[]),
            ],
            asked: 0,
        };
        e.load_named_by_material("a", &mut files);
        e.load_named_by_material("b", &mut files);
        e.set_enabled(id_of(&e, "a"), false);
        assert!(e.effect(id_of(&e, "shared")).enabled());
        assert!(!e.effect(id_of(&e, "own")).enabled());
    }

    /// `SetEnabled` 0x0045FA10's start reaches an effect by its detail floor alone (`Run` 0x004600B0), not by the option
    /// (0x00456C10): switched on with the option off its time is 0; above the detail level it keeps its time.
    #[test]
    fn the_start_asks_the_detail_floor_alone() {
        let mut e = FrameEffects::default();
        let mut files = Files {
            files: vec![("a", 0, &[])],
            asked: 0,
        };
        e.load_named_by_material("a", &mut files);
        let a = id_of(&e, "a");
        e.begin_frame(1.0, false);
        e.set_enabled(a, false);
        e.apply_changed_options(false, 2);
        e.set_enabled(a, true);
        assert_eq!(e.effect(a).time(), 0.0);
        e.apply_changed_options(true, 2);
        e.begin_frame(1.0, false);
        e.set_enabled(a, false);
        e.apply_changed_options(true, -1);
        e.set_enabled(a, true);
        assert_eq!(e.effect(a).time(), 1.0, "its floor of 0 above the detail level of -1");
    }

    /// `MaterialEffectParamTemp::Build` 0x00509FB0 switches the effect it finds on again (0x0050A015), in any case.
    #[test]
    fn a_material_switches_its_effect_on_again() {
        let mut e = FrameEffects::default();
        let mut files = Files {
            files: vec![("named", 0, &["req"]), ("req", 0, &[])],
            asked: 0,
        };
        e.load_named_by_material("named", &mut files);
        let named = id_of(&e, "named");
        e.set_enabled(named, false);
        assert!(!e.effect(id_of(&e, "req")).enabled());
        e.load_named_by_material("NAMED", &mut files);
        assert!(e.effect(named).enabled() && e.effect(id_of(&e, "req")).enabled());
        assert_eq!(loaded_names(&e), ["named", "req"], "one effect, the tie reversed");
    }
}
