//! The plot-action bar (#282): the game's armycontrol.gfx (the HUD scene `ArmyControl`, 0x1C, layer 1), five buttons that
//! show the plot actions of the current set: the Fade's shapeshift forms (plotactiondefines set 2, ids 9 to 12) and the
//! Landsmeet's army actions.
//!
//! What was taken from where:
//! - The data the movie reads is the engine's ArmyControl object (constructor 0x006FD5C2, registered by name): `Armies`
//!   (its list of ArmyInfo, whose constructor reads ArmyId, State, Health (default -1), Updated, CooldownTime and
//!   CooldownPercent), `Enabled` (true until a script says otherwise), `ActionSet` and `NewActionSet`. The movie
//!   (FFDec export) picks its frame from `ActionSet` (1 or 10 army, 2 or 11 shapeshift, else hidden), and reads each
//!   button's icon, name and description from plotactiondefines by `ArmyId`.
//! - Which actions are in the five slots, and in what order: `ScriptBackend::ForScript_SetPlotActionSet` 0x006FDB40 and
//!   `ForScript_SetPlotActionState` 0x006FD150, kept by the script world's `PlotActions` (`set_set`, `set_state`). A saved
//!   game's load (0x006FDCF0) calls SetPlotActionSet with the saved set (`stale`, built here once the table is read).
//! - `Health` is the action's count (ArmyInfo +0x7C, which SetPlotActionCount writes), -1 unless a script sets it, so the
//!   movie shows no counter. `CooldownPercent` is 0 (SetPlotActionCooldown is not modelled; inferred).
//! - The click: the movie sends `ArmyControl.UsePlotAction <slot>`; `ArmyControl::HandleMessage_UsePlotActionMessage`
//!   0x006FC480 takes the shown list's entry at the slot, and if it holds an action delivers event 68 (0x44) with int0 =
//!   the action's id to the area at once (`AIMaster::DeliverNow`). The target is the area of the controlled creature
//!   (FUN_005D5CC0's object is the area; inferred); the event's creator is the same object.
//! - The movie clears `NewActionSet` (after its intro) and an action's `Updated` (a rollover) by writing them; the writes
//!   are taken back into the script world here.

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Tree;
use bevy::prelude::*;

/// The event the area is given for a click (0x006FC480 sets the event's id to 0x44).
const USE_PLOT_ACTION: i32 = 68;
/// plotactiondefines' number in the data tables (m2da_base).
const TABLE_PLOTACTIONDEFINES: i32 = 142;

/// One button as the movie reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmySlot {
    pub id: i32,
    pub state: i32,
    pub health: i32,
    pub updated: bool,
}

/// The bar as the movie reads it (`ArmyControl.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmyView {
    pub action_set: i32,
    pub new_action_set: bool,
    pub enabled: bool,
    pub slots: Vec<ArmySlot>,
}

/// The engine's empty ArmyInfo: id 0, state 0, health -1, not updated.
fn empty() -> ArmySlot {
    ArmySlot {
        health: -1,
        ..Default::default()
    }
}

/// A path the bar answers: `Some(answer)`, `None` for one it does not know.
pub fn get(tree: &Tree, path: &str) -> Option<Option<String>> {
    let rest = path.strip_prefix("ArmyControl.")?;
    let view = tree.army.as_ref()?;
    let flag = |b: bool| Some(u8::from(b).to_string());
    let parts: Vec<&str> = rest.split('.').collect();
    Some(match parts.as_slice() {
        ["ActionSet"] => Some(view.action_set.to_string()),
        ["NewActionSet"] => flag(view.new_action_set),
        ["Enabled"] => flag(view.enabled),
        ["Armies", n, f] => {
            let blank = empty();
            let s = view.slots.get(n.parse::<usize>().ok()?).unwrap_or(&blank);
            match *f {
                "ArmyId" => Some(s.id.to_string()),
                "State" => Some(s.state.to_string()),
                "Health" => Some(s.health.to_string()),
                "Updated" => flag(s.updated),
                "CooldownPercent" => Some("0".into()),
                _ => None,
            }
        }
        _ => None,
    })
}

