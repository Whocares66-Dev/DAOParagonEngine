//! A conversation's depth of field: the dialogue mode's own da_dof (`GameModeDialog` +0x2CC), made once with the mode
//! (`GameModeDialog::InitDepthOfField` 0x0068FA70, from its constructor 0x00690E70), on, with the values of one row of
//! the conversation tables. It is in the screen list exactly while a line shown has no cut of its own: each line shown
//! takes it out first (`ShowLine` 0x0068E250's head, 0x0068E2A5) and puts it back with the sort on the branch of a line
//! with no cut (0x0068E6EB); the mode's leave takes it out (`Leave` 0x006910D0). It never fades, and keeps its time
//! from line to line. The per-frame `focus` the mode offers it (`Update` 0x0068DDD0) names no parameter of the shipped
//! da_dof, so nothing is written.

use super::FrameEffects;
use super::effect_file::EffectFiles;

/// The dialogue's effect file (`s_effectName`, 0x00AD0F90).
pub const DIALOGUE_DOF_EFFECT: &str = "da_dof";

/// The dialogue's depth of field's values, conversation_dof_values: m2da_base 203, the merged table
/// `GdaStore::FindTable` gives (`PUSH 0xcb` at 0x0068FB40).
pub const DOF_VALUES_TABLE: i32 = 0xCB;

/// The column of [`DOF_VALUES_TABLE`] whose negative cell marks the dialogue's row (the string at 0x00B0E488).
pub const DOF_FOCUS_DISTANCE: &str = "FocusDistance";

/// The names of the da_dof floats the dialogue sets, conversation_dof_parameters: m2da_base 204, the merged table
/// (`PUSH 0xcc` at 0x0068FC03).
pub const DOF_PARAMETERS_TABLE: i32 = 0xCC;

/// The column of [`DOF_PARAMETERS_TABLE`] that names a float (the string at 0x00AF4F00).
pub const DOF_PARAMETER: &str = "Parameter";

/// `GameModeDialog::InitDepthOfField` (0x0068FA70), from GameModeDialog's constructor: the values the dialogue's own
/// da_dof is given, once, each a float's name and its value, in the parameters' table's order.
/// - The dialogue's row is the first of [`DOF_VALUES_TABLE`]'s `value_rows` rows, by index in the merged table's row
///   vector (0 up, `ADD EDI,0x1` at 0x0068FBEC; the host's rows sorted by ID), whose [`DOF_FOCUS_DISTANCE`] reads (the
///   float getter by row index, slot +0x34, at 0x0068FBD2) and is below 0 (`FLDZ; FCOMP; TEST AH,0x41` at 0x0068FBD8:
///   0 and NaN are not); none where no row is. `value`: that getter, by row index and column name.
/// - Each of `parameters`, the [`DOF_PARAMETER`] cells of [`DOF_PARAMETERS_TABLE`] in its rows' order (the string
///   getter, slot +0x30, at 0x0068FCAD; a row with none is passed over), is set to the dialogue's row's cell in the
///   column so named, in any case (lowered and hashed, 0x0068FCC0 to 0x0068FCE1), where that cell reads (0x0068FCEE).
///   With no dialogue's row (-1, 0x0068FB45) no cell reads and nothing is set: the effect is still there, enabled, with
///   its file's values (`SetEnabled(true)` at 0x0068FB32).
///
/// The values are set by the name as the parameters' table spells it (`FindResource` 0x004602D0 at 0x0068FD16, an exact
/// map lookup) and by `SetValue` 0x0045ED90, unclamped ([`FrameEffects::make_dialogue_dof`]).
pub fn dialogue_dof_values(
    value_rows: usize,
    value: impl Fn(usize, &str) -> Option<f32>,
    parameters: impl IntoIterator<Item = String>,
) -> Vec<(String, f32)> {
    let row = (0..value_rows).find(|&row| value(row, DOF_FOCUS_DISTANCE).is_some_and(|f| f < 0.0));
    parameters
        .into_iter()
        .filter_map(|name| {
            let v = value(row?, &name)?;
            Some((name, v))
        })
        .collect()
}

impl FrameEffects {
    /// `InitDepthOfField` 0x0068FA70: da_dof made, switched on (0x0068FB32), its values set; in no list yet. With no
    /// such file the mode has none (0x0068FB2A).
    pub fn make_dialogue_dof(&mut self, values: &[(String, f32)], files: &mut dyn EffectFiles) {
        let Some(dof) = self.make(DIALOGUE_DOF_EFFECT, files) else {
            return;
        };
        self.set_enabled(dof, true);
        for (name, value) in values {
            self.effect_mut(dof).set_value(name, *value);
        }
        self.dialogue_dof = Some(dof);
    }

    /// The dialogue's depth of field in the screen list or out of it: in while a line shown has the engine's own camera
    /// (no cut), out while a line has a cut and once the mode is left. The host gives the state each frame, so only a
    /// change moves it: taken out (`VectorRemoveValue` at 0x0068E2A5), or added with the sort (0x0068E6EB). `ShowLine`
    /// takes it out and puts it back at every line; a run of no-cut lines here keeps it listed, so the screen list is
    /// not sorted again between them.
    pub fn list_dialogue_dof(&mut self, listed: bool) {
        let Some(dof) = self.dialogue_dof else { return };
        if self.screen.contains(dof) == listed {
            return;
        }
        if listed {
            self.screen.add(dof, &self.effects);
        } else {
            self.screen.remove(dof);
        }
    }

