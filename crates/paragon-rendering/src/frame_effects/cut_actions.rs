//! A cut's frame-buffer-effect actions (`EC::Cutscene::Actor::ActionFrameBufferEffect`, action type 19): each live
//! action has its own instance of its effect in the screen list, keyed by its actor and its place in the actor's
//! actions.
//!
//! In order, each frame the cut plays ([`FrameEffects::update_cut_actions`], given the live actions):
//! 1. An action no longer live (its local time reached its length, or the cut reset or let go) is taken out of the
//!    screen list (`Update` 0x007D4500's end, `Reset` 0x007D4800, `~ActionFrameBufferEffect` 0x007D96D0), and its
//!    instance let go.
//! 2. A live action without an instance has one made (the constructor 0x007DBB60: its effect loaded, its `Time` held
//!    where that is the effect time, switched on) and added to the screen list with the sort (0x007D4525).
//! 3. Every live action: its instance on exactly while its actor is the cut's master or the active camera's actor, each
//!    float at its curve or its value, each vector written whole, and `Time` the action's local time.
//!
//! Paragon lets an action's instance go when the action stops being live; the exe keeps it until the action is
//! destroyed, so an action live again after a reset of its cut starts from a new instance here. Which actions are live,
//! and their local times and curves, is the cut player's.

use super::FrameEffects;
use super::effect::Effect;
use super::effect_file::EffectFiles;

/// Which action an instance is: its actor and the action's place among the actor's actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutAction {
    pub actor: usize,
    pub action: usize,
}

/// An action's effect this frame (0x007D4500): its parameters as its file gives them, its curves at this frame's time,
/// its own time, and whether its actor enables it.
#[derive(Clone, Debug, Default)]
pub struct CutEffect {
    pub actor: usize,
    pub action: usize,
    pub effect: String,
    pub enabled: bool,
    /// tLocal: the cut's time less the action's start.
    pub time: f32,
    /// The action's parameter list (field 0x1592), in the file's order.
    pub parameters: Vec<CutParameter>,
    /// Each of the action's curves at this frame (`Action::EvalCurve` 0x007D30B0, the curve at start + tLocal), by
    /// number.
    pub curves: Vec<f32>,
}

/// One element of an action's parameter list, as the constructor 0x007DBB60 reads it: its name (0x1593), its value
/// (0x1594), the curve that moves it (0x1595, none for the byte 0xFF) and, for a vector, its element (0x1596).
#[derive(Clone, Debug, Default)]
pub struct CutParameter {
    pub name: String,
    pub value: f32,
    pub curve: Option<usize>,
    pub element: Option<usize>,
}

/// A vector parameter's curve slot the file did not fill: the map's new value is all zero (`ParameterSet` 0x007D99B0
/// built from six zero dwords, 0x007DBCC7), so its curve byte is 0, not none, and `Update` evaluates curve 0 for it.
const UNLISTED_ELEMENT_CURVE: Option<usize> = Some(0);

/// The vector's elements an action can name (0x007DBE4F).
const VECTOR_ELEMENTS: usize = 4;
/// Stack capacity for per-frame vector writes before spilling to the heap.
const INLINE_VECTORS: usize = 4;

#[derive(Clone, Copy)]
struct VectorWrite {
    index: usize,
    values: [f32; VECTOR_ELEMENTS],
    curves: [Option<usize>; VECTOR_ELEMENTS],
}

impl VectorWrite {
    const EMPTY: Self = Self {
        index: 0,
        values: [0.0; VECTOR_ELEMENTS],
        curves: [UNLISTED_ELEMENT_CURVE; VECTOR_ELEMENTS],
    };
}

impl CutEffect {
    fn key(&self) -> CutAction {
        CutAction {
            actor: self.actor,
            action: self.action,
        }
    }
}

