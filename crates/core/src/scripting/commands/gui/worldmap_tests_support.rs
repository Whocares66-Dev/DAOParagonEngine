//! Test helpers the world map command tests of several files share.

pub(crate) mod tests {
    use crate::gui::worldmap::{MapDef, PinDef, TrailDef};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::SET_WORLD_MAP_GUI_STATUS;
    use crate::scripting::commands::names::WORLD_MAP_START_TRAVELLING;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// `WM_GUI_STATUS_USE`: the world map's GUI status 2, travel by clicking a pin.
    pub(crate) const WM_GUI_STATUS_USE: i32 = 2;

    pub(crate) fn def() -> Vec<MapDef> {
        let pin = |tag: &str, area: &str, state: i32, terrain: i32| PinDef {
            tag: tag.into(),
            name: 1,
            tooltip: 2,
            area: area.into(),
            waypoint: String::new(),
            terrain,
            icon: 0,
            state,
            x: 0,
            y: 0,
        };
        vec![MapDef {
            name: "wide_open_world.map".into(),
            parent: String::new(),
            tag: "wm_wow".into(),
            kind: 1,
            pins: vec![
                pin("wml_wow_camp", "camp", 2, 3),
                pin("wml_wow_lothering", "lot100ar_lothering", 1, 4),
                pin("wml_wow_redcliffe", "arl100ar_redcliffe_village", 2, 5),
            ],
            // Camp to Redcliffe is shorter by Lothering (3 + 2 points) than straight (10); the second trail is written from
            // Redcliffe's end.
            trails: vec![
                TrailDef {
                    pins: ("wml_wow_camp".into(), "wml_wow_lothering".into()),
                    points: vec![(1, 1), (2, 2), (3, 3)],
                },
                TrailDef {
                    pins: ("wml_wow_redcliffe".into(), "wml_wow_lothering".into()),
                    points: vec![(9, 9), (8, 8)],
                },
                TrailDef {
                    pins: ("wml_wow_camp".into(), "wml_wow_redcliffe".into()),
                    points: (0..10).map(|i| (i, 0)).collect(),
                },
            ],
        }]
    }

    pub(crate) fn world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        w.add_world_maps(def());
        let ids = (
            w.by_tag("wm_wow", 0).unwrap(),
            w.by_tag("wml_wow_camp", 0).unwrap(),
            w.by_tag("wml_wow_lothering", 0).unwrap(),
        );
        (w, ids.0, ids.1, ids.2)
    }

    pub(crate) fn add_area(w: &mut World, tag: &str) {
        let module = w.module();
        w.add(ObjectType::Area, tag, tag, module, Vec3::ZERO);
    }

    pub(crate) fn run(w: &mut World, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).unwrap();
        m.stack().to_vec()
    }

    /// The world ready for `WorldMapStartTravelling`: the primary map set, the party at the camp, Redcliffe the destination.
    /// Gives the world, the map, the camp, Lothering and Redcliffe.
    pub(crate) fn ready_to_travel() -> (World, u32, u32, u32, u32) {
        let (mut w, map, camp, lothering) = world();
        let redcliffe = w.by_tag("wml_wow_redcliffe", 0).unwrap();
        let wm = &mut w.interface.world_map;
        wm.primary = map;
        wm.maps.get_mut(&map).unwrap().player = camp;
        wm.travel.destination = redcliffe;
        (w, map, camp, lothering, redcliffe)
    }

    /// Runs `WorldMapStartTravelling` with `args` arguments, the cells given bottom first (the last is the first popped),
    /// and gives the stack the script leaves, or its error.
    pub(crate) fn start_travelling(w: &mut World, cells: Vec<Value>, args: u8) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: WORLD_MAP_START_TRAVELLING,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    pub(crate) fn points(v: &[(i32, i32)]) -> Vec<(f32, f32)> {
        v.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
    }

    /// The route from the camp to Redcliffe by Lothering, as the trails of `def` give it.
    pub(crate) const CAMP_TO_REDCLIFFE: [(i32, i32); 5] = [(1, 1), (2, 2), (3, 3), (8, 8), (9, 9)];

    /// Runs `SetWorldMapGuiStatus` over `cells`, given bottom first (the last is the one popped), and gives the stack the
    /// script leaves, or its error.
    pub(crate) fn set_gui_status(w: &mut World, cells: Vec<Value>) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_WORLD_MAP_GUI_STATUS,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        let mut m = Machine::default();
        m.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(m.stack().to_vec())
    }

    pub(crate) fn fixture_pin(tag: &str, area: &str) -> PinDef {
        PinDef {
            tag: tag.into(),
            name: 1,
            tooltip: 2,
            area: area.into(),
            waypoint: String::new(),
            terrain: 0,
            icon: 0,
            state: 2,
            x: 0,
            y: 0,
        }
    }

    pub(crate) fn fixture_map(tag: &str, pins: Vec<PinDef>) -> MapDef {
        MapDef {
            name: format!("{tag}.map"),
            parent: String::new(),
            tag: tag.into(),
            kind: 1,
            pins,
            trails: Vec::new(),
        }
    }

    /// Two maps, `wm_a` and `wm_b`, each with a camp pin and a pin of `lot`, set as primary and secondary, their player pins
    /// the camps; the current area's tag `lot`. Gives the world, the area, the maps and their pins (camp, lot) in that order.
    pub(crate) fn two_maps_in(lot: &str) -> (World, u32, (u32, u32), (u32, u32), (u32, u32)) {
        let (mut w, area) = crate::test_support::world();
        w.add_world_maps(vec![
            fixture_map("wm_a", vec![fixture_pin("a_camp", "camp"), fixture_pin("a_lot", "lot")]),
            fixture_map("wm_b", vec![fixture_pin("b_camp", "camp"), fixture_pin("b_lot", "lot")]),
        ]);
        let id = |w: &World, t: &str| w.by_tag(t, 0).unwrap();
        let (a, b) = (id(&w, "wm_a"), id(&w, "wm_b"));
        let pa = (id(&w, "a_camp"), id(&w, "a_lot"));
        let pb = (id(&w, "b_camp"), id(&w, "b_lot"));
        let wm = &mut w.interface.world_map;
        wm.primary = a;
        wm.secondary = b;
        wm.maps.get_mut(&a).unwrap().player = pa.0;
        wm.maps.get_mut(&b).unwrap().player = pb.0;
        w.get_mut(area).unwrap().tag = lot.into();
        (w, area, (a, b), pa, pb)
    }
}
