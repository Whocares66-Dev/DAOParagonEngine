//! Each area's own effects, and which area's are current. An area owns a list for its life (`CCArea` +0x5F4), made once
//! at its load from its layout's `.arl` and its row of the area table, with the name of its colour curve (+0x6B8). One
//! list at a time is current (the pointer 0x00C1E8B0): it is the one a frame runs between the loaded list and the
//! screen list, the one scripts reach, and the one a cut switches off.
//!
//! In order, for an area entered:
//! 1. Its list is made, once (`CCArea::ApplyAreaDataGrade` 0x0067AFD0 from `CCArea::Load` 0x0068B1B0): each of the
//!    `.arl`'s effects its file gives, with the `.arl`'s values unclamped, switched on and added in the file's order,
//!    the list sorted once; then the area's row: its curve's name kept, its four grade values set on the list's
//!    da_hsvmatrix.
//! 2. The controlled creature placed in it selects its list (`CCArea::SelectFrameBufferEffects` 0x0067E350): where
//!    another list is current, each effect of this list eases its floats from the other's effect of the same name over
//!    2 s, and this list becomes current.
//! 3. Its scene made active makes its list current (`CCArea::SetCurrentFrameEffects` 0x0067B1B0) and puts its curve in
//!    force, the default where it names none. Nothing eases by this path: the party picker's stage made current and the
//!    played area made current again at its close come back as they were left.
//! 4. Its destruction (`~CCArea` 0x0068A7E0, after `DestroyContents` 0x00684760) leaves no list current and the default
//!    curve, and lets its effects go. A load or a list swap destroys every area, so the next area entered eases
//!    nothing.
//!
//! Paragon makes an area's list when the area is first shown rather than at its load: every reader of a list reads the
//! current one, so a list not yet current is seen by nothing.

use super::effect::Effect;
use super::effect_file::EffectFiles;
use super::list::EffectList;
use super::{EffectId, FrameEffects};

/// The seconds an area's effects ease from the list current before (0x00AE1998, passed at 0x0067E392).
pub const AREA_BLEND_SECONDS: f32 = 2.0;

/// The effect the area table's grade values are set on (`Find` at 0x0067B03E).
pub const GRADE_EFFECT: &str = "da_hsvmatrix";

/// An area's row of the area table (225), as `ApplyAreaDataGrade` 0x0067AFD0 takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaRow {
    /// The colour curve's texture name (`ColorCurves`), empty where the row names none.
    pub curve: String,
    pub grade: Grade,
}

/// The four grade values of an area's row, set on its da_hsvmatrix's floats of these names: each none where the row's
/// cell gives no float (`ApplyAreaDataGrade` 0x0067AFD0 sets each only where its own `GetFloat` answers), the float
/// then left as the layout gave it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub brightness: Option<f32>,
    pub contrast: Option<f32>,
    pub hue: Option<f32>,
    pub saturation: Option<f32>,
}

/// One area's effects: its list and its curve's name.
#[derive(Clone, Debug, Default)]
pub struct AreaEffects {
    list: EffectList,
    curve: String,
}

impl AreaEffects {
    pub(super) fn list(&self) -> &EffectList {
        &self.list
    }
}

/// The curve `SetCurrentFrameEffects` 0x0067B1B0 puts in force for an area whose curve has this name: the area's own
/// (`SetAreaColorCurve` 0x00458990) where the name is not empty (+0x6CC), else none and the default is drawn
/// (`ClearAreaColorCurve` 0x00458A10).
pub fn curve_in_force(curve: Option<&str>) -> Option<&str> {
    curve.filter(|c| !c.is_empty())
}

impl FrameEffects {
    /// Whether the area's list is made.
    pub fn has_area(&self, area: &str) -> bool {
        self.areas.contains_key(area)
    }

