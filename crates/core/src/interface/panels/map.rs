//! The area map and the world map as the movies read them (`MapView`, `WorldMapView`), the minimap's rim (`ClampToMapRadius` 0x0060BDE0) and
//! the creatures the maps list (`CCParty::UpdateHostileIndicators` 0x00633E10). Moved from the app's ui/map.rs (#392).

use crate::views::PinView;

/// The picture of an area's map and where it lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaMap {
    pub texture: String,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// The part of the picture the map fills.
    pub width: f32,
    pub height: f32,
    /// The picture's size in pixels, which the movie's map is laid out in (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
}

/// The minimap's rim radius (the float 0x00B03724, passed for the Minimap scene by 0x00610D50; the full map passes 0).
pub const MINIMAP_RADIUS: f32 = 73.0;

/// `DragonAgeGUISystem::ClampToMapRadius` (0x0060BDE0): a creature at `p` against the centre `c`. The distance is multiplied by
/// the area's scale (+0x574) and, if it is under the radius plus 5, the creature is where it is and inside. Else it is put on the
/// rim, `c + (p - c) * radius / distance`, with the heading `atan2(dy, dx)` in degrees plus 90 for its arrow, and not inside. A
/// radius of 0 or less (or NaN) keeps the place, inside, with the heading 0.
pub fn rim(p: (f32, f32), c: (f32, f32), scale: f32, radius: f32) -> ((f32, f32, f32), bool) {
    if radius.is_nan() || radius <= 0.0 {
        return ((p.0, p.1, 0.0), true);
    }
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let distance = dx.hypot(dy) * scale;
    if distance < radius + 5.0 {
        return ((p.0, p.1, 0.0), true);
    }
    (
        (
            c.0 + dx * radius / distance,
            c.1 + dy * radius / distance,
            dy.atan2(dx).to_degrees() + 90.0,
        ),
        false,
    )
}

/// What the map movies read of the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    pub map: AreaMap,
    pub north: i32,
    /// The hero's place, which the camera is where the map is large.
    pub pivot: (f32, f32),
    /// The creatures in the batch the movies are given: ids, three floats each (x, y, turn in the map's pixels) and flags.
    pub ids: Vec<i32>,
    pub positions: Vec<f32>,
    pub flags: Vec<i32>,
    /// The minimap's batch: the same creatures with those beyond its rim put on it (`rim`), when the minimap has told the area its scale.
    pub minimap_positions: Vec<f32>,
    pub minimap_flags: Vec<i32>,
    /// The plot givers, the plot destinations and the map notes of the player's area (`Journal.PlotGivers`,
    /// `Journal.PlotDestinations`, `MapNoteList.MapNotes`), as the engine rebuilds them (exe 0x006F1FE0, 0x006F20E0, 0x007C4370).
    pub givers: Vec<MapObject>,
    pub destinations: Vec<DestinationView>,
    pub notes: Vec<NoteView>,
    /// The mask the movie loads is the picture through the explored ground, to be shown as it is (gui.rs sets the clips so).
    pub fogged: bool,
}

/// An object the map marks: what the movie reads of it (`Name`, `WorldPositionX`, `WorldPositionY`, `MapNoteVisible`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapObject {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// `MapNoteVisible`: on the full map an object shows only within 34.2 m of an explored cell (fog.rs).
    pub visible: bool,
}

impl MapObject {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Name"] => Some(self.name.clone()),
            ["WorldPositionX"] => Some(self.x.to_string()),
            ["WorldPositionY"] => Some(self.y.to_string()),
            ["MapNoteVisible"] => Some(u8::from(self.visible).to_string()),
            _ => None,
        }
    }
}

/// A plot destination: its object, its plot's name and whether the journal's active plot names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DestinationView {
    pub object: MapObject,
    pub tooltip: String,
    pub active: bool,
}

/// A waypoint's map note: its text and its pin's picture (a library symbol of the movie), and its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteView {
    pub text: String,
    pub icon: String,
    pub at: MapObject,
}

impl MapView {
    /// A list's notice: its members' names and visibility, which the movie rebuilds its pins on (positions it follows by their
    /// own observers).
    pub fn digest<'a>(&self, members: impl Iterator<Item = &'a MapObject>) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut n = 0;
        for m in members {
            n += 1;
            m.name.hash(&mut h);
            m.visible.hash(&mut h);
        }
        format!("{n}#{:x}", h.finish())
    }
}

