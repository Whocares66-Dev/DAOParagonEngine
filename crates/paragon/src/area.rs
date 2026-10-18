//! An area (`.are`, GFF3): the level it is laid out on and what is placed in it. A stopgap over the
//! shim's generic GFF3 access until core reads areas (asked of the DAOLib sessions), as the walk
//! grid was. Read from the files (bhm100ar_tower_level_1.are, 2026-10-17): `Layout` names the
//! level; `CreatureList`, `PlaceableList`, `WaypointList` (and triggers, sounds, stages, stores,
//! not read yet) each hold a `TemplateResRef` or `Tag`, a place (`XPosition`, `YPosition`,
//! `ZPosition`, in the level's metres) and a turn (`XOrientation` to `WOrientation`, a
//! quaternion), and `Active`; a creature's template is a `.utc`, a placeable's a `.utp`, whose
//! `Appearance` is a row of placeable_types.gda, whose `ModelName` is the model.

use bevy::prelude::*;
use daolib_sys::{Gff3, Index};

/// Something an area places: its template (or a waypoint's tag), where, and turned how, in the
/// game's space.
#[derive(Clone, Debug)]
pub struct Placed {
    pub template: String,
    pub at: Vec3,
    pub turn: Quat,
    pub active: bool,
    /// The ints of its own VarTable, which the area sets over its template's.
    pub vars: Vec<(String, i64)>,
}

impl Placed {
    /// An int of its own VarTable, else of its template's (`<template>.<extension>`).
    pub fn var(&self, install: &Index, extension: &str, name: &str) -> Option<i64> {
        self.vars
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
            .or_else(|| template_var(install, &format!("{}.{extension}", self.template), name))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Area {
    pub tag: String,
    /// The level it is laid out on.
    pub layout: String,
    pub creatures: Vec<Placed>,
    pub placeables: Vec<Placed>,
    pub waypoints: Vec<Placed>,
    /// Its row of areadata.gda: the int AREA_ID in its own VarTable, which the engine reads when
    /// the area loads (0x00688340) and grades the frame by (0x0067AFD0; lib-agent-2).
    pub area_id: Option<i32>,
}

fn placed(file: &Gff3, list: &str, name: &str) -> Vec<Placed> {
    (0..file.count(list))
        .filter_map(|i| {
            let field = |f: &str| file.float(&format!("{list}[{i}]/{f}")).unwrap_or(0.0) as f32;
            Some(Placed {
                template: file.text(&format!("{list}[{i}]/{name}"))?,
                at: Vec3::new(field("XPosition"), field("YPosition"), field("ZPosition")),
                turn: Quat::from_xyzw(
                    field("XOrientation"),
                    field("YOrientation"),
                    field("ZOrientation"),
                    field("WOrientation"),
                )
                .normalize(),
                active: file.int(&format!("{list}[{i}]/Active")).is_none_or(|a| a != 0),
                vars: (0..file.count(&format!("{list}[{i}]/VarTable")))
                    .filter_map(|v| {
                        let at = format!("{list}[{i}]/VarTable[{v}]");
                        Some((file.text(&format!("{at}/Name"))?, file.int(&format!("{at}/Value"))?))
                    })
                    .collect(),
            })
        })
        .collect()
}

impl Area {
    /// The area named (`.are`, no extension), if the install has it.
    pub fn read(install: &Index, name: &str) -> Result<Self, String> {
        let file = install
            .read(&format!("{name}.are"))
            .and_then(|b| Gff3::parse(&b))
            .map_err(|e| format!("{name}.are: {e}"))?;
        Ok(Self {
            tag: file.text("Tag").unwrap_or_default(),
            layout: file.text("Layout").ok_or(format!("{name}.are names no layout"))?,
            creatures: placed(&file, "CreatureList", "TemplateResRef"),
            placeables: placed(&file, "PlaceableList", "TemplateResRef"),
            waypoints: placed(&file, "WaypointList", "Tag"),
            area_id: (0..file.count("VarTable"))
                .find(|&i| file.text(&format!("VarTable[{i}]/Name")).as_deref() == Some("AREA_ID"))
                .and_then(|i| file.int(&format!("VarTable[{i}]/Value")))
                .map(|v| v as i32),
        })
    }
}

/// An int of a template's VarTable (`<template>`, with its extension: "x.utc"), by its name.
pub fn template_var(install: &Index, template: &str, name: &str) -> Option<i64> {
    let file = install.read(template).and_then(|b| Gff3::parse(&b)).ok()?;
    (0..file.count("VarTable"))
        .find(|&i| file.text(&format!("VarTable[{i}]/Name")).as_deref() == Some(name))
        .and_then(|i| file.int(&format!("VarTable[{i}]/Value")))
}

/// A placeable's model: its template's Appearance, a row of placeable_types.gda, its ModelName.
pub fn placeable_model(install: &Index, template: &str) -> Option<String> {
    let file = install
        .read(&format!("{template}.utp"))
        .and_then(|b| Gff3::parse(&b))
        .ok()?;
    let appearance = file.int("Appearance")? as i32;
    install
        .table_cell("placeable_types.gda", appearance, "ModelName")
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
        .filter(|m| !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_towers_first_level() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = Area::read(&install, "bhm100ar_tower_level_1").expect("area");
        assert_eq!(area.layout.to_ascii_lowercase(), "lak303d");
        assert!(area.creatures.iter().any(|c| c.template == "bhm400cr_irving"));
        assert!(area.placeables.len() >= 20);
        assert_eq!(area.area_id, Some(54));
        assert_eq!(
            placeable_model(&install, "bhm100ip_tower_entrance").as_deref(),
            Some("PLC_DblWdDrR_01_0")
        );
    }
}