    /// The area's list made from its layout's effects (each its name and its `.arl` values) and its row of the area
    /// table (`ApplyAreaDataGrade` 0x0067AFD0), once: an area's list is never made again while the area lives.
    ///
    /// Each effect (`LoadFBEffectFromGFF` 0x00457DF0): the effect of that name loaded, its floats of exactly the names
    /// the `.arl` gives set as given (`SetValue` 0x0045ED90: no clamp), switched on (0x004583F6) and added unsorted
    /// (`LoadFile` 0x004582B0); an effect whose file gives nothing is passed over. The list is sorted once at the end.
    /// Then, where the list has a da_hsvmatrix (the first of that name in any case) and the area has a row, its four
    /// values are set on its floats of exactly those names (`SetFloatParameter` 0x0067A1D0). A vector resource's
    /// override (kind 4, the value's four floats) is not given by DAOLib's layout reader and would be left at its
    /// file's; no shipped layout has one: the install's 216 `.arl` name only da_bloom, da_hsvmatrix, da_fade and
    /// da_dof, whose exposed resources are all floats (census 2026-12-04).
    pub fn load_area<'a>(
        &mut self,
        area: &str,
        effects: impl IntoIterator<Item = (&'a str, &'a [(String, f32)])>,
        row: Option<&AreaRow>,
        files: &mut dyn EffectFiles,
    ) {
        if self.has_area(area) {
            return;
        }
        let mut list = EffectList::default();
        for (name, values) in effects {
            let Some(id) = self.make(name, files) else { continue };
            for (parameter, value) in values {
                self.effect_mut(id).set_value(parameter, *value);
            }
            self.set_enabled(id, true);
            list.push(id);
        }
        list.sort(&self.effects);
        if let Some(row) = row
            && let Some(matrix) = list.find(GRADE_EFFECT, &self.effects)
        {
            let grade = row.grade;
            let matrix = self.effect_mut(matrix);
            for (name, value) in [
                ("Brightness", grade.brightness),
                ("Contrast", grade.contrast),
                ("Hue", grade.hue),
                ("Saturation", grade.saturation),
            ] {
                if let Some(value) = value {
                    matrix.set_value(name, value);
                }
            }
        }
        let curve = row.map_or_default(|r| r.curve.clone());
        self.areas.insert(area.to_owned(), AreaEffects { list, curve });
    }

    /// The area's scene made active (`CCArea::SetCurrentFrameEffects(true)` 0x0067B1B0, from `SetSceneActive`
    /// 0x0067C3B0): its list current and its curve in force; nothing eases. An area with no list made changes nothing.
    pub fn set_scene_active(&mut self, area: &str) {
        let Some(own) = self.areas.get(area) else { return };
        let next_curve = curve_in_force(Some(&own.curve));
        if self.curve.as_deref() != next_curve {
            self.curve = next_curve.map(str::to_owned);
        }
        if self.current.as_deref() != Some(area) {
            self.current = Some(area.to_owned());
        }
    }

    /// The controlled creature placed in the area, or changing room in it, or the explore mode entered
    /// (`CCArea::SelectFrameBufferEffects` 0x0067E350 from `SetFocusObject` 0x0067F5C0): where another area's list is
    /// current, the area's list eases from it over [`AREA_BLEND_SECONDS`] (`BlendValuesFrom` 0x00456EE0: each effect
    /// from the other list's first of its name without regard to case); then the area's list is current. The curve is
    /// not changed. A room's own list is never filled in the shipped game, so the area's is always the one chosen.
    pub fn select_for_focus(&mut self, area: &str) {
        let Some(own) = self.areas.get(area) else { return };
        if self.current.as_deref() == Some(area) {
            return;
        }
        if let Some(old) = self.current_list() {
            let pairs: Vec<(EffectId, EffectId)> = own
                .list
                .ids()
                .iter()
                .filter_map(|&id| {
                    let from = old.find(self.effects[&id].name(), &self.effects)?;
                    Some((id, from))
                })
                .collect();
            for (id, from) in pairs {
                if id == from {
                    let snapshot = self.effects[&from].clone();
                    self.effect_mut(id).blend_from(&snapshot, AREA_BLEND_SECONDS);
                } else if let Some(mut target) = self.effects.remove(&id) {
                    if let Some(source) = self.effects.get(&from) {
                        target.blend_from(source, AREA_BLEND_SECONDS);
                    }
                    self.effects.insert(id, target);
                }
            }
        }
        self.current = Some(area.to_owned());
    }

    /// The area destroyed (`~CCArea` 0x0068A7E0): `SetCurrentFrameEffects(false)` leaves no list current,
    /// `ClearAreaColorCurve` puts the default curve in force, and the list's effects go with it (`DeleteAll`
    /// 0x00457860).
    pub fn destroy_area(&mut self, area: &str) {
        self.current = None;
        self.curve = None;
        if let Some(mut own) = self.areas.remove(area) {
            for id in own.list.take_all().into_iter().rev() {
                self.let_go(id);
            }
        }
    }

    /// Every area destroyed, as a game's load or a module's unload does (`DestroyContents` 0x00684760 on each).
    pub fn drop_area_lists(&mut self) {
        self.current = None;
        self.curve = None;
        let mut drained: Vec<(String, AreaEffects)> = self.areas.drain().collect();
        drained.sort_by(|(a, _), (b, _)| a.cmp(b));
        for (_, mut own) in drained {
            for id in own.list.take_all().into_iter().rev() {
                self.let_go(id);
            }
        }
    }

    /// The area whose list is current.
    pub fn current_area(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub(super) fn current_list(&self) -> Option<&EffectList> {
        self.areas.get(self.current.as_deref()?).map(|a| &a.list)
    }

    /// The colour curve in force by its texture's name; none for the default `da_defaultcc`.
    pub fn curve(&self) -> Option<&str> {
        self.curve.as_deref()
    }

    /// The first effect of that name (without regard to case) in an area's list.
    pub fn area_effect(&self, area: &str, name: &str) -> Option<&Effect> {
        let list = &self.areas.get(area)?.list;
        list.find(name, &self.effects).map(|id| self.effect(id))
    }

    /// The current list's effect of that name, as a script finds it.
    fn current_effect(&self, name: &str) -> Option<EffectId> {
        self.current_list()?.find(name, &self.effects)
    }

    /// `FB_SetEffectResource` (0x00651880), before the command returns: on the current list, the first effect of that
    /// name without regard to case, its float of exactly that name set as given (`SetValue` 0x0045ED90: unclamped, a
    /// ramp stopped). A name that finds nothing, or a resource that is no float, changes nothing.
    pub fn set_effect_resource(&mut self, effect: &str, resource: &str, value: f32) {
        if let Some(id) = self.current_effect(effect) {
            self.effect_mut(id).set_float(resource, value);
        }
    }

    /// `FB_SetEffectEnabled` (0x006519B0), before the command returns: the current list's effect of that name switched
    /// on or off (`SetEnabled` 0x0045FA10, with its requirements).
    pub fn set_effect_enabled(&mut self, effect: &str, enabled: bool) {
        if let Some(id) = self.current_effect(effect) {
            self.set_enabled(id, enabled);
        }
    }

    /// A cut's level effects: `CutscenePlayer::Load` (0x007E1910) stores the cut's CutsceneEnableLevelFBEs in the
    /// current list's switch (0x007E214E), and its teardown (0x007E10A0) stores 1 (0x007E17C4). No list current:
    /// nothing.
    pub fn set_level_effects(&mut self, on: bool) {
        if let Some(area) = self.current.as_deref()
            && let Some(own) = self.areas.get_mut(area)
        {
            own.list.switch(on);
        }
    }

    /// Whether the current list sends anything; true with none current.
    pub fn level_effects_on(&self) -> bool {
        self.current_list().is_none_or(EffectList::switched_on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0067B1DA: an area naming a curve has that curve; 0x0067B1CB: an empty name, or no row, the default.
    #[test]
    fn an_area_naming_a_curve_has_it_and_none_the_default() {
        assert_eq!(curve_in_force(Some("cc_camp")), Some("cc_camp"));
        assert_eq!(curve_in_force(Some("")), None);
        assert_eq!(curve_in_force(None), None);
    }

    use crate::frame_effects::effect::tests::program;
    use crate::frame_effects::effect_file::Program;
    use crate::frame_target::SharedTargets;
    use std::sync::Arc;

    /// Files named as asked, each with the four grade floats at 0.5, the case of the name kept.
    struct Graded;

    impl EffectFiles for Graded {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            Some(program(
                name,
                &[
                    ("Brightness", 0.5),
                    ("Contrast", 0.5),
                    ("Hue", 0.5),
                    ("Saturation", 0.5),
                ],
            ))
        }
    }

    fn row() -> AreaRow {
        AreaRow {
            curve: String::new(),
            grade: Grade {
                brightness: Some(1.25),
                contrast: Some(1.5),
                hue: Some(4.0),
                saturation: Some(0.75),
            },
        }
    }

    /// `ApplyAreaDataGrade` 0x0067AFD0 sets the row's values on da_hsvmatrix alone (`Find` 0x00456CA0 at 0x0067B03E):
    /// another effect with the same floats keeps its own.
    #[test]
    fn the_row_grades_the_matrix_alone() {
        let mut e = FrameEffects::default();
        let none: &[(String, f32)] = &[];
        let arl = [("da_tint", none), ("da_hsvmatrix", none)];
        e.load_area("area", arl.iter().copied(), Some(&row()), &mut Graded);
        let brightness = |name: &str| e.area_effect("area", name).and_then(|x| x.float("Brightness"));
        assert_eq!(
            (brightness("da_hsvmatrix"), brightness("da_tint")),
            (Some(1.25), Some(0.5))
        );
    }

    /// When an area's row gives no float in a grade column, its da_hsvmatrix shall keep that float as the layout gave
    /// it, the row's other columns set all the same. [`ApplyAreaDataGrade` 0x0067AFD0: each `GetFloat` tested on its
    /// own before its `SetFloatParameter` 0x0067A1D0]
    #[test]
    fn a_column_the_row_does_not_give_keeps_the_layouts_float() {
        let mut e = FrameEffects::default();
        let layout = [("Contrast".to_owned(), 2.0)];
        let arl = [("da_hsvmatrix", &layout[..])];
        let mut row = row();
        row.grade.contrast = None;
        row.grade.hue = None;
        e.load_area("area", arl.iter().copied(), Some(&row), &mut Graded);
        let float = |name: &str| e.area_effect("area", "da_hsvmatrix").and_then(|x| x.float(name));
        assert_eq!(
            [
                float("Brightness"),
                float("Contrast"),
                float("Hue"),
                float("Saturation")
            ],
            [Some(1.25), Some(2.0), Some(0.5), Some(0.75)]
        );
    }
}