/// The world map as the movie reads it (`WorldMap.PrimaryMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMapView {
    pub map_tag: String,
    /// The row of worldmaps (table 171): 1 the wide open world, 2 Denerim.
    pub kind: i32,
    /// The secondary map's row of worldmaps (`SetWorldMapSecondary`), none without one: the map the movie's toggle button
    /// swaps to (`GetOtherMap() + ".Type"` names it in the button's tooltip).
    pub other: Option<i32>,
    pub resource: String,
    pub pins: Vec<PinView>,
    /// The area the party is in, which the player's marker is at.
    pub player_area: String,
    /// `GUITravelStatus`: the travel's state (0 none, 1 to a random encounter, 2 to the destination), which the movie observes
    /// to draw the route and animate it.
    pub travel_status: u8,
    /// The route (`TravelPathBeforeRandomEncounter`, `...After...`), the script world's.
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// The creatures the maps list, as `CCParty::UpdateHostileIndicators` (0x00633E10) builds them: the active party but
/// the controlled creature, then each member's perceived creatures that are hostile to that member, once each, then the
/// party's tracked set (party +0x418, Survival's: every entry not yet listed, hostile or not, in the set's id order,
/// 0x00634076), then the controlled creature last (`GUIMap::OnShow` 0x0072F410 appends it as that function does). A creature no member
/// perceives is not listed, hostile or not: a sleeper out of sight shows no dot. The `+0xCB4` byte that also lists a
/// perceived creature (`GetMinimapFlags` 0x006A4270 reads it as flag 4) is INFERRED unset: nothing here sets it.
pub fn map_creatures(w: &crate::World, members: &[u32], controlled: u32) -> Vec<u32> {
    let mut list: Vec<u32> = members.iter().copied().filter(|&m| m != controlled).collect();
    for &m in members {
        let Some(p) = w.get(m) else { continue };
        for &c in &p.creature.perceived {
            if crate::hostile_to(w, m, c) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    // The tracked set is added with no test (a neutral gets no flag of `GetMinimapFlags`, so it is listed and not drawn).
    let mut tracked = w.tracked.clone();
    tracked.sort_unstable();
    for c in tracked {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    list.push(controlled);
    list
}

#[cfg(test)]
mod rim_tests {
    use super::*;

    #[test]
    fn a_creature_within_the_radius_and_its_margin_is_where_it_is() {
        // 10 m at 7 px a metre is 70 px, under 73 + 5.
        let ((x, y, _), inside) = rim((10.0, 0.0), (0.0, 0.0), 7.0, 73.0);
        assert!(inside);
        assert_eq!((x, y), (10.0, 0.0));
    }

    #[test]
    fn one_beyond_goes_onto_the_rim_with_its_arrows_heading() {
        // 20 m at 7 px a metre is 140 px: put 73 px out along the line (73 / 7 m), heading atan2 + 90.
        let ((x, y, heading), inside) = rim((0.0, 20.0), (0.0, 0.0), 7.0, 73.0);
        assert!(!inside);
        assert!(x.abs() < 1e-4 && (y - 73.0 / 7.0).abs() < 1e-4);
        assert!((heading - 180.0).abs() < 1e-3);
        // The margin: 78 px is the first outside.
        assert!(!rim((78.0, 0.0), (0.0, 0.0), 1.0, 73.0).1);
        assert!(rim((77.9, 0.0), (0.0, 0.0), 1.0, 73.0).1);
    }

    #[test]
    fn no_radius_keeps_everything_inside() {
        assert!(rim((900.0, 0.0), (0.0, 0.0), 7.0, 0.0).1);
        assert!(rim((900.0, 0.0), (0.0, 0.0), 7.0, f32::NAN).1);
    }
}

#[cfg(test)]
mod creature_list_tests {
    use super::*;
    use crate::{ObjectType, World};

    /// The maps list what the party perceives, not what is merely hostile and near: a hostile no member has perceived
    /// (asleep out of sight) shows no dot, the same one once perceived does, and the controlled creature is last
    /// (`CCParty::UpdateHostileIndicators` 0x00633E10).
    #[test]
    fn a_hostile_is_listed_only_once_a_member_perceives_it() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let hero = w.hero();
        let foe = w.add(ObjectType::Creature, "f", "f", area, [10.0, 0.0, 0.0]);
        w.get_mut(foe).unwrap().state.insert("group", 1);
        assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
        w.get_mut(hero).unwrap().creature.perceived.push(foe);
        assert_eq!(map_creatures(&w, &[hero], hero), [foe, hero]);
    }

    /// What the party's Survival tracks is listed though no member perceives it, after the perceived hostiles and before
    /// the controlled creature (0x00634076), once each.
    #[test]
    fn a_creature_the_party_tracks_is_listed_without_being_perceived() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let hero = w.hero();
        let far = w.add(ObjectType::Creature, "f", "f", area, [40.0, 0.0, 0.0]);
        let near = w.add(ObjectType::Creature, "n", "n", area, [10.0, 0.0, 0.0]);
        w.get_mut(near).unwrap().state.insert("group", 1);
        w.get_mut(hero).unwrap().creature.perceived.push(near);
        w.tracked = vec![far, near];
        assert_eq!(map_creatures(&w, &[hero], hero), [near, far, hero]);
    }
}