impl FrameEffects {
    /// The cut's live actions this frame, each with its instance in the screen list (see the module's order). An action
    /// whose effect's file is not found has no instance (+0x28 null, 0x007D4516) and does nothing.
    pub fn update_cut_actions(&mut self, live: &[CutEffect], files: &mut dyn EffectFiles) {
        if self.cut_actions.is_empty() && live.is_empty() {
            return;
        }
        let mut idx = 0;
        while idx < self.cut_actions.len() {
            let (key, id) = self.cut_actions[idx];
            if live.iter().any(|e| e.key() == key) {
                idx += 1;
            } else {
                self.cut_actions.remove(idx);
                self.screen.remove(id);
                self.let_go(id);
            }
        }
        for action in live {
            let key = action.key();
            let id = if let Some((_, id)) = self.cut_actions.iter().find(|(k, _)| *k == key) {
                *id
            } else {
                let Some(id) = self.make(&action.effect, files) else {
                    continue;
                };
                self.effect_mut(id).hold_time();
                self.set_enabled(id, true);
                self.screen.add(id, &self.effects);
                self.cut_actions.push((key, id));
                id
            };
            self.set_enabled(id, action.enabled);
            update_values(self.effect_mut(id), action);
        }
    }
}

/// `ActionFrameBufferEffect::Update` 0x007D4500 on its effect's values, as its constructor 0x007DBB60 sorted the
/// parameters:
/// - A parameter naming a float of the effect (kind 3, 0x007DBE11) is set each frame, in the file's order, to its curve
///   at the frame where it has one, else its value (0x007D45B7 to 0x007D466A, `SetValue` 0x0045ED90).
/// - Parameters naming a vector (kind 4, 0x007DBE1A) whose element is below 4 (0x007DBE4F) are gathered by name: each
///   puts its value at its element and its curve in that element's slot; an element none lists is 0 with curve 0
///   ([`UNLISTED_ELEMENT_CURVE`]). Each frame the vector is written whole (0x007D4770): its values, and for each slot
///   with a curve, the curve's value put at the element the curve's number names (0x007D471D), not at the slot's. A
///   curve numbered 4 or more writes past the four elements in the exe (over the curve bytes, the stack cookie, the
///   return address); no element is written for it here.
/// - Any other name, or a vector's element of 4 or more, is not kept.
/// - Then the effect's `Time` is the action's local time (0x007D4782 to 0x007D47AA).
fn update_values(effect: &mut Effect, action: &CutEffect) {
    let curve = |c: usize| action.curves.get(c).copied().unwrap_or(0.0);
    let has_vectors = !effect.program().vectors.is_empty();
    let mut inline = [VectorWrite::EMPTY; INLINE_VECTORS];
    let mut inline_len = 0usize;
    let mut overflow: Vec<VectorWrite> = Vec::new();
    for p in &action.parameters {
        effect.set_float(&p.name, p.curve.map_or(p.value, curve));
        if !has_vectors {
            continue;
        }
        let Some(element) = p.element.filter(|&e| e < VECTOR_ELEMENTS) else {
            continue;
        };
        let Some(index) = effect.vector_at(&p.name) else {
            continue;
        };
        let entry = if let Some(found) = inline[..inline_len].iter_mut().find(|v| v.index == index) {
            found
        } else if let Some(found) = overflow.iter_mut().find(|v| v.index == index) {
            found
        } else if inline_len < INLINE_VECTORS {
            let slot = &mut inline[inline_len];
            *slot = VectorWrite {
                index,
                ..VectorWrite::EMPTY
            };
            inline_len += 1;
            slot
        } else {
            overflow.push(VectorWrite {
                index,
                ..VectorWrite::EMPTY
            });
            overflow.last_mut().expect("just pushed")
        };
        entry.values[element] = p.value;
        entry.curves[element] = p.curve;
    }
    for write in inline[..inline_len].iter().chain(&overflow) {
        let mut out = write.values;
        for c in write.curves.into_iter().flatten().filter(|&c| c < VECTOR_ELEMENTS) {
            out[c] = curve(c);
        }
        effect.set_vector_at(write.index, out);
    }
    effect.set_value("Time", action.time);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_effects::effect::tests::program;
    use crate::frame_effects::effect_file::{Program, Runtime};
    use crate::frame_target::SharedTargets;
    use std::sync::Arc;

    /// An action's effect: the floats Amount, Other and Time at 1, the vector Tint at 9s; and one whose `Time` is the
    /// effect time, an engine value.
    struct Cut;

    impl EffectFiles for Cut {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            let mut file = Program::clone(&program(name, &[("Amount", 1.0), ("Other", 1.0), ("Time", 1.0)]));
            file.layer = 5;
            file.vectors = vec![("Tint".to_owned(), [9.0; 4])];
            match name {
                "da_cut" => Some(Arc::new(file)),
                "da_timed" => {
                    file.floats.retain(|f| f.name != "Time");
                    file.runtimes = vec![("Time".to_owned(), Runtime::EffectTime)];
                    Some(Arc::new(file))
                }
                _ => None,
            }
        }
    }

    fn parameter(name: &str, value: f32, curve: Option<usize>, element: Option<usize>) -> CutParameter {
        CutParameter {
            name: name.to_owned(),
            value,
            curve,
            element,
        }
    }

    fn cut(parameters: Vec<CutParameter>, curves: Vec<f32>, time: f32) -> CutEffect {
        CutEffect {
            actor: 0,
            action: 0,
            effect: "da_cut".to_owned(),
            enabled: true,
            time,
            parameters,
            curves,
        }
    }

    /// The action's effect after one update with these parameters and curves.
    fn updated(parameters: Vec<CutParameter>, curves: Vec<f32>) -> FrameEffects {
        let mut e = FrameEffects::default();
        e.update_cut_actions(&[cut(parameters, curves, 0.0)], &mut Cut);
        e
    }

    fn tint(e: &FrameEffects) -> [f32; 4] {
        e.screen_effect("da_cut").and_then(|c| c.vector("Tint")).expect("tint")
    }

    fn amount(e: &FrameEffects, name: &str) -> f32 {
        e.screen_effect("da_cut").and_then(|c| c.float(name)).expect("float")
    }

    /// Each action has its own instance (0x007D4525), added once; an action with no effect file does nothing
    /// (0x007D4516).
    #[test]
    fn each_live_action_has_one_instance() {
        let mut e = FrameEffects::default();
        let a = cut(Vec::new(), Vec::new(), 0.0);
        let b = CutEffect { action: 1, ..a.clone() };
        let none = CutEffect {
            action: 2,
            effect: "da_absent".to_owned(),
            ..a.clone()
        };
        for _ in 0..2 {
            e.update_cut_actions(&[a.clone(), b.clone(), none.clone()], &mut Cut);
        }
        assert_eq!(e.running_names(), ["da_cut", "da_cut"]);
    }

    /// A float: its curve at the frame where it has one, else its value, in the file's order (the later of one name
    /// stands); a float with an element is still a float; a name the effect lacks sets nothing (0x007DBE11,
    /// 0x007DBE1A).
    #[test]
    fn a_float_takes_its_curve_or_its_value() {
        let e = updated(
            vec![
                parameter("Amount", 3.0, Some(1), None),
                parameter("Other", 2.0, None, Some(0)),
                parameter("Other", 2.5, None, None),
                parameter("Missing", 8.0, None, None),
            ],
            vec![5.0, 7.0],
        );
        assert_eq!((amount(&e, "Amount"), amount(&e, "Other")), (7.0, 2.5));
    }

    /// The vector's cases (0x007D4770, 0x007D471D, 0x007DBCC7, 0x007DBE4F), each the vector after one update.
    #[test]
    fn a_vector_is_written_whole() {
        let t = |e: Option<usize>, v: f32, c: Option<usize>| parameter("Tint", v, c, e);
        let cases: [(&str, Vec<CutParameter>, Vec<f32>, [f32; 4]); 4] = [
            (
                "each element its value, an element none lists 0, curve 0 on an unlisted slot",
                vec![t(Some(1), 4.0, None)],
                vec![6.0],
                [6.0, 4.0, 0.0, 0.0],
            ),
            (
                "a slot's curve lands at the element its number names",
                vec![
                    t(Some(0), 1.0, None),
                    t(Some(1), 2.0, None),
                    t(Some(2), 3.0, None),
                    t(Some(3), 4.0, Some(1)),
                ],
                vec![10.0, 20.0],
                [1.0, 20.0, 3.0, 4.0],
            ),
            (
                "every element listed: no curve 0",
                vec![
                    t(Some(0), 1.0, None),
                    t(Some(1), 2.0, None),
                    t(Some(2), 3.0, None),
                    t(Some(3), 4.0, None),
                ],
                vec![6.0],
                [1.0, 2.0, 3.0, 4.0],
            ),
            (
                "an element of 4 or more is not kept",
                vec![t(Some(4), 5.0, None)],
                vec![6.0],
                [9.0; 4],
            ),
        ];
        for (case, parameters, curves, want) in cases {
            assert_eq!(tint(&updated(parameters, curves)), want, "{case}");
        }
    }

    /// `Time` is the action's own time after the parameters (0x007D4782 to 0x007D47AA), a parameter naming it or not.
    #[test]
    fn time_is_the_actions_time() {
        let mut e = FrameEffects::default();
        e.update_cut_actions(
            &[cut(vec![parameter("Time", 9.0, None, None)], Vec::new(), 3.0)],
            &mut Cut,
        );
        assert_eq!(amount(&e, "Time"), 3.0);
    }

    /// An effect whose `Time` is the effect time has it held (0x007DC038): the frame's seconds do not move it, and its
    /// update writes it.
    #[test]
    fn a_held_time_moves_only_with_the_action() {
        let mut e = FrameEffects::default();
        let timed = CutEffect {
            effect: "da_timed".to_owned(),
            ..cut(Vec::new(), Vec::new(), 1.25)
        };
        e.update_cut_actions(std::slice::from_ref(&timed), &mut Cut);
        e.begin_frame(0.5, false);
        assert_eq!(e.screen_effect("da_timed").map(Effect::time), Some(1.25));
        e.update_cut_actions(&[CutEffect { time: 2.0, ..timed }], &mut Cut);
        assert_eq!(e.screen_effect("da_timed").map(Effect::time), Some(2.0));
        let mut plain = FrameEffects::default();
        plain.update_cut_actions(&[cut(Vec::new(), Vec::new(), 1.25)], &mut Cut);
        plain.begin_frame(0.5, false);
        assert_eq!(
            plain.screen_effect("da_cut").map(Effect::time),
            Some(0.5),
            "a float Time holds nothing"
        );
    }

    #[test]
    fn cut_actions_handle_more_than_inline_vectors_and_in_place_removal() {
        struct ManyVectors;
        impl EffectFiles for ManyVectors {
            fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
                let mut file = Program::clone(&program(name, &[]));
                file.vectors = (0..6).map(|i| (format!("V{i}"), [0.0; 4])).collect();
                Some(Arc::new(file))
            }
        }
        let mut e = FrameEffects::default();
        let params: Vec<CutParameter> = (0..6)
            .map(|i| parameter(&format!("V{i}"), (i + 1) as f32, None, Some((i % 3) + 1)))
            .collect();
        let a = CutEffect {
            effect: "many".to_owned(),
            ..cut(params, vec![9.0], 0.0)
        };
        let b = CutEffect {
            action: 1,
            effect: "other".to_owned(),
            ..cut(Vec::new(), Vec::new(), 0.0)
        };
        e.update_cut_actions(&[a, b.clone()], &mut ManyVectors);
        let eff = e.screen_effect("many").expect("effect");
        for i in 0..6 {
            let v = eff.vector(&format!("V{i}")).expect("vector");
            assert_eq!(v[0], 9.0, "unlisted element defaults to curve 0");
            assert_eq!(v[(i % 3) + 1], (i + 1) as f32);
        }
        e.update_cut_actions(&[b], &mut ManyVectors);
        assert_eq!(e.running_names(), ["other"]);
        e.update_cut_actions(&[], &mut ManyVectors);
        assert!(e.running_names().is_empty());
    }
}