    /// The dialogue's depth of field, where its file was found.
    pub fn dialogue_dof(&self) -> Option<&super::effect::Effect> {
        self.dialogue_dof.map(|id| self.effect(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::frame_effects::effect::tests::program;
    use crate::rendering::frame_effects::effect_file::Program;
    use crate::rendering::frame_target::SharedTargets;
    use std::sync::Arc;

    /// The conversation table's rows, each its cells by column (matched in any case, as the column lookup lowers the
    /// name).
    fn table(rows: &[&[(&str, f32)]]) -> impl Fn(usize, &str) -> Option<f32> {
        let rows: Vec<Vec<(String, f32)>> = rows
            .iter()
            .map(|r| r.iter().map(|&(c, v)| (c.to_owned(), v)).collect())
            .collect();
        move |row, column| {
            rows.get(row)?
                .iter()
                .find(|(c, _)| c.eq_ignore_ascii_case(column))
                .map(|&(_, v)| v)
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    /// `InitDepthOfField` 0x0068FA70's walk of the two tables, case by case.
    #[test]
    fn the_dialogues_row_and_its_named_columns() {
        type Case<'a> = (
            &'a str,
            Vec<&'a [(&'a str, f32)]>,
            usize,
            Vec<&'a str>,
            Vec<(&'a str, f32)>,
        );
        const FD: &str = DOF_FOCUS_DISTANCE;
        let cases: Vec<Case> = vec![
            // 0x0068FBD8: 0 and NaN are not below 0.
            (
                "the first row whose FocusDistance reads and is below 0, the search stopping there",
                vec![
                    &[(FD, 0.0), ("X", 1.0)],
                    &[(FD, f32::NAN), ("X", 2.0)],
                    &[("X", 3.0)],
                    &[(FD, -1.0), ("X", 5.0)],
                    &[(FD, -2.0), ("X", 6.0)],
                ],
                5,
                vec!["X"],
                vec![("X", 5.0)],
            ),
            (
                "only the table's rows are searched (0x0068FBEF)",
                vec![&[(FD, 1.0)], &[(FD, -1.0), ("X", 2.0)]],
                1,
                vec!["X"],
                vec![],
            ),
            (
                "an empty table has no row (0x0068FBC2)",
                vec![&[(FD, -1.0), ("X", 2.0)]],
                0,
                vec!["X"],
                vec![],
            ),
            // 0x0068FCC0 to 0x0068FD11.
            (
                "each parameter in the parameters' table's order, its column in any case, its own spelling kept",
                vec![&[(FD, -1.0), ("NearFade", 7.0), ("FarFade", 9.0)]],
                1,
                vec!["FarFade", "nearfade"],
                vec![("FarFade", 9.0), ("nearfade", 7.0)],
            ),
            (
                "a parameter with no cell passed over (0x0068FD05)",
                vec![&[(FD, -1.0), ("A", 1.0), ("B", 2.0)]],
                1,
                vec!["A", "Gone", "B"],
                vec![("A", 1.0), ("B", 2.0)],
            ),
            (
                "FocusDistance set only where the parameters name it",
                vec![&[(FD, -1.0), ("A", 1.0)]],
                1,
                vec![FD],
                vec![(FD, -1.0)],
            ),
            (
                "no row below 0: nothing set (0x0068FB45)",
                vec![&[(FD, 1.0), ("A", 7.0)]],
                1,
                vec!["A"],
                vec![],
            ),
        ];
        for (case, rows, count, parameters, want) in cases {
            let got = dialogue_dof_values(count, table(&rows), names(&parameters));
            let want: Vec<(String, f32)> = want.into_iter().map(|(n, v)| (n.to_owned(), v)).collect();
            assert_eq!(got, want, "{case}");
        }
    }

    struct Dof;

    impl EffectFiles for Dof {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            (name == DIALOGUE_DOF_EFFECT).then(|| program(DIALOGUE_DOF_EFFECT, &[("NearFade", 1.0), ("FarFade", 2.0)]))
        }
    }

    /// `FindResource` (0x004602D0 at 0x0068FD16) takes the name exactly: another case or no float sets nothing; the
    /// float spelt as the file spells it is set unclamped; with no values the effect is still made and on (0x0068FB32).
    #[test]
    fn the_values_go_to_the_floats_spelt_exactly() {
        let mut e = FrameEffects::default();
        let given = [
            ("nearfade".to_owned(), 7.0),
            ("FarFade".to_owned(), -30.0),
            ("Missing".to_owned(), 4.0),
        ];
        e.make_dialogue_dof(&given, &mut Dof);
        let dof = e.dialogue_dof().expect("made");
        assert_eq!(
            (dof.float("NearFade"), dof.float("FarFade"), dof.float("Missing")),
            (Some(1.0), Some(-30.0), None)
        );
        let mut e = FrameEffects::default();
        e.make_dialogue_dof(&[], &mut Dof);
        let dof = e.dialogue_dof().expect("made");
        assert!(dof.enabled());
        assert_eq!(dof.float("FarFade"), Some(2.0));
    }
}
