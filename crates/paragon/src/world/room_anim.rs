//! A placed room model's default animation: the windmill's wheel, the mill's water wheel, the rowboats' bobbing, a
//! turbine (#265).
//!
//! The record of a model in an .rml has EnvModelDefaultAnimation (3504) and EnvModelBlendTreeName (3505) beside its
//! file (DAOLib dev/gff4_fields.csv); core's room reader does not give them yet, so the shim's generic GFF4 walker does
//! ([`room_animations`], a stopgap until core's `level::Placed` has them). Read in the exe (GOG 1.05): the room model's
//! creation, 0x0053A510, runs after the model is made and placed (the model's slot 0x18, the scale at +0x20 through slot
//! 0xAC, the cut-away override through slot 0x148): when the record's DefaultAnimation (the wstring at +0x24, tested by
//! its length at +0x38) is not empty and the model is not a character (0x00537F90: the Object's flags, slot 0xA4, have no
//! bit 0x100), it takes the animation component (the model's slot 0x4C), loads the resource BlendTreeName + ".anb"
//! (0x0053A649 on, the wstring at +0x40 and the literal ".anb" at 0x00AF7844) into it, and plays DefaultAnimation from
//! that tree (slot 0x20, with 1.0 and 0) and sets it going (slot 0x48, with -1.0 and 1.0).
//!
//! The tree is the room's own `<room>.anb`, in the level's rim (`lak100d_1_3_0.anb`): a ModelAnimationTree in XML, whose
//! nodes are named for the animation (the record's DefaultAnimation, "fhec_windmillwhl_0.wind") and give its clip
//! (`Animation`, "fhec_windmillwhl_0.wind.ani"), a `Speed` and `NoLoop`. The 49 animation nodes of the 37 trees of
//! the levels lak100c, lak100d, lak100n and lak109d (ghilana's extract of lak1*.anb, 2026-10-24; other levels' trees not
//! read) have Speed 1.0 and NoLoop False, one node per animated model of the room (the windmill, the water wheel, the
//! rowboats, a turbine). Not read: what the animation component's slots 0x18, 0x20 and 0x48 do with them. Seen in play [S]
//! (Eluvian's frame_capture of Redcliffe's windmill wheel, 2026-10-24, aur_mWorld of its WindmillPoles mesh over eight
//! frames 0.8 s apart): it turns about one axis 21.5 degrees every 0.8 s, a full turn in 13.4 s, the length of
//! fhec_windmillwhl_0.wind.ani (13.333 s, its .gad's AnimationAnimLength), looping. INFERRED (listed on #169): that the
//! play starts at clip time 0 when the area is made, at the node's Speed, looping unless NoLoop (the second argument
//! 1.0 of slot 0x48 is read as the rate, the first, -1.0, as the loops: neither read).

use bevy::animation::{AnimatedBy, AnimationTargetId};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The labels of an .rml's model list and the fields of a model in it (DAOLib dev/gff4_fields.csv).
const ROOM_MODELS: u32 = 3050;
const MODEL_FILE: u32 = 3063;
const DEFAULT_ANIMATION: u32 = 3504;
const BLEND_TREE: u32 = 3505;

pub struct RoomAnimationPlugin;

impl Plugin for RoomAnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, start_room_animations);
    }
}

/// A placed room model that plays a clip of its own: the clip's file, its speed and whether it loops, and the nodes' rest
/// translations by name in lower case (what the clip's translations are offsets from).
#[derive(Component)]
pub struct RoomAnimation {
    pub clip: String,
    pub speed: f32,
    pub looping: bool,
    pub rest: HashMap<String, Vec3>,
}

/// What a room's tree gives an animation: its clip's file, speed, and whether it loops.
#[derive(Clone)]
pub struct RoomClip {
    pub clip: String,
    pub speed: f32,
    pub looping: bool,
}

/// The value of an attribute (`Name="x"`) in an XML tag, by its name.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

/// The node of a tree (`<room>.anb`, XML) named for an animation: its clip, speed and loop.
fn tree_node(tree: &str, animation: &str) -> Option<RoomClip> {
    let mut rest = tree;
    while let Some(open) = rest.find("<AnimationNode") {
        let tag = &rest[open..open + rest[open..].find('>')?];
        rest = &rest[open + tag.len()..];
        if attribute(tag, "Name").is_some_and(|n| n.eq_ignore_ascii_case(animation))
            && let Some(clip) = attribute(tag, "Animation")
        {
            return Some(RoomClip {
                clip: clip.to_owned(),
                speed: attribute(tag, "Speed").and_then(|s| s.parse().ok()).unwrap_or(1.0),
                looping: !attribute(tag, "NoLoop").is_some_and(|n| n.eq_ignore_ascii_case("true")),
            });
        }
    }
    None
}

/// The default animation of each model of a room, in the file's order: its clip, speed and loop from the record's blend
/// tree, where the record names an animation and the install has the tree and the clip.
pub fn room_animations(install: &daolib_sys::Index, room_file: &str) -> Vec<(String, Option<RoomClip>)> {
    let Some(file) = install
        .read(room_file)
        .ok()
        .and_then(|b| daolib_sys::Gff4::parse(&b).ok())
    else {
        return Vec::new();
    };
    let Some(root) = file.root() else { return Vec::new() };
    let mut trees: HashMap<String, Option<String>> = HashMap::new();
    root.list(ROOM_MODELS)
        .iter()
        .map(|model| {
            (
                model.string(MODEL_FILE).unwrap_or_default(),
                animation_of(install, model, &mut trees),
            )
        })
        .collect()
}

/// One model's animation, its trees read once.
fn animation_of(
    install: &daolib_sys::Index,
    model: &daolib_sys::Gff4Node<'_>,
    trees: &mut HashMap<String, Option<String>>,
) -> Option<RoomClip> {
    let name = model.string(DEFAULT_ANIMATION).filter(|n| !n.is_empty())?;
    let tree = model.string(BLEND_TREE).filter(|t| !t.is_empty())?;
    let text = trees
        .entry(tree.to_ascii_lowercase())
        .or_insert_with(|| {
            install
                .read(&format!("{tree}.anb"))
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        })
        .as_deref()?;
    let found = tree_node(text, &name)?;
    install.has(&found.clip).then_some(found)
}

/// Each new room animation's player: its clip, from the start.
fn start_room_animations(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut clips: ResMut<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    added: Query<(Entity, &RoomAnimation), Added<RoomAnimation>>,
) {
    for (entity, animation) in &added {
        let Ok(clip) = crate::creature::anim::read_clip(&install.0, &animation.clip) else {
            continue;
        };
        let (made, _) = crate::creature::anim::bevy_clip(&clip, &animation.rest);
        let mut graph = AnimationGraph::new();
        let node = graph.add_clip(clips.add(made), 1.0, graph.root);
        let mut player = AnimationPlayer::default();
        let playing = player.play(node);
        playing.set_speed(animation.speed);
        if animation.looping {
            playing.repeat();
        }
        commands
            .entity(entity)
            .insert((player, AnimationGraphHandle(graphs.add(graph))));
    }
}

/// What a node of a model with a room animation needs to be driven by the model's player.
pub fn driven_by(player: Entity, node: &str) -> (AnimationTargetId, AnimatedBy) {
    (crate::creature::anim::target_of(node), AnimatedBy(player))
}