/// The bar's data from the script world each frame: the saved set's list built once the table is read, the movie's
/// writes taken back, the view for the tokens.
pub(crate) fn sync(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, install: Res<crate::world::level::Install>) {
    let pa = &mut world.0.plot_actions;
    if pa.table.is_empty() {
        let ids = install.0.worksheet_rows(TABLE_PLOTACTIONDEFINES).unwrap_or_default();
        pa.load_table(ids.into_iter().filter_map(|id| {
            let set = install
                .0
                .worksheet_cell(TABLE_PLOTACTIONDEFINES, id, "ActionSet")
                .ok()?;
            Some((id, set.number()? as i32))
        }));
    }
    if pa.stale && !pa.table.is_empty() {
        pa.set_set(pa.set);
    }
    let mut t = tree.0.lock().unwrap();
    // What the movie wrote: NewActionSet once its intro has played, an action's Updated at a rollover.
    if t.written.remove("ArmyControl.NewActionSet").is_some() {
        pa.new_set = false;
    }
    for n in 0..pa.shown.len() {
        if t.written.remove(&format!("ArmyControl.Armies.{n}.Updated")).is_some() {
            let id = pa.shown[n];
            pa.updated.remove(&id);
        }
    }
    let slots = pa
        .shown
        .iter()
        .map(|&id| {
            if id == 0 {
                return empty();
            }
            ArmySlot {
                id,
                state: pa.states.get(&id).copied().unwrap_or(0),
                health: pa.counts.get(&id).copied().unwrap_or(-1),
                updated: pa.updated.contains(&id),
            }
        })
        .collect();
    let view = ArmyView {
        action_set: pa.set,
        new_action_set: pa.new_set,
        enabled: pa.enabled,
        slots,
    };
    if t.army.as_ref() != Some(&view) {
        t.army = Some(view);
    }
}

/// `ArmyControl.UsePlotAction <slot>` (0x006FC480): event 68 with the slot's action id, to the area. True where it was one.
pub fn message(
    message: &str,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::Talks,
) -> bool {
    let Some(args) = message.strip_prefix("ArmyControl.UsePlotAction") else {
        return false;
    };
    let slot = args.trim().parse::<usize>().ok();
    let id = slot
        .and_then(|s| world.0.plot_actions.shown.get(s).copied())
        .unwrap_or(0);
    if id == 0 {
        return true;
    }
    let w = &world.0;
    let Some(area) = w.get(paragon_core::controlled(w)).map(|c| c.area) else {
        return true;
    };
    let mut e = paragon_core::EventData::new(USE_PLOT_ACTION);
    e.creator = area;
    e.target = area;
    e.ints = vec![id];
    info!("gui: plot action {id} (slot {slot:?}) used");
    if let Err(err) = crate::scripting::event_now(world, install, cache, Some(talks), area, e) {
        warn!("gui: plot action {id}: {err}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slots_are_read_by_path() {
        let tree = Tree {
            army: Some(ArmyView {
                action_set: 2,
                new_action_set: true,
                enabled: true,
                slots: vec![ArmySlot {
                    id: 12,
                    state: 1,
                    health: -1,
                    updated: true,
                }],
            }),
            ..Default::default()
        };
        assert_eq!(tree.get("ArmyControl.ActionSet").as_deref(), Some("2"));
        assert_eq!(tree.get("ArmyControl.NewActionSet").as_deref(), Some("1"));
        assert_eq!(tree.get("ArmyControl.Armies.0.ArmyId").as_deref(), Some("12"));
        assert_eq!(tree.get("ArmyControl.Armies.0.Updated").as_deref(), Some("1"));
        assert_eq!(tree.get("ArmyControl.Armies.3.ArmyId").as_deref(), Some("0"));
        assert_eq!(tree.get("ArmyControl.Armies.3.Health").as_deref(), Some("-1"));
    }
}
