//! The cutscene player's rules beside its step ([`super::step`]): which object an actor's tag binds, what a step's times
//! start, where the cut's level of detail and an actor's sound are, an animation's weight, a link's node and its
//! attachment, and when the cut has finished. The host (crates/paragon/src/conversation/cutscene.rs) keeps the file, the
//! entities and what it asks of the video, the voice and the mixer.

use super::NEAR;
use super::step;
use crate::conversation::cutscene::actions::ActionKind;
use crate::conversation::cutscene::actions::MovieStep;
use crate::math::{Quat, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// What a cut remembers of the party's members it has put on its stage: the player's counter (+0x17C, 0 at the start) of the
/// `HENCHMAN` actors bound, and the ids of the objects bound by a resolved tag (the vector at +0xFC).
#[derive(Default)]
pub struct Henchmen {
    pub counter: usize,
    pub bound: Vec<u32>,
}

/// What LoadCutscene's pairs have left on one actor of the cut ([`bind_object_id_to_actor_by_tag`]) before the player
/// binds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Paired {
    /// The creature it is mapped to (the actor's +0x1C0, `SetMappedObject` 0x007CD140 at 0x007E3196).
    pub creature: Option<u32>,
    /// The placeable whose model it took as its own (the actor's +0x1BC, 0x007E31E4).
    pub placeable: Option<u32>,
    /// Its model made the null one (the actor's +0x28 given "tools_null", 0x007E32F8): unless its mapping tag binds it a
    /// creature, it is drawn as nothing, whatever model or template its file names.
    pub null_model: bool,
}

impl Paired {
    /// The object `Actor::Bind` (0x007E36B0) binds for the actor with no lookup of its mapping tag: the mapped creature
    /// (+0x1C0), else the bind record's placeable.
    pub fn object(&self) -> Option<u32> {
        self.creature.or(self.placeable)
    }
}

/// `CutscenePlayer::BindObjectIdToActorByTag` (0x007E3390), one of LoadCutscene's pairs (its loop at 0x0066D493..0x0066D4EA,
/// in the tags' order): the first actor whose own name (the actor's +0 string, the file's field 2, not its mapping tag at
/// +0x44; `FindActorByTag` 0x007D0510) is `tag`, exactly (`std::operator==` 0x004C0DE0, a `wstring::compare`: with case),
/// is given `object` by `BindObjectIdToActor` (0x007E3330) and `BindObjectToActor` (0x007E30B0), in `paired`, one entry
/// an actor:
/// - a creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140), a later pair's
///   creature in an earlier one's place;
/// - a placeable (slot 0x24) gives the actor its model and is the bind record's object;
/// - any other object, and the id -1 (the `JZ` at 0x007E3344 to 0x007E3379, `BindObjectToActor` with no object), make the
///   actor's model the null one (0x007E32F8) and map nothing: what an earlier pair mapped stays.
///
/// The answer is the exe's, which LoadCutscene drops: false for a tag no actor is named (the `JZ` at 0x007E339F) and for
/// an id that is no object (`GetGameObjectById` 0x005D5840 or its slot 0x18 null: the `JZ`s at 0x007E334E and 0x007E335B),
/// which change nothing; true for the rest.
///
/// Mapped here, before the player's state 1 binds, the actor is not resolved there: `Actor::Bind` 0x007E36B0 asks the
/// resolver only while its mapped object (+0x1C0) is -1 ([`bound_object`]), and the object goes into no list of bound
/// objects ([`Henchmen::bound`], which only that resolution fills at 0x007E385D).
///
/// Left: the bind record's put-back byte (+0x38, LoadCutscene's `PUSH 1` at 0x0066D4C1, stored at 0x007E328F), which the
/// release works out itself ([`crate::conversation::cutscene::cutscene_player::CutscenePlayer::puts_back`]); the object's fade reset and its +0x23D cleared (0x007E30E1,
/// 0x007E310B), the renderer's; and the player's henchman actor taken where the creature's tag is the cut's henchman tag
/// (0x007E319B..0x007E31CF, [`bind_object_to_actor_takes_henchman`]), which the host's bind asks for every object it binds.
pub fn bind_object_id_to_actor_by_tag(
    world: &World,
    names: &[&str],
    tag: &str,
    object: u32,
    paired: &mut [Paired],
) -> bool {
    // CALL 0x007D0510 at 0x007E3398, `JZ` at 0x007E339F
    let Some(actor) =
        crate::conversation::cutscene::actor_list::find_actor_by_tag(names, tag).and_then(|i| paired.get_mut(i))
    else {
        return false;
    };
    if object == crate::scripting::value::OBJECT_INVALID {
        actor.null_model = true; // 0x007E3379, then 0x007E32F8
        return true;
    }
    if world.object(object).is_none() {
        return false; // 0x007E3373
    }
    bind_object_to_actor(world, object, actor)
}

/// `CutscenePlayer::BindObjectToActor` (0x007E30B0) given an object, on what it leaves on the actor (`actor`): a creature
/// (the object's slot 0x10) is its mapped object (`SetMappedObject` 0x007CD140 at 0x007E3196), a placeable (slot 0x24) its
/// placeable, whose model it takes (+0x1BC, 0x007E31E4); any other kind makes its model the null one (the `JZ` at
/// 0x007E312D to 0x007E32F8) and binds nothing: no bind record, so `Actor::Bind` (0x007E36B0) calls no `BindObject` for it
/// (the record's test at 0x007E39DD). True but for an id that is no object. Its two callers: LoadCutscene's pairs
/// ([`bind_object_id_to_actor_by_tag`]) and `Actor::Bind` for the object its mapping tag resolved ([`bound_object`], the CALL
/// at 0x007E3847). The henchman actor a creature's bind may take is [`bind_object_to_actor_takes_henchman`].
///
/// Left, of the bind record (the 0x4C bytes at the actor's +0x4F4, pushed on the player's +0xEC at 0x007E32EF):
/// - its put-back byte (+0x38, 0x007E328F), which the release works out itself ([`crate::conversation::cutscene::cutscene_player::CutscenePlayer::puts_back`]);
/// - the object's place and facing (+0x120, +0x130: 0x007E323E..0x007E3282), which the host's bind keeps from the object as
///   it binds it, and the actor's own place and turn (+0x100, +0x110: 0x007E3292..0x007E32DF), which nothing here reads;
/// - a placeable's model's entry names (`AppendEntryNames` 0x0054B600 at 0x007E3218) and the actor's model made the
///   placeable's (`SetModel` 0x007DE970 at 0x007E3229): the host draws the bound object's own entity;
/// - the object's fade reset (`ResetFade` 0x006951D0 at 0x007E30E1) and its +0x23D cleared (0x007E310B), the renderer's;
/// - the record's allocation failing (the `JZ` at 0x007E317D) and an actor id the player has not (the `JZ` at 0x007E30F6):
///   no game state, both callers passing the id of an actor they hold (0x007E3330's from `FindActorByTag`, `Actor::Bind`'s
///   own).
pub fn bind_object_to_actor(world: &World, object: u32, actor: &mut Paired) -> bool {
    let Some(found) = world.object(object) else {
        return false;
    };
    match found.kind {
        ObjectType::Creature => actor.creature = Some(object), // CALL 0x007CD140 at 0x007E3196
        ObjectType::Placeable => actor.placeable = Some(object), // 0x007E31E4
        _ => actor.null_model = true,                          // the `JZ` at 0x007E312D
    }
    true
}

/// What `EC::Cutscene::Actor::Bind` (0x007E36B0) makes for an actor that is bound nothing ([`bind_own_model`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnModel {
    /// The bare model its file names (the actor's +0x154, made at 0x007E38B3 or 0x007E38F5): no model holder, so
    /// `Actor::GetEntity` (0x007CF410) answers none for it.
    Model,
    /// The figure assembled from its creature template (the actor's +0x1E0, 0x007E3902..0x007E39B3), which `GetEntity`
    /// answers.
    Figure,
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3862..0x007E39B3), for an actor with no model (+0x154), no mapped creature
/// (+0x1C0) and no figure (+0x1E0) once its mapping tag is resolved: what it makes of its own. An actor that names a model
/// (`model`, the name at +0x28, its length at +0x3C tested at 0x007E3889) has that model made, whatever template it names
/// too; only one that names none has the figure of its creature template (`creature`, +0x1C4, its length at +0x1D8 tested
/// at 0x007E3902), its look cleared of the slots the actor does not keep (`ClearUnmaskedSlots` 0x007CD1C0 at 0x007E3928,
/// [`crate::animation::character::cut_keeps`]); one that names neither has nothing. A pair or a resolved object that left
/// the null model ([`Paired::null_model`]) has given the actor a name, so its template is not looked at.
///
/// Left:
/// - a crust's model (+0x508 not -1, 0x007E38C0..0x007E38F7), made over its parent actor's model handle (the graphics'
///   slot 0x88) and not made where the player has no actor of that id (the `JZ` at 0x007E38CE): the host draws a crust
///   as the effects' own;
/// - the figure's weapon models of slots 3 and 4 (`EquipWeaponModel` 0x006A6940, the loop at 0x007E3980) and its overlay
///   tree (`AddOverlayTree` 0x007DDA00), the host's as it draws a template's creature;
/// - the template's model not made (`AnimBase::Create` 0x00A61770 null, the `JZ` at 0x007E3947): a host with no model
///   for the template draws none.
pub fn bind_own_model(model: &str, creature: &str) -> Option<OwnModel> {
    if !model.is_empty() {
        Some(OwnModel::Model) // the `JZ` at 0x007E388D not taken
    } else if !creature.is_empty() {
        Some(OwnModel::Figure) // the `JZ` at 0x007E3909 not taken
    } else {
        None
    }
}

/// The scale `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3B35..0x007E3B5F) gives the actor's model
/// (`GetModelHandle` 0x007D0640: a mapped creature's, its template's figure's, else its bare model; the model's slot 0xAC,
/// its one scale factor): the actor's CutsceneActorScale (+0x510, the file's field 5226, 1 where unwritten: 0x007E03E6),
/// only where it is not exactly 1 (`FLD1`, `FCOMP` and the `JNP` at 0x007E3B42); none leaves the model's scale as it is.
/// Nothing of `Bind` puts a mapped creature's scale back.
pub fn bind_model_scale(scale: f32) -> Option<f32> {
    (scale != 1.0).then_some(scale)
}

/// Whether `CutscenePlayer::BindObjectToActor` (0x007E30B0) makes the actor it binds the cut's henchman actor (+0x22C, set at
/// 0x007E31C9 before `ApplyHenchmanActions` 0x007DF120 is called at 0x007E31CF): only for a creature (the object's slot 0x10,
/// the branch at 0x007E3189; a placeable's at 0x007E31D6 never asks), only while the player has none yet (+0x22C zero,
/// 0x007E31A8) and the cut names a henchman tag (+0x224, the tag's length, 0x007E319B), and only where the creature's tag
/// (+0xB8) is that tag (+0x210) exactly (`std::operator==` 0x004C0DE0 at 0x007E31BE, a `wstring::compare`: with case).
///
/// Left: the exe asks at each call, so LoadCutscene's pairs ask before the player's state 1 binds the rest; the host asks
/// for every object in its one bind pass, in the bind's order. The two differ only for a cut that binds two creatures of
/// the henchman tag, one by a pair and one by a mapping tag, the pair's actor later in the bind's order.
pub fn bind_object_to_actor_takes_henchman(
    henchman: Option<usize>,
    henchman_tag: &str,
    kind: ObjectType,
    tag: &str,
) -> bool {
    kind == ObjectType::Creature && henchman.is_none() && !henchman_tag.is_empty() && tag == henchman_tag
}

/// The object an actor's mapping tag binds where LoadCutscene mapped it none
/// ([`bind_object_id_to_actor_by_tag`]): the cut's owner for OWNER (`owner`'s `OWNER` entry, a line's cut's alone) and the
/// party's leader for PLAYER (the resolver's party +0x1E8, #297), else the active object of that tag in
/// the hero's area nearest the hero (the conversation's resolver 0x007F2D80, 0x006973B0: lib-agent-2);
/// none, and the actor is a bare model of its own.
///
/// An actor named `HENCHMAN...` takes the next of the party's members, not the one its number says (`Actor::Bind`
/// 0x007E3751: the cut player's counter at +0x17C goes up first, and is the `index` `Conversation::ResolveObjectTag` takes
/// over the tag's digits; a member already bound by an actor of the cut is passed over, the next tried, until the list's end
/// answers none), and any other tag's object is bound once to a cut ([`Henchmen::bound`], the vector at +0xFC).
pub fn bound_object(world: &World, tag: &str, owner: &[(String, u32)], taken: &mut Henchmen) -> Option<u32> {
    if tag.is_empty() {
        return None;
    }
    let found = if tag.starts_with("HENCHMAN") {
        // The do-while of 0x007E3760..0x007E37A7: the counter up, the tag resolved with it (0x007E377B), round again for one
        // already bound.
        let mut before = None;
        loop {
            taken.counter += 1;
            let found = resolve_tag(world, tag, owner, taken.counter);
            if !found.is_some_and(|member| taken.bound.contains(&member)) {
                break found;
            }
            // A party's member comes at one place alone, so the same answer twice is a tag the counter does not move (one
            // under ten units, found by nearness), where the exe goes round for ever: none.
            if before == found {
                break None;
            }
            before = found;
        }
    } else {
        // Any other tag: `ResolveTag` with no index (`PUSH 0` at 0x007E374E).
        resolve_tag(world, tag, owner, 0)
    };
    // Bound where the object is (`GetObjectById` answers it) and was not bound before; the id is then kept (0x007E385D).
    let found = found.filter(|id| !taken.bound.contains(id) && world.get(*id).is_some());
    taken.bound.extend(found);
    found
}

/// `CutscenePlayer::ResolveTag` (0x007CD0A0): an actor's mapping tag through the conversation's resolver
/// (`Conversation::ResolveObjectTag` 0x007F2D80, [`crate::conversation::tags::resolve_object_tag_at`]) given the cut player's
/// owner (+0x244), inactive objects passed over (`PUSH 0` at 0x007CD0B5) and `index` (`PUSH EDX` at 0x007CD0B4: the cut's
/// `HENCHMAN` counter, 0 for any other tag). The owner is the conversation's owner for a line's cut (`MakeLineCutscene`
/// 0x007F0B07) and -1 for any other (the constructors 0x007E26E0 and 0x007E2A70); here it is the cut's `OWNER`
/// replacement, [`crate::scripting::value::OBJECT_INVALID`] (that -1) for a cut without one, so `OWNER` in such a cut answers none, not an
/// object tagged `OWNER`.
///
/// Left: the resolver's last argument, a byte of this function's own stack zeroed at 0x007CD0B9 for `FindNearestByTag` to
/// write and dropped at the return (EAX alone is answered, 0x007CD0C6; `Actor::Bind` 0x007E36B0 reads only the id).
pub fn resolve_tag(world: &World, tag: &str, replacements: &[(String, u32)], index: usize) -> Option<u32> {
    let owner = replacements
        .iter()
        .find(|(t, _)| t == "OWNER")
        .map_or(crate::scripting::value::OBJECT_INVALID, |(_, o)| *o);
    // The resolver's -1 is none; its `OWNER` branch hands back the owner it was given (0x007F2DC8), -1 with it.
    crate::conversation::tags::resolve_object_tag_at(world, tag, owner, false, index)
        .filter(|&id| id != crate::scripting::value::OBJECT_INVALID)
}

/// What a step's times start of a cut's actions ([`starts`]), each by its actor and its action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Started {
    /// A face animation is asked for (`ActionAnimateFace::Update` 0x007CE9A0); the host marks it begun once the face plays.
    Face(usize, usize),
    /// A movie starts, with its ducking event (`ActionPlayMovie::Update` 0x007CE740).
    Movie(usize, usize),
    /// A started movie's run at or past its length stops it (its own Stop, slot 0xC at 0x007CE85E).
    MovieStopped(usize, usize),
    /// A sound starts, from its event's beginning (`ActionSound::Update` 0x007D3100).
    Sound(usize, usize),
    /// A spoken line starts (`ActionSpeakLine::Update`).
    Line(usize, usize),
}

/// The movies, spoken lines, sounds and face animations whose start the step's `times` in (`before`, `t`] have reached, once
/// each (`started` keeps which have). A movie in a script's cutscene only (`line` is a line's cut). What a skip passed
/// over, to its stop, is not started.
///
/// A face (`ActionAnimateFace::Update` 0x007CE9A0) is asked for at a run in the first-run window
/// ([`crate::conversation::cutscene::actions::animate_face_starts`]); the drive marks it begun (+0x60, 0x007CEA3E) only once the face plays, so one that
/// cannot play is asked again while the window holds: it is not put in `started` here.
///
/// A movie (`ActionPlayMovie::Update` 0x007CE740) is run at each of the step's times while the action is live
/// ([`crate::conversation::cutscene::actions::movie_step`]): the first run in its window (`tLocal < 0.001` and `tLocal - dt <= 0`, 0x007CE795 and 0x007CE7AA)
/// starts the movie and plays the OnMovie ducking event; started, a run at or past its length stops it (its own Stop, slot
/// 0xC at 0x007CE85E), which clears the started flag. A movie whose window a seek passed over never starts.
///
/// A sound (ACSP) is started by `ActionSound::Update` (0x007D3100), run at each of the step's times while the action is live:
/// the first such run starts it (`SoundEventInstance::Start` at 0x007D32CB, its started byte +0x48 set from the answer),
/// wherever in the action that run falls, and no later run starts it again. It begins at its event's beginning: the late
/// start `SetPlaybackPositionMs((time - start) * 1000)` (0x007D32B7) is only on the path of the player's state 5
/// (`CMP [ECX + 0x94], 5` at 0x007D325C), which the player never enters ([`crate::conversation::cutscene::actions::action_play_movie_stop`]'s note on
/// +0x99 bit 4). It is not stopped at the action's stop but lives with the action, to the cut's end. A sound a jump's
/// `ResetActions` stopped ([`crate::conversation::cutscene::actions::action_sound_stop`]) starts again at the first frame's
/// step after the jump that finds it live, not in the jump's own.
///
/// A step whose `play_all` is clear (`Step`'s `playAll`: a jump to a skip marker's, 0x007E4379, and the cut's first,
/// 0x007E43F3) starts none of the four: `Actor::Advance` (0x007DA1E0) leaves out every action whose slot 0x18 answers true
/// ([`crate::conversation::cutscene::actor::skips_when_seeking`]: a face, a movie, a sound, a spoken line), so none is run
/// in that step, and a line, a face or a movie whose start the jump passed over is past its first-run window at the next.
///
/// Not ported, of `ActionSound::Update`:
/// - the curves on the event's parameters (0x007D3169..0x007D31E8: `EvalCurve`, `(value + 100) / 100` clamped to the
///   parameter's range, `SetParameterByIndex`): the host's mixer sets an event's parameters only as it starts;
/// - the started byte's reset at a run in the action's first millisecond by a step that reached it (0x007D31F5..0x007D3229),
///   which acts only on a sound begun and ended: the clock never goes back, and a seek clears the byte by `Stop`;
/// - a refused `Start` (0x007D32D1 stores its answer) asked again at the next run: the host's start answers nothing.
///
/// A spoken line sounds only by `ActionSpeakLine::Update`'s gate ([`crate::conversation::cutscene::actions::speak_line_starts`]) at one of the step's times: a
/// line whose start the steps passed over, as a seek does, never sounds.
pub fn starts(
    actors: &[step::Actor],
    times: &[f32],
    before: f32,
    t: f32,
    line: bool,
    play_all: bool,
    started: &mut HashSet<(usize, usize)>,
) -> Vec<Started> {
    const ANIMATE_FACE: u8 = ActionKind::AnimateFace as u8;
    const PLAY_MOVIE: u8 = ActionKind::PlayMovie as u8;
    const SPEAK_LINE: u8 = ActionKind::SpeakLine as u8;
    const SOUND: u8 = ActionKind::Sound as u8;
    // Each run's `dt` is the time since the run before it (the first has none before it).
    let first_run = |x: &step::Action, rule: fn(f32, f32) -> bool| {
        let mut previous = before;
        times.iter().any(|&s| {
            let dt = s - std::mem::replace(&mut previous, s);
            crate::conversation::cutscene::actor::live(x.start, x.stop, s) && rule(s - x.start, dt)
        })
    };
    let mut out = Vec::new();
    if !play_all {
        return out;
    }
    for (a, actor) in actors.iter().enumerate() {
        for (n, x) in actor.actions.iter().enumerate() {
            if x.kind_type == ANIMATE_FACE
                && x.text != u32::MAX
                && !started.contains(&(a, n))
                && first_run(x, crate::conversation::cutscene::actions::animate_face_starts)
            {
                out.push(Started::Face(a, n));
                continue;
            }
            if x.kind_type == PLAY_MOVIE {
                if line {
                    continue;
                }
                let mut previous = before;
                for &s in times {
                    let dt = s - std::mem::replace(&mut previous, s);
                    if !crate::conversation::cutscene::actor::live(x.start, x.stop, s) {
                        continue;
                    }
                    let begun = started.contains(&(a, n));
                    match crate::conversation::cutscene::actions::movie_step(begun, s - x.start, dt, x.stop - x.start) {
                        MovieStep::Start | MovieStep::StartAndAdvance => {
                            started.insert((a, n));
                            out.push(Started::Movie(a, n));
                        }
                        MovieStep::Stop => {
                            started.remove(&(a, n));
                            out.push(Started::MovieStopped(a, n));
                        }
                        MovieStep::Advance | MovieStep::Nothing => {}
                    }
                }
                continue;
            }
            if x.kind_type == SOUND {
                // Not playing and not begun (0x007D3230..0x007D324D), at any run while live: started (0x007D32CB).
                if !started.contains(&(a, n))
                    && times
                        .iter()
                        .any(|&s| crate::conversation::cutscene::actor::live(x.start, x.stop, s))
                {
                    started.insert((a, n));
                    out.push(Started::Sound(a, n));
                }
                continue;
            }
            if x.kind_type != SPEAK_LINE || x.start - NEAR > t || x.stop < t - NEAR {
                continue;
            }
            if !first_run(x, crate::conversation::cutscene::actions::speak_line_starts) {
                continue;
            }
            if !started.insert((a, n)) {
                continue;
            }
            out.push(Started::Line(a, n));
        }
    }
    out
}

/// The player's LOD position at a time (`CutscenePlayer::SampleLodPosition` 0x007D2CF0, written by 0x007D3A10 to the
/// layout's origin, +0x550): its three curves' values there turned by the origin's orientation (`RotateVector` of +0x200),
/// plus the origin (+0x1F0), turned by the stage's orientation (+0xB0), plus the stage's place (+0xA0); the stage's place
/// where the cut has not exactly three curves (the `CMP EAX, 0x3` at 0x007D2D16). `curves` is each LOD curve's value at
/// the time (`Curve::ValueAt` 0x007D2440), in the file's order: x, y, z.
pub fn sample_lod_position(stage: (Vec3, Quat), origin: (Vec3, Quat), curves: &[f32]) -> Vec3 {
    let &[x, y, z] = curves else {
        return stage.0;
    };
    stage.0 + stage.1.rotate(origin.0 + origin.1.rotate(Vec3::new(x, y, z)))
}

/// The lift of a creature-driving actor's sound emitter when its creature has no appearance record (0x007CF53D loads 0.9
/// from 0x00AF91D0).
pub const EMITTER_LIFT_NO_RECORD: f32 = 0.9;
/// The share of its appearance record's height (record +0x64, `GetHeight` 0x007CE5E0) that lift is otherwise (the `* 0.5`
/// at 0x007CF552, constant 0x00AE70F8).
pub const EMITTER_LIFT_OF_HEIGHT: f32 = 0.5;

/// Where an actor's sound emitter is: `SoundEmitter::SoundEmitter` 0x005B8AA0 starts it at the origin, and
/// `Actor::SetModelPlace` (0x007CF450, at 0x007CF5D0) moves it to the actor's place, lifted for an actor that drives a
/// creature of the area by half the height of the creature's appearance record (0.9 where it has none). Every instance
/// attached to the emitter (`AttachInstance` 0x005B9520, `FlushTransformToInstances` 0x005B7710) is put there. `place` is
/// the actor's, none until it is placed.
pub fn emitter_position(place: Option<Vec3>, drives_creature: bool, height: Option<f32>) -> Vec3 {
    let Some(place) = place else {
        return Vec3::ZERO;
    };
    let lift = match (drives_creature, height) {
        (false, _) => 0.0,
        (true, None) => EMITTER_LIFT_NO_RECORD,
        (true, Some(height)) => height * EMITTER_LIFT_OF_HEIGHT,
    };
    place + Vec3::Z * lift
}

/// How far short of an animation action's length its own time is capped (the double at 0x00AE7118, `FSUB` at 0x007DB4C5 in
/// `AnimatedAction::Update` 0x007DB400).
const CLIP_END_SLACK: f32 = 0.001;

/// An animation action's weight and clip time at `t` (`AnimatedAction::Update` 0x007DB400), none where it does not cover it
/// ([`crate::conversation::cutscene::actor::covers`]): the clip is played at its speed (+0x48) times the action's own time, capped at its length less
/// [`CLIP_END_SLACK`], plus its offset (+0x4C), weighted by its curve 0 (`weight`, its value at `t`) over
/// [`super::step::WEIGHT_SCALE`]. An action linked to movement (`link`, its +0x6C, and `distances`, +0xC4/+0xC8) has its
/// time from the distances instead ([`linked_clip_time`]).
///
/// Not ported: the update's sweep of the clip's own `.evt` events for an actor whose model is its own (+0x154, 0x007DB7D8 to
/// 0x007DB8D1), which hands each event passed to the model's slot 0x100 (the call at 0x007DB8A8), a function of the model's
/// class this port leaves to #515.
pub fn animation_weight(
    start: f32,
    stop: f32,
    speed: f32,
    start_offset: f32,
    (link, distances): (f32, &[f32]),
    weight: f32,
    t: f32,
) -> Option<(f32, f32)> {
    if !crate::conversation::cutscene::actor::covers(start, stop, t) {
        return None;
    }
    let local = (t - start).min(stop - start - CLIP_END_SLACK).max(0.0);
    let time = linked_clip_time(t - start, link, distances, start_offset).unwrap_or(speed * local + start_offset);
    Some(((weight / super::step::WEIGHT_SCALE).clamp(0.0, 1.0), time))
}

/// The time between a link's distance keys (the double at 0x00B23438, loaded at 0x007DB5C6 for the `FDIV` at 0x007DB5CC):
/// its bytes are 0x3FA11105E0000000, the float 0.033333 widened (0.03333299979567528), a little under 1/30 s, so the
/// key index and the time past it drift from a thirtieth's as the action's time grows (at 60 s the key is still 1800,
/// 0.0006 s past it).
const LINK_KEY_STEP: f64 = 0.033_333_f32 as f64;

/// The clip time of an animation action linked to movement (`ActionPlayAnimation::Update` 0x007DB400, 0x007DB5AD-0x007DB642):
/// where `link` (`CutsceneActionAnimLinkToMovement`, 5407, +0x6C) is above 0 (the `FCOMP` at 0x007DB5AF; NaN is not), with `i`
/// the action's own time `local` (uncapped, the argument at 0x007DB5BD) over [`LINK_KEY_STEP`] cut toward zero (`_ftol2`
/// 0x008E34F0) and `f = local - i * step` (0x007DB5E7-0x007DB5F3, a time in seconds, not a fraction), the time is
/// `link * ((1 - f) * key[i] + f * key[i + 1]) + start_offset` (0x007DB61B-0x007DB642) of the distances
/// (`CutsceneActionAnimLinkToMoveDist`, 5412). None where there is no link, so the clock's time stands.
///
/// The exe reads the two keys with no test of the list's length (`Gff4::ReadFloat` 0x004EBD30 adds the offset to the file's
/// data, 0x007DB5F7, 0x007DB612): an `i` at or past the last key reads what follows the list in the file. Paragon takes the last
/// key there, and the clock's time for an empty list (inferred: what lies past the list is not the action's).
pub fn linked_clip_time(local: f32, link: f32, distances: &[f32], start_offset: f32) -> Option<f32> {
    if link.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let last = distances.len().checked_sub(1)?;
    let i = (f64::from(local) / LINK_KEY_STEP) as i64;
    let f = (f64::from(local) - i as f64 * LINK_KEY_STEP) as f32;
    let key = |n: i64| distances[usize::try_from(n).unwrap_or(0).min(last)];
    Some(link * ((1.0 - f) * key(i) + f * key(i + 1)) + start_offset)
}

/// Whether a frame buffer effect (AFBE) is in force at `t`: from its start to before its stop. The step updates each action
/// at its exact stop, where tLocal = stop - start removes it (0x007D47AF-0x007D47E0, 0x007D8B00).
pub fn frame_effect_live(start: f32, stop: f32, t: f32) -> bool {
    start - NEAR <= t && t < stop
}

/// `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes (+0x11C), with no
/// line still speaking (+0xE8).
pub fn is_finished(ended: bool, play_until_vo: bool, speaking: bool) -> bool {
    ended && !(play_until_vo && speaking)
}

/// `CutscenePlayer::GetCameraView` (0x007CDC90): the cut's camera as the scene's camera takes it. Its place (+0x70) and turn
/// (+0x80) as the player holds them, and its field of view (+0x90) over the camera's aspect, width over height (slot +0x1C of
/// the scene's camera, 0x007CDCF1): the cut's figure is the horizontal measure and the answer the vertical field.
pub fn get_camera_view(camera: (Vec3, Quat, f32), aspect: f32) -> (Vec3, Quat, f32) {
    let (position, orientation, fov) = camera;
    (position, orientation, fov / aspect)
}

/// Whether the offer shows "(Continue.)" for an empty reply (+0x1B4, which OfferReplies sets to the line's NoVOIngame and
/// ShowResponses clears for a cut that does not wait on its voice).
pub fn shows_continue(no_voice: bool, play_until_vo: bool) -> bool {
    no_voice && play_until_vo
}

/// The node of `target` (its `descendants`) a link hangs its model on (0x007D3CF0): the target itself for `NodeID` -1 or an
/// empty `AttachNode` (`attach_node` of the row), the first descendant whose crust hook is the id for a crust link, else the
/// first named as the row's `AttachNode` (`named`, in any case). None where the target has no such node: then
/// `Object::AttachToObjectNode` (0x0054D860) attaches nothing (its test of the node at 0x0054D898).
pub fn link_node<E: Copy>(
    link: &step::Link,
    target: E,
    descendants: impl IntoIterator<Item = E>,
    hook: impl Fn(E) -> Option<i32>,
    named: impl Fn(E, &str) -> bool,
    attach_node: impl FnOnce(i32) -> String,
) -> Option<E> {
    if link.node == -1 {
        return Some(target);
    }
    let mut descendants = descendants.into_iter();
    if link.crust {
        return descendants.find(|e| hook(*e) == Some(link.node));
    }
    let name = attach_node(link.node);
    if name.is_empty() {
        return Some(target);
    }
    descendants.find(|e| named(*e, &name))
}

/// What `Object::AttachToObjectNode` (0x0054D860) does with a model's attach dependency on its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attachment {
    /// The dependency on the same node of the target is kept (0x0054D950).
    Kept,
    /// The dependency on another node of the target is detached and deleted (0x0054D928..0x0054D94C) and a new one made.
    Moved,
    /// A new dependency is made, there being none (0x0054D973..0x0054D9CB).
    Made,
}

impl Attachment {
    /// Whether the model's emitters have their motion frames reset (`UpdateMotionFrames(1)`, skipped when the dependency was
    /// kept: 0x0054DA2C).
    pub fn resets_motion_frames(self) -> bool {
        self != Self::Kept
    }
}

/// `Object::AttachToObjectNode` (0x0054D860) of the model `entity` on `node`: the links held (each model's parent before it
/// was linked, which Unlink puts back, and the node it hangs on) take the node, and the answer is what became of the model's
/// dependency and the local place to write for it on the node, if any. An offset given is written (`SetOffsetTranslation`
/// 0x00542EA0, `SetOffsetRotation` 0x00542ED0); with none given (0x0054D9D1 and 0x0054D9F2 skip the setters) a new dependency
/// has its constructor's offset (0x00542DD0: no translation, no turn, the model on its node) and a kept one keeps the offset
/// it had, so nothing is written. `parent` is the model's parent now, kept only for a new link.
///
/// Left to the engine's own bookkeeping, which a host's hierarchy has no need of: `CanAcquire` before each setter (0x0054D9DE,
/// 0x0054D9FF), the kept dependency's applied-this-frame flag (0x0054D954), the transforms' dirty marks (0x0054DA20), and the
/// target's note of the attached object (0x0054DA88). The search stops at the first dependency on the target (0x0054D8D7)
/// and leaves those on other targets, where a host's child has one parent and Unlink (0x007D1150) drops each link made.
pub fn attach_to_object_node<E: Copy + Eq + Hash>(
    active: &mut HashMap<E, (Option<E>, E)>,
    entity: E,
    node: E,
    parent: Option<E>,
    offset: Option<(Vec3, Quat)>,
) -> (Attachment, Option<(Vec3, Quat)>) {
    let attachment = match active.get_mut(&entity) {
        Some((_, at)) if *at == node => Attachment::Kept,
        Some((_, at)) => {
            *at = node;
            Attachment::Moved
        }
        None => {
            active.insert(entity, (parent, node));
            Attachment::Made
        }
    };
    let place = match attachment {
        Attachment::Kept => offset,
        Attachment::Moved | Attachment::Made => Some(offset.unwrap_or((Vec3::ZERO, Quat::IDENTITY))),
    };
    (attachment, place)
}

/// `EC::Cutscene::Actor::ActionLinkToActor::Unlink` (0x007D1150), which Reset (0x007D35F0) and the destructor run: the model
/// of each link held (`active`, as [`attach_to_object_node`] keeps them) whose link is no longer updated (`linked` false) is
/// detached from the target's node it hangs on (slot 0xF8 at 0x007D11D2), its dependency gone: the answer is each such
/// model with the parent it had before the link, which it goes back under (none, none). A link still updated is kept, and
/// a model never linked has nothing to detach (no node, the test at 0x007D11C4).
///
/// The exe finds the node again as Update (0x007D3CF0) found it: the target's default node while the name Update kept
/// (+0x2C, its length at +0x40 tested at 0x007D1194) is empty, else the node of that name (slot 0x10 at 0x007D11BA). That
/// is the node the links held remember, so it is not looked up twice here. Left out, as nothing a link that was attached
/// can meet: a target no longer among the cut's actors (0x007D116A), a target or an actor without its model (0x007D1185,
/// 0x007D1192, 0x007D11C0); Update attached only past the same tests, and the cut's actors keep their objects and models
/// while the cut plays.
pub fn action_link_to_actor_unlink<E: Copy + Eq + Hash>(
    active: &mut HashMap<E, (Option<E>, E)>,
    linked: impl Fn(E) -> bool,
) -> Vec<(E, Option<E>)> {
    let mut unlinked = Vec::new();
    active.retain(|&entity, &mut (parent, _)| {
        if linked(entity) {
            return true;
        }
        unlinked.push((entity, parent));
        false
    });
    unlinked
}

/// `EC::Cutscene::Actor::ActionDrawWeapon::Reset` (0x007D1260): both hands' weapons back on their sheathed nodes, slot 3 by
/// column 0x7083F7D4 and slot 4 by 0xA4C2C80B (`AttachSlot` 0x007CFDB0, the sheathed columns), as
/// `(main drawn, off drawn)`. It is the action's slot +0x8, which `Actor::Reset` (0x007D8920, CALL at 0x007D8A91) runs on
/// every action of every actor at the cut's teardown (`CutscenePlayer::Teardown` 0x007E10A0), updated or not; a seek's
/// `ResetActions` (0x007D0B20) calls slot +0xC instead.
pub fn action_draw_weapon_reset() -> (bool, bool) {
    (false, false)
}

/// The creatures whose weapons the cut holds, each with what it asks: those of the cut playing (their actions' ask, sheathed
/// before one), and those the conversation still has bound between two line cuts (a creature is let go when the conversation
/// releases it, not when a cut is torn down: 0x007CF3D0 only marks it), whose weapons the last cut's teardown sheathed
/// ([`action_draw_weapon_reset`]) or no cut drew.
pub fn wanted_weapons(playing: &[(u32, (bool, bool))], bound: &[u32]) -> Vec<(u32, (bool, bool))> {
    let mut out = playing.to_vec();
    for &object in bound {
        if !out.iter().any(|(o, _)| *o == object) {
            out.push((object, action_draw_weapon_reset()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

    /// A conversation's cut puts the party's followers on its stage: the actors `HENCHMAN <n>` and `HENCH:<tag>` bind the
    /// party's members (`Conversation::ResolveObjectTag` 0x007F2D80), none of them the conversation's owner, so the party
    /// stands with the hero for the talk and not behind a door the hero was set past (#406).
    #[test]
    fn a_cut_binds_the_party_members_its_henchman_actors_name() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        let hero = world.hero();
        let mut follower = |tag: &str| {
            let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
            crate::game::party::membership::set_follower_state(&mut world, o, 1);
            o
        };
        let (first, second) = (follower("gen00fl_alistair"), follower("gen00fl_wynne"));
        let owner = [("OWNER".to_owned(), 999)];
        // The cut's HENCHMAN actors take the party's members in turn, whatever their numbers say, and a tag that names one
        // is no second's (Actor::Bind 0x007E3751).
        let mut cut = Henchmen::default();
        assert_eq!(bound_object(&world, "HENCHMAN 2", &owner, &mut cut), Some(first));
        assert_eq!(bound_object(&world, "HENCHMAN 9", &owner, &mut cut), Some(second));
        assert_eq!(
            bound_object(&world, "HENCHMAN 3", &owner, &mut cut),
            None,
            "past the party's end"
        );
        let mut cut = Henchmen::default();
        assert_eq!(
            bound_object(&world, "HENCH:gen00fl_wynne", &owner, &mut cut),
            Some(second)
        );
        assert_eq!(
            bound_object(&world, "HENCH:gen00fl_wynne", &owner, &mut cut),
            None,
            "bound already"
        );
        assert_eq!(
            bound_object(&world, "HENCHMAN 1", &owner, &mut cut),
            Some(first),
            "the next of the party for the one the tag named"
        );
        // The hero's own place in the list is not a henchman's.
        let by_tag = bound_object(&world, "HENCH:gen00fl_alistair", &owner, &mut Henchmen::default());
        assert_ne!(by_tag, Some(hero));
        // A member who owns the conversation is not its own henchman.
        let owned = [("OWNER".to_owned(), first)];
        assert_eq!(
            bound_object(&world, "HENCHMAN 1", &owned, &mut Henchmen::default()),
            None
        );
        // PLAYER is the leader only in capitals (ResolveObjectTag's exact compare, 0x007F2DDF); "Player" is an ordinary tag,
        // and no object here has it.
        assert_eq!(
            bound_object(&world, "PLAYER", &owner, &mut Henchmen::default()),
            Some(crate::game::party::membership::leader(world.party_state()))
        );
        assert_eq!(bound_object(&world, "Player", &owner, &mut Henchmen::default()), None);
        // A tag of another case is no party tag: an ordinary one, and no object here has it.
        assert_eq!(
            resolve_tag(&world, "henchman 1", &owner, 0),
            None,
            "the tests are exact (std::wstring::compare)"
        );
    }

    /// A world with two creatures in an area, for LoadCutscene's pairs: (world, area, a, b).
    fn pair_world() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        if let Some(h) = world.place_mut(hero) {
            h.position = Vec3::ZERO;
        }
        let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        (world, area, a, b)
    }

    /// An actor a pair mapped to the creature `c` and no more.
    fn mapped_to(c: u32) -> Paired {
        Paired {
            creature: Some(c),
            ..Default::default()
        }
    }

    /// An actor a pair only made a null model of.
    fn nulled() -> Paired {
        Paired {
            null_model: true,
            ..Default::default()
        }
    }

    /// `FindActorByTag` (0x007D0510) compares the tag with the actor's own name (+0) by `std::operator==` (0x004C0DE0, a
    /// `wstring::compare`): exact, with case, and never with the mapping tag.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_names_the_actor_exactly() {
        let (world, _, a, _) = pair_world();
        let names = ["guard", "Captain"];
        let mut paired = [Paired::default(); 2];
        assert!(bind_object_id_to_actor_by_tag(
            &world,
            &names,
            "Captain",
            a,
            &mut paired
        ));
        assert_eq!(paired, [Paired::default(), mapped_to(a)]);
        let mut paired = [Paired::default(); 2];
        for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard "] {
            assert!(
                !bind_object_id_to_actor_by_tag(&world, &names, tag, a, &mut paired),
                "{tag}"
            );
        }
        assert_eq!(paired, [Paired::default(); 2]);
    }

    /// `FindActorByTag` (0x007D0510) answers the first actor of the name (the return at 0x007D056D): only it is paired.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_maps_the_first_actor_of_the_name() {
        let (world, _, a, _) = pair_world();
        let mut paired = [Paired::default(); 3];
        assert!(bind_object_id_to_actor_by_tag(
            &world,
            &["x", "twin", "twin"],
            "twin",
            a,
            &mut paired
        ));
        assert_eq!(paired, [Paired::default(), mapped_to(a), Paired::default()]);
    }

    /// No actor of the name: `JZ` at 0x007E339F to `XOR AL,AL` at 0x007E33BA, false and nothing changed, for -1 as for a
    /// creature (the id is not looked at).
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_a_tag_no_actor_has_maps_nothing() {
        let (world, _, a, _) = pair_world();
        let mut paired = [Paired::default(); 1];
        for object in [a, crate::scripting::value::OBJECT_INVALID] {
            assert!(!bind_object_id_to_actor_by_tag(
                &world,
                &["guard"],
                "nobody",
                object,
                &mut paired
            ));
            assert!(!bind_object_id_to_actor_by_tag(&world, &[], "guard", object, &mut []));
        }
        assert_eq!(paired, [Paired::default()]);
    }

    /// A creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140 at 0x007E3196), true.
    /// LoadCutscene's loop (0x0066D493..0x0066D4EA) takes the pairs in order: a later creature for the same actor is in the
    /// earlier one's place, each other actor its own.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_the_last_creature_for_an_actor_wins() {
        let (world, _, a, b) = pair_world();
        let names = ["first", "second"];
        let mut paired = [Paired::default(); 2];
        for (tag, o) in [("first", a), ("second", a), ("first", b)] {
            assert!(bind_object_id_to_actor_by_tag(&world, &names, tag, o, &mut paired));
        }
        assert_eq!(paired, [mapped_to(b), mapped_to(a)]);
        assert_eq!(paired[0].object(), Some(b));
    }

    /// An id that is no object: one nothing has (`GetGameObjectById` 0x005D5840 null, the `JZ` at 0x007E334E) and an area
    /// or the module (slot 0x18 null, the `JZ` at 0x007E335B) answer false (0x007E3373) and change nothing, an earlier
    /// pair's work kept.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_an_id_of_no_object_changes_nothing() {
        let (world, area, a, _) = pair_world();
        let names = ["guard", "fresh"];
        let mut paired = [Paired::default(); 2];
        assert!(bind_object_id_to_actor_by_tag(&world, &names, "guard", a, &mut paired));
        for id in [9999, area, world.module()] {
            for tag in names {
                assert!(
                    !bind_object_id_to_actor_by_tag(&world, &names, tag, id, &mut paired),
                    "{tag} {id}"
                );
            }
        }
        assert_eq!(paired, [mapped_to(a), Paired::default()]);
    }

    /// The id -1 (`CMP EAX,-1`, the `JZ` at 0x007E3344 to 0x007E3379) is `BindObjectToActor` with no object: the actor's
    /// model made "tools_null" (0x007E32F8), nothing mapped, and the answer true (`MOV AL,1` at 0x007E3305). A creature an
    /// earlier pair mapped stays (+0x1C0 is not written).
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_no_object_nulls_the_model_and_answers_true() {
        let (world, _, a, _) = pair_world();
        let names = ["guard", "mapped"];
        let mut paired = [Paired::default(); 2];
        assert!(bind_object_id_to_actor_by_tag(&world, &names, "mapped", a, &mut paired));
        for tag in names {
            assert!(bind_object_id_to_actor_by_tag(
                &world,
                &names,
                tag,
                crate::scripting::value::OBJECT_INVALID,
                &mut paired
            ));
        }
        assert_eq!(paired[0], nulled());
        assert_eq!(paired[0].object(), None);
        assert_eq!(
            paired[1],
            Paired {
                null_model: true,
                ..mapped_to(a)
            }
        );
        assert_eq!(paired[1].object(), Some(a));
    }

    /// An object that is neither a creature nor a placeable (slots 0x10 and 0x24 both null, the `JZ` at 0x007E312D) goes
    /// the way of no object: the null model, nothing mapped, true.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_an_object_of_another_kind_nulls_the_model() {
        let (mut world, area, _, _) = pair_world();
        let names = ["guard"];
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let other = world.add(kind, "other", "other", area, Vec3::ZERO);
            let mut paired = [Paired::default(); 1];
            assert!(
                bind_object_id_to_actor_by_tag(&world, &names, "guard", other, &mut paired),
                "{kind:?}"
            );
            assert_eq!(paired, [nulled()], "{kind:?}");
        }
    }

    /// A placeable (slot 0x24, with no creature at slot 0x10) is the bind record's object and gives the actor its model
    /// (+0x1BC at 0x007E31E4), true; the mapped creature (+0x1C0) is another field, which `Actor::Bind` (0x007E36B0) reads
    /// first: a creature paired before or after it is the one bound.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_a_placeable_is_bound_where_no_creature_is_mapped() {
        let (mut world, area, a, _) = pair_world();
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let names = ["prop", "before", "after"];
        let mut paired = [Paired::default(); 3];
        for (tag, o) in [
            ("prop", chest),
            ("before", a),
            ("before", chest),
            ("after", chest),
            ("after", a),
        ] {
            assert!(bind_object_id_to_actor_by_tag(&world, &names, tag, o, &mut paired));
        }
        let placed = Paired {
            placeable: Some(chest),
            ..Default::default()
        };
        assert_eq!(paired[0], placed);
        assert_eq!(paired[0].object(), Some(chest));
        let both = Paired {
            creature: Some(a),
            ..placed
        };
        assert_eq!(paired[1..], [both, both]);
        assert_eq!(paired[1].object(), Some(a));
    }

    /// The mapped creature is the actor's, whatever its mapping tag names (`Actor::Bind` 0x007E36B0 looks the tag up only
    /// while +0x1C0 is -1), and it joins no list of bound objects (only the lookup's 0x007E3831 adds): another actor whose
    /// mapping tag names it still finds it. An actor whose pair failed, or only nulled its model, is still looked up.
    #[test]
    fn bind_object_id_to_actor_by_tag_0x007e3390_a_mapped_object_is_kept_out_of_the_bound_list() {
        let (world, _, a, b) = pair_world();
        let names = ["hero_actor", "other", "failed", "nulled"];
        let mut paired = [Paired::default(); 4];
        // Actor 0 (mapping tag "a") is mapped to b by its name.
        assert!(bind_object_id_to_actor_by_tag(
            &world,
            &names,
            "hero_actor",
            b,
            &mut paired
        ));
        assert!(!bind_object_id_to_actor_by_tag(
            &world,
            &names,
            "failed",
            9999,
            &mut paired
        ));
        assert!(bind_object_id_to_actor_by_tag(
            &world,
            &names,
            "nulled",
            crate::scripting::value::OBJECT_INVALID,
            &mut paired
        ));
        assert_eq!(paired[0].object(), Some(b));
        let mut taken = Henchmen::default();
        // Actor 1, mapping tag "b", unpaired: its lookup finds b, bound by actor 0's pair but in no list.
        assert_eq!(paired[1].object(), None);
        assert_eq!(bound_object(&world, "b", &[], &mut taken), Some(b));
        assert_eq!(taken.bound, [b]);
        // Actors 2 and 3, mapping tag "a": no object of their own, so the tag is resolved.
        assert_eq!(paired[2].object(), None);
        assert_eq!(paired[3].object(), None);
        assert_eq!(bound_object(&world, "a", &[], &mut taken), Some(a));
    }

    /// The cut's henchman tag in these tests, and a creature's tag that is it.
    const DOG: &str = "gen00fl_dog";

    /// 0x007E319B..0x007E31CF: a creature whose tag (+0xB8) is the cut's henchman tag (+0x210) exactly (`std::operator==`
    /// 0x004C0DE0), while the cut names one (+0x224) and the player has no henchman actor (+0x22C), takes it.
    #[test]
    fn bind_object_to_actor_0x007e30b0_a_creature_of_the_henchman_tag_takes_the_henchman_actor() {
        assert!(bind_object_to_actor_takes_henchman(
            None,
            DOG,
            ObjectType::Creature,
            DOG
        ));
    }

    /// The `JZ` at 0x007E31C5: the compare is a `wstring::compare`, so a tag that differs in case alone, is longer, or is
    /// only the tag's beginning does not take the henchman actor.
    #[test]
    fn bind_object_to_actor_0x007e30b0_a_tag_that_differs_even_in_case_does_not_take_the_henchman_actor() {
        for tag in ["GEN00FL_DOG", "Gen00fl_dog", "gen00fl_dog2", "gen00fl", "", "other"] {
            assert!(
                !bind_object_to_actor_takes_henchman(None, DOG, ObjectType::Creature, tag),
                "{tag}"
            );
        }
    }

    /// The `JZ` at 0x007E31A2: a cut that names no henchman tag (+0x224 zero) has no henchman actor, whatever the
    /// creature's tag, the empty one included.
    #[test]
    fn bind_object_to_actor_0x007e30b0_a_cut_with_no_henchman_tag_has_no_henchman_actor() {
        assert!(!bind_object_to_actor_takes_henchman(None, "", ObjectType::Creature, ""));
        assert!(!bind_object_to_actor_takes_henchman(
            None,
            "",
            ObjectType::Creature,
            DOG
        ));
    }

    /// The `JNZ` at 0x007E31AF: with a henchman actor already held (+0x22C not zero) a later creature of the tag does not
    /// take it.
    #[test]
    fn bind_object_to_actor_0x007e30b0_the_first_henchman_actor_is_kept() {
        for held in [0, 3] {
            assert!(!bind_object_to_actor_takes_henchman(
                Some(held),
                DOG,
                ObjectType::Creature,
                DOG
            ));
        }
    }

    /// 0x007E3189: the henchman test is on the creature branch alone; a placeable (slot 0x24's branch at 0x007E31D6), or an
    /// object of another kind (the null model at 0x007E32F8), of the tag never takes the henchman actor.
    #[test]
    fn bind_object_to_actor_0x007e30b0_only_a_creature_takes_the_henchman_actor() {
        for kind in [ObjectType::Placeable, ObjectType::Waypoint] {
            assert!(!bind_object_to_actor_takes_henchman(None, DOG, kind, DOG));
        }
    }

    /// 0x007E3196: a creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140), in the
    /// place of a creature mapped before, and the answer is true (0x007E32F4).
    #[test]
    fn bind_object_to_actor_0x007e30b0_a_creature_becomes_the_mapped_object() {
        let (world, _, a, b) = pair_world();
        let mut actor = Paired::default();
        assert!(bind_object_to_actor(&world, a, &mut actor));
        assert_eq!(actor, mapped_to(a));
        assert!(bind_object_to_actor(&world, b, &mut actor));
        assert_eq!(actor, mapped_to(b));
        assert_eq!(actor.object(), Some(b));
    }

    /// 0x007E31E4: a placeable (slot 0x10 null, slot 0x24 not) is the actor's placeable (+0x1BC) and maps no creature; true.
    #[test]
    fn bind_object_to_actor_0x007e30b0_a_placeable_becomes_the_actors_placeable() {
        let (mut world, area, _, _) = pair_world();
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let mut actor = Paired::default();
        assert!(bind_object_to_actor(&world, placeable, &mut actor));
        assert_eq!(
            actor,
            Paired {
                placeable: Some(placeable),
                ..Paired::default()
            }
        );
        assert_eq!(actor.object(), Some(placeable));
    }

    /// The `JZ` at 0x007E312D to 0x007E32F8: an object neither creature nor placeable, like no object at all (the `JZ` at
    /// 0x007E30FE, the id -1 of `BindObjectIdToActor` 0x007E3330), makes the model the null one, maps nothing, leaves what
    /// was mapped before and answers true (0x007E3305).
    #[test]
    fn bind_object_to_actor_0x007e30b0_any_other_object_nulls_the_model_and_keeps_what_was_mapped() {
        let (mut world, area, a, _) = pair_world();
        let waypoint = world.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        let kept = Paired {
            creature: Some(a),
            null_model: true,
            ..Paired::default()
        };
        let mut actor = Paired::default();
        assert!(bind_object_to_actor(&world, waypoint, &mut actor));
        assert_eq!(actor, nulled());
        assert_eq!(actor.object(), None);
        let mut actor = mapped_to(a);
        assert!(bind_object_to_actor(&world, waypoint, &mut actor));
        assert_eq!(actor, kept);
        // No object: through the pair of the id -1.
        let mut paired = [mapped_to(a)];
        assert!(bind_object_id_to_actor_by_tag(
            &world,
            &["x"],
            "x",
            crate::scripting::value::OBJECT_INVALID,
            &mut paired
        ));
        assert_eq!(paired[0], kept);
    }

    /// `Actor::Bind` 0x007E36B0: an actor with no mapping tag (+0x58 zero, the JZ at 0x007E372D) resolves nothing, and nothing
    /// goes into the bound list.
    #[test]
    fn actor_bind_0x007e36b0_an_empty_mapping_tag_resolves_nothing() {
        let (world, _, _, _) = resolve_world();
        let mut taken = Henchmen::default();
        assert_eq!(bound_object(&world, "", &[], &mut taken), None);
        assert!(taken.bound.is_empty());
        assert_eq!(taken.counter, 0);
    }

    /// 0x007E374E: a tag that is not `HENCHMAN` is resolved with index 0, the counter untouched; an object it finds already
    /// in the bound list (`VectorContains` at 0x007E37D0) is not bound again, by the same actor or another.
    #[test]
    fn actor_bind_0x007e36b0_a_plain_tag_binds_its_object_once() {
        let (mut world, area, _, _) = resolve_world();
        let guard = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::new(1.0, 0.0, 0.0));
        let mut taken = Henchmen::default();
        assert_eq!(bound_object(&world, "guard", &[], &mut taken), Some(guard));
        assert_eq!(taken.counter, 0);
        assert_eq!(bound_object(&world, "guard", &[], &mut taken), None);
        assert_eq!(taken.bound, [guard]);
    }

    /// 0x007E385D: the resolved object is pushed onto the bound list after `BindObjectToActor`, whatever its kind: a waypoint
    /// that leaves its actor the null model is still taken, so no later actor binds it.
    #[test]
    fn actor_bind_0x007e36b0_any_resolved_object_goes_into_the_bound_list() {
        let (mut world, area, _, _) = resolve_world();
        let mark = world.add(ObjectType::Waypoint, "mark", "mark", area, Vec3::new(1.0, 0.0, 0.0));
        let mut taken = Henchmen::default();
        let found = bound_object(&world, "mark", &[], &mut taken);
        assert_eq!(found, Some(mark));
        let mut actor = Paired::default();
        bind_object_to_actor(&world, mark, &mut actor);
        assert!(actor.null_model);
        assert_eq!(taken.bound, [mark]);
        assert_eq!(bound_object(&world, "mark", &[], &mut taken), None);
    }

    /// The CALL at 0x007E3847: what the mapping tag resolved goes through `BindObjectToActor` (0x007E30B0), which maps a
    /// creature (0x007E3196), binds a placeable (0x007E31E4) and leaves any other kind the null model with nothing bound
    /// (0x007E32F8).
    #[test]
    fn actor_bind_0x007e36b0_binds_what_its_tag_resolved_by_its_kind() {
        let (mut world, area, _, _) = resolve_world();
        let at = Vec3::new(1.0, 0.0, 0.0);
        let guard = world.add(ObjectType::Creature, "guard", "guard", area, at);
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, at);
        let mark = world.add(ObjectType::Waypoint, "mark", "mark", area, at);
        let mut taken = Henchmen::default();
        let mut bind = |tag: &str| {
            let mut actor = Paired::default();
            let found = bound_object(&world, tag, &[], &mut taken).unwrap();
            assert!(bind_object_to_actor(&world, found, &mut actor));
            actor
        };
        let actor = bind("guard");
        assert_eq!(
            (actor.creature, actor.placeable, actor.null_model),
            (Some(guard), None, false)
        );
        let actor = bind("chest");
        assert_eq!(
            (actor.creature, actor.placeable, actor.null_model),
            (None, Some(chest), false)
        );
        let actor = bind("mark");
        assert_eq!((actor.object(), actor.null_model), (None, true));
        assert_eq!(taken.bound, [guard, chest, mark]);
    }

    /// 0x007E3889 then 0x007E3902: an actor bound nothing that names a model has that model made, whatever template it
    /// names too; only one that names no model has its template's figure, and one that names neither has nothing.
    #[test]
    fn actor_bind_0x007e36b0_a_named_model_is_made_before_the_template() {
        assert_eq!(bind_own_model("prop", ""), Some(OwnModel::Model));
        assert_eq!(bind_own_model("prop", "guard"), Some(OwnModel::Model));
        assert_eq!(bind_own_model("tools_null", "guard"), Some(OwnModel::Model));
        assert_eq!(bind_own_model("", "guard"), Some(OwnModel::Figure));
        assert_eq!(bind_own_model("", ""), None);
    }

    /// 0x007E3B35..0x007E3B5F: the model is given the actor's scale only where it is not exactly 1 (`FLD1`, `FCOMP`, the
    /// `JNP` at 0x007E3B42); a scale of 1 leaves the model's scale as it was.
    #[test]
    fn actor_bind_0x007e36b0_scales_the_model_only_where_the_scale_is_not_one() {
        assert_eq!(bind_model_scale(1.0), None);
        assert_eq!(bind_model_scale(1.5), Some(1.5));
        assert_eq!(bind_model_scale(0.5), Some(0.5));
        assert_eq!(bind_model_scale(0.0), Some(0.0));
    }

    /// The digits of a `HENCHMAN` tag are read as the exe's `wcstol(s, 0, 0)` reads them (0x004C0950), which a script's
    /// author may have meant otherwise but the game takes so: a leading 0 is octal, 0x hex, and nothing readable is 0.
    #[test]
    fn a_henchman_tags_digits_are_read_as_wcstol_reads_them() {
        // No number is index 0, the hero's place, and a negative one is past the end.
        let world = World::default();
        assert_eq!(
            resolve_tag(&world, "HENCHMAN abc", &[], 0),
            Some(world.hero()),
            "the party's first is the hero"
        );
        assert_eq!(resolve_tag(&world, "HENCHMAN -1", &[], 0), None);
        let (world, _, first, second) = resolve_world();
        assert_eq!(resolve_tag(&world, "HENCHMAN 0x2", &[], 0), Some(second));
        assert_eq!(resolve_tag(&world, "HENCHMAN 01", &[], 0), Some(first));
    }

    /// A world for `CutscenePlayer::ResolveTag` (0x007CD0A0): the hero in an area at the origin, two followers after it in the
    /// party (`first`, `second`). Answers (world, area, first, second).
    fn resolve_world() -> (World, u32, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        if let Some(h) = world.place_mut(hero) {
            h.position = Vec3::ZERO;
        }
        let mut follower = |tag: &str| {
            let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::new(50.0, 0.0, 0.0));
            crate::game::party::membership::set_follower_state(&mut world, o, 1);
            o
        };
        let (first, second) = (follower("gen00fl_alistair"), follower("gen00fl_wynne"));
        (world, area, first, second)
    }

    /// ResolveTag 0x007CD0A0 hands the resolver the player's owner (+0x244), and its exact `OWNER` compare (0x007F2DC6) answers
    /// that owner itself: a cut with no owner (-1 from the constructors) binds nothing, not an object tagged `OWNER`.
    #[test]
    fn resolve_tag_owner_is_the_cuts_owner_and_none_without_one() {
        let (mut world, area, first, _) = resolve_world();
        let decoy = world.add(ObjectType::Creature, "OWNER", "decoy", area, Vec3::new(1.0, 0.0, 0.0));
        let owner = [("OWNER".to_owned(), first)];
        assert_eq!(resolve_tag(&world, "OWNER", &owner, 0), Some(first));
        assert_eq!(resolve_tag(&world, "OWNER", &[], 0), None);
        // The nearness branch would have found the decoy: the OWNER compare comes first.
        assert_eq!(
            crate::conversation::tags::nearest_by_tag_of_owner_or_leader(
                &world,
                "OWNER",
                crate::scripting::value::OBJECT_INVALID,
                false
            ),
            Some(decoy)
        );
        assert_eq!(bound_object(&world, "OWNER", &[], &mut Henchmen::default()), None);
    }

    /// 0x007F2DDF: `PLAYER` exactly is the party's leader; "Player" is an ordinary tag, found by nearness.
    #[test]
    fn resolve_tag_player_is_the_leader_only_in_capitals() {
        let (mut world, area, _, _) = resolve_world();
        assert_eq!(
            resolve_tag(&world, crate::conversation::tags::PLAYER_TAG, &[], 0),
            Some(crate::game::party::membership::leader(world.party_state()))
        );
        assert_eq!(resolve_tag(&world, "Player", &[], 0), None);
        let named = world.add(ObjectType::Creature, "Player", "named", area, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(resolve_tag(&world, "Player", &[], 0), Some(named));
        assert_eq!(
            resolve_tag(&world, crate::conversation::tags::PLAYER_TAG, &[], 0),
            Some(crate::game::party::membership::leader(world.party_state()))
        );
    }

    /// 0x007CD0B4 pushes the caller's index as the resolver's; a non-zero one names the member at it: `TEST EDI, EDI; JNZ` at
    /// 0x007F2F15 jumps past the substr and StringToInt of the tag's digits. Past the party's end, none.
    #[test]
    fn resolve_tag_index_overrides_the_tags_digits() {
        let (world, _, first, second) = resolve_world();
        let owner = [("OWNER".to_owned(), 999)];
        assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 2), Some(second));
        assert_eq!(resolve_tag(&world, "HENCHMAN_2", &owner, 1), Some(first));
        assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 3), None);
    }

    /// With index 0 (an ordinary actor, `PUSH 0` at 0x007E374E) the number is read from the tag's tenth unit on, and
    /// `HENCH:<tag>` names the first member after the leader with that tag.
    #[test]
    fn resolve_tag_reads_the_tags_own_number_or_member_tag_with_no_index() {
        let (world, _, first, second) = resolve_world();
        let owner = [("OWNER".to_owned(), 999)];
        assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 0), Some(first));
        assert_eq!(resolve_tag(&world, "HENCHMAN_2", &owner, 0), Some(second));
        assert_eq!(resolve_tag(&world, "HENCH:gen00fl_wynne", &owner, 0), Some(second));
        assert_eq!(resolve_tag(&world, "HENCH:nobody_here", &owner, 0), None);
        // The `:` form is tried before the index is looked at (0x007F2E4D, the index at 0x007F2F11): an index changes nothing.
        assert_eq!(resolve_tag(&world, "HENCH:gen00fl_alistair", &owner, 2), Some(first));
        assert_eq!(resolve_tag(&world, "HENCH:nobody_here", &owner, 1), None);
    }

    /// `Actor::Bind`'s `HENCHMAN` loop (0x007E3760) hands ResolveTag the player's counter, raised first: the actors take the
    /// party's members in turn from place 1, one bound already by its tag is passed over, and the counter is left where the
    /// last answer came from.
    #[test]
    fn resolve_tag_is_asked_with_the_counter_by_each_henchman_actor() {
        let (world, _, first, second) = resolve_world();
        let owner = [("OWNER".to_owned(), 999)];
        let mut cut = Henchmen::default();
        assert_eq!(
            bound_object(&world, "HENCH:gen00fl_alistair", &owner, &mut cut),
            Some(first)
        );
        assert_eq!(cut.counter, 0);
        // Place 1 is bound: round again, place 2.
        assert_eq!(bound_object(&world, "HENCHMAN_1", &owner, &mut cut), Some(second));
        assert_eq!(cut.counter, 2);
        // Place 3 is past the party's end: -1 leaves the loop (0x007E3789).
        assert_eq!(bound_object(&world, "HENCHMAN_1", &owner, &mut cut), None);
        assert_eq!(cut.counter, 3);
        assert_eq!(cut.bound, [first, second]);
    }

    /// A `HENCHMAN` tag under ten units is no party form (0x007F2DFF): the resolver finds it by nearness whatever the counter
    /// (raised once all the same). A second actor of it is where the exe goes round for ever; here it binds nothing.
    #[test]
    fn resolve_tag_finds_a_short_henchman_tag_by_nearness() {
        let (mut world, area, _, _) = resolve_world();
        let named = world.add(
            ObjectType::Creature,
            "HENCHMAN1",
            "named",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(resolve_tag(&world, "HENCHMAN1", &[], 1), Some(named));
        let mut cut = Henchmen::default();
        assert_eq!(bound_object(&world, "HENCHMAN1", &[], &mut cut), Some(named));
        assert_eq!(cut.counter, 1);
        assert_eq!(bound_object(&world, "HENCHMAN1", &[], &mut cut), None);
        assert_eq!(cut.bound, [named]);
    }

    /// 0x007F2F66: a member at the index who is the owner the player passed (+0x244) answers none, by the tag's digits or by
    /// the index.
    #[test]
    fn resolve_tag_answers_none_for_the_owner_as_a_henchman() {
        let (world, _, first, second) = resolve_world();
        let owned = [("OWNER".to_owned(), first)];
        assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owned, 0), None);
        assert_eq!(resolve_tag(&world, "HENCHMAN_9", &owned, 1), None);
        assert_eq!(resolve_tag(&world, "HENCHMAN_9", &owned, 2), Some(second));
    }

    /// Any other tag: the nearest active object of it to the owner (`PUSH 0` at 0x007CD0B5, includeInactive), or to the
    /// leader where the owner is no creature.
    #[test]
    fn resolve_tag_finds_the_nearest_active_object_to_the_owner_or_the_leader() {
        let (mut world, area, _, _) = resolve_world();
        let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::new(10.0, 0.0, 0.0));
        let by_owner = world.add(ObjectType::Creature, "guard", "g1", area, Vec3::new(11.0, 0.0, 0.0));
        let by_hero = world.add(ObjectType::Creature, "guard", "g2", area, Vec3::new(1.0, 0.0, 0.0));
        let owned = [("OWNER".to_owned(), owner)];
        assert_eq!(resolve_tag(&world, "guard", &owned, 0), Some(by_owner));
        // This branch does not look at the index.
        assert_eq!(resolve_tag(&world, "guard", &owned, 2), Some(by_owner));
        // No owner: measured from the leader, at the origin.
        assert_eq!(resolve_tag(&world, "guard", &[], 0), Some(by_hero));
        // The nearest one inactive is passed over.
        world.activity_mut(by_owner).unwrap().active = false;
        assert_eq!(resolve_tag(&world, "guard", &owned, 0), Some(by_hero));
    }

    fn action(kind: ActionKind, start: f32, stop: f32) -> step::Action {
        step::Action {
            kind_type: kind as u8,
            start,
            stop,
            text: 7,
            ..Default::default()
        }
    }

    fn actor(actions: Vec<step::Action>) -> step::Actor {
        step::Actor {
            id: 1,
            origin_position: Vec3::ZERO,
            origin_orientation: Quat::IDENTITY,
            pose: None,
            previous_pose: None,
            camera_target: None,
            actions,
        }
    }

    /// `ActionSound::Update` (0x007D3100): the first run while the action is live, the instance not playing and the started
    /// byte (+0x48) clear (0x007D3230..0x007D324D), starts the sound (`Start` at 0x007D32CB) and sets the byte (0x007D32D1).
    #[test]
    fn action_sound_update_0x007d3100_the_first_live_run_starts_the_sound() {
        let actors = [actor(vec![action(ActionKind::Sound, 1.0, 5.0)])];
        let mut started = HashSet::new();
        assert!(
            starts(&actors, &[0.9], 0.8, 0.9, false, true, &mut started).is_empty(),
            "not yet live"
        );
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
        assert!(started.contains(&(0, 0)));
    }

    /// 0x007D325C: outside the player's state 5 (never entered) `Start` is called with no position: a sound first run late
    /// in its action, as in the frame's step after a seek's landing, begins at its event's beginning (no
    /// `SetPlaybackPositionMs`, 0x007D32B7); a spoken line first run there, past its window, does not sound.
    #[test]
    fn action_sound_update_0x007d3100_a_late_start_begins_at_the_events_beginning() {
        let actors = [actor(vec![
            action(ActionKind::Sound, 1.0, 5.0),
            action(ActionKind::SpeakLine, 1.0, 5.0),
        ])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[3.0], 3.0, 3.0, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
    }

    /// `Actor::Advance` (0x007DA1E0) leaves the update out of a step whose `playAll` is clear (0x007DA40F: the sound's slot
    /// 0x18 answers true), a seek's (0x007E4379) or the cut's first (0x007E43F3): nothing starts in it and the byte stays
    /// clear, and the next step with `playAll` set, at the same time shown, starts the sound.
    #[test]
    fn action_sound_update_0x007d3100_is_not_run_by_a_step_without_play_all() {
        let actors = [actor(vec![action(ActionKind::Sound, 0.0, 5.0)])];
        let mut started = HashSet::new();
        assert!(starts(&actors, &[0.0], 0.0, 0.0, false, false, &mut started).is_empty());
        assert!(started.is_empty());
        assert_eq!(
            starts(&actors, &[0.0], 0.0, 0.0, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
    }

    /// `Actor::Advance` (0x007DA40F): a step with `playAll` clear (the cut's first, a jump's) runs none of the four sounding
    /// kinds, so a line, a face or a movie at the step's time starts nothing; at the next step its first run is past the
    /// window and it never starts, as a jump passes it over.
    #[test]
    fn a_step_without_play_all_starts_no_line_face_or_movie() {
        let actors = [actor(vec![
            action(ActionKind::SpeakLine, 3.0, 4.0),
            action(ActionKind::AnimateFace, 3.0, 1e10),
            action(ActionKind::PlayMovie, 3.0, 4.0),
        ])];
        let mut started = HashSet::new();
        assert!(starts(&actors, &[3.0], 3.0, 3.0, false, false, &mut started).is_empty());
        assert!(started.is_empty());
        assert!(
            starts(&actors, &[3.033], 3.0, 3.033, false, true, &mut started).is_empty(),
            "past the window"
        );
    }

    /// The update runs at each of the step's times while the action is live (0x007DA1E0 over `step_times`): a sound action
    /// that begins and ends within one frame's step starts, though the frame's last time is past its stop.
    #[test]
    fn action_sound_update_0x007d3100_starts_at_any_of_the_steps_times() {
        let actors = [actor(vec![action(ActionKind::Sound, 1.0, 1.01)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0, 1.01, 1.033], 0.967, 1.033, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
        // A step whose times all miss the action starts nothing.
        let mut started = HashSet::new();
        assert!(starts(&actors, &[1.033], 1.0101, 1.033, false, true, &mut started).is_empty());
    }

    /// 0x007D324D: the started byte set, later runs start nothing, at a later time of the same step or a later step, even
    /// once the event has ended and no longer plays.
    #[test]
    fn action_sound_update_0x007d3100_starts_a_sound_once() {
        let actors = [actor(vec![action(ActionKind::Sound, 1.0, 5.0)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0, 2.0], 0.9, 2.0, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
        assert!(starts(&actors, &[3.0], 2.0, 3.0, false, true, &mut started).is_empty());
        assert!(starts(&actors, &[4.9], 4.8, 4.9, false, true, &mut started).is_empty());
    }

    /// A seek's `ResetActions` runs `ActionSound::Stop` (0x007CD2D0), which clears the started byte (0x007CD2E1). The seek's
    /// own step (`playAll` clear, 0x007E4379) runs no update of the sound; the frame's step after it starts the sound again,
    /// from its beginning; another action's stop leaves it begun.
    #[test]
    fn action_sound_stop_0x007cd2d0_lets_the_next_live_run_start_the_sound_again() {
        let actors = [actor(vec![
            action(ActionKind::Sound, 1.0, 5.0),
            action(ActionKind::Sound, 1.0, 5.0),
        ])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Sound(0, 0), Started::Sound(0, 1)]
        );
        crate::conversation::cutscene::actions::action_sound_stop(&mut started, (0, 0));
        assert!(
            starts(&actors, &[3.0], 3.0, 3.0, false, false, &mut started).is_empty(),
            "the seek's own step"
        );
        assert_eq!(
            starts(&actors, &[3.033], 3.0, 3.033, false, true, &mut started),
            [Started::Sound(0, 0)]
        );
    }

    /// `ActionSpeakLine::Update` (0x007CF840): +0x48, set at 0x007CF8C5 by the first run in the window, ends every later run
    /// at 0x007CF8BB: the line is begun once, even by a second run still inside its window.
    #[test]
    fn action_speak_line_update_0x007cf840_begins_a_line_once() {
        let actors = [actor(vec![action(ActionKind::SpeakLine, 1.0, 5.0)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Line(0, 0)]
        );
        assert!(starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started).is_empty());
        assert!(starts(&actors, &[1.0005], 1.0, 1.0005, false, true, &mut started).is_empty());
    }

    /// `ActionSpeakLine::Update` (0x007CF840): a line whose first run is past its window (0x007CF887, 0x007CF89B) takes the
    /// path at 0x007CFB50, which neither begins the voice nor sets the subtitle: no `Started::Line`, so the subtitle is untouched.
    #[test]
    fn action_speak_line_update_0x007cf840_a_line_first_run_late_neither_sounds_nor_shows() {
        let actors = [actor(vec![action(ActionKind::SpeakLine, 1.0, 5.0)])];
        let mut started = HashSet::new();
        assert!(starts(&actors, &[2.0], 2.0, 2.0, false, true, &mut started).is_empty());
        assert!(starts(&actors, &[1.5, 3.0], 0.0, 3.0, false, true, &mut started).is_empty());
        assert!(started.is_empty());
    }

    /// `ActionSpeakLine::Update` (0x007CF840): a begun line's voice holds the speaking count (+0xE8, ADD at 0x007CFA05) until
    /// it is over (0x007CFC07), so a PlayUntilVo cut at its end is not finished while it speaks (`IsFinished` 0x007CD290).
    #[test]
    fn action_speak_line_update_0x007cf840_a_speaking_line_holds_a_play_until_vo_cut() {
        assert!(!is_finished(true, true, true), "the line still speaks");
        assert!(is_finished(true, true, false), "its voice is over");
        assert!(is_finished(true, false, true), "a cut not waiting on its voice");
    }

    /// `ActionPlayMovie::Update` (0x007CE740): the first run in its window starts the movie (0x007CE795, 0x007CE7AA), a run at
    /// or past its length stops it (0x007CE85E); a line's cut plays none.
    #[test]
    fn a_movie_starts_in_its_first_run_and_stops_at_its_length() {
        let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Movie(0, 0)]
        );
        assert!(starts(&actors, &[2.0], 1.0, 2.0, false, true, &mut started).is_empty());
        assert_eq!(
            starts(&actors, &[3.0], 2.0, 3.0, false, true, &mut started),
            [Started::MovieStopped(0, 0)]
        );
        assert!(started.is_empty(), "the stop clears the started flag");
        assert!(starts(&actors, &[1.0], 0.9, 1.0, true, true, &mut HashSet::new()).is_empty());
    }

    /// `ActionPlayMovie::Update` (0x007CE740): the start sets the started flag (+0x44, 0x007CE809), so a later run inside the
    /// window does not start the movie again.
    #[test]
    fn a_started_movie_is_not_started_again_in_its_window() {
        let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Movie(0, 0)]
        );
        assert!(started.contains(&(0, 0)));
        assert!(starts(&actors, &[1.0], 1.0, 1.0, false, true, &mut started).is_empty());
    }

    /// `ActionPlayMovie::Update` (0x007CE740): its Stop clears the started flag (0x007CE880 writes +0x44 = 0), so when the
    /// cut's clock comes back to the action's start the movie starts again.
    #[test]
    fn a_stopped_movie_starts_again_in_a_later_window() {
        let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
        let mut started = HashSet::new();
        starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started);
        assert_eq!(
            starts(&actors, &[3.0], 2.0, 3.0, false, true, &mut started),
            [Started::MovieStopped(0, 0)]
        );
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Movie(0, 0)]
        );
    }

    /// `ActionPlayMovie::Update` (0x007CE740): a run past the window (`tLocal - dt > 0`, 0x007CE7AA) does not start the
    /// movie, so one whose start a step passed over never starts, and an unstarted movie is not stopped at its length.
    #[test]
    fn a_movie_whose_window_was_passed_over_never_starts() {
        let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
        let mut started = HashSet::new();
        assert!(starts(&actors, &[1.5], 1.4, 1.5, false, true, &mut started).is_empty());
        assert!(starts(&actors, &[3.0], 1.5, 3.0, false, true, &mut started).is_empty());
        assert!(started.is_empty());
    }

    /// `ActionPlayMovie::Stop` (0x007CE880) clears the started byte (+0x44, 0x007CE909): after the stop at the length, a run
    /// in the start window again (the clock back at the action's start) starts the movie again (Update's test at 0x007CE77C).
    #[test]
    fn action_play_movie_stop_0x007ce880_clears_the_started_byte_so_the_movie_can_start_again() {
        let actors = [actor(vec![action(ActionKind::PlayMovie, 1.0, 3.0)])];
        let mut started = HashSet::new();
        starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started);
        assert_eq!(
            starts(&actors, &[3.0], 2.0, 3.0, false, true, &mut started),
            [Started::MovieStopped(0, 0)]
        );
        assert_eq!(
            starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [Started::Movie(0, 0)]
        );
    }

    /// `ActionAnimateFace::Update` (0x007CE9A0): the face is asked for at each run in its first-run window until the host
    /// marks it begun.
    #[test]
    fn a_face_is_asked_for_in_its_first_run_window_until_it_plays() {
        let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
        let mut started = HashSet::new();
        let asked = starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started);
        assert_eq!(asked, [Started::Face(0, 0)]);
        assert!(started.is_empty(), "the host marks it begun, once it plays");
        started.insert((0, 0));
        assert!(starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started).is_empty());
    }

    /// `ActionAnimateFace::Update` (0x007CE9A0): a face whose first run is past its window (0x007CE9B3) takes the seek path,
    /// which acts only in the player's state 5 (0x007CEA56), never entered: a seek over its start never asks for it.
    #[test]
    fn a_face_first_run_late_is_never_asked_for() {
        let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
        let mut started = HashSet::new();
        assert!(starts(&actors, &[3.0], 3.0, 3.0, false, true, &mut started).is_empty());
        assert!(starts(&actors, &[3.5], 3.0, 3.5, false, true, &mut started).is_empty());
        assert!(started.is_empty());
    }

    /// `ActionAnimateFace::Update` (0x007CE9A0): the clock's warm-up runs the start twice with no time between
    /// (`Clock::update`'s first updates step by zero); each such run is in the window (`local - dt` zero, 0x007CE9C8), so a
    /// face not begun is asked for at both; a step whose run before was already past the action's start asks for nothing.
    #[test]
    fn a_face_is_asked_for_at_each_zero_step_run_at_its_start() {
        let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
        let mut started = HashSet::new();
        assert_eq!(
            starts(&actors, &[1.0], 1.0, 1.0, false, true, &mut started),
            [Started::Face(0, 0)]
        );
        assert_eq!(
            starts(&actors, &[1.0], 1.0, 1.0, false, true, &mut started),
            [Started::Face(0, 0)],
            "not yet begun: asked again"
        );
        assert!(
            starts(&actors, &[1.0005], 1.0002, 1.0005, false, true, &mut started).is_empty(),
            "the run before was inside the action"
        );
    }

    /// `ActionAnimateFace::Update` (0x007CE9A0): a begun face (+0x60) skips the start (0x007CE9E0); its clear when the face
    /// finishes (0x007CEACA) only matters at a later run in the window, which the forward-only clock never brings: once begun,
    /// no later run asks for it.
    #[test]
    fn a_begun_face_is_never_asked_for_again() {
        let actors = [actor(vec![action(ActionKind::AnimateFace, 1.0, 1e10)])];
        let mut started = HashSet::from([(0, 0)]);
        for (before, t) in [(1.0, 1.0), (1.0, 2.0), (2.0, 50.0)] {
            assert!(starts(&actors, &[t], before, t, false, true, &mut started).is_empty());
        }
        let mut clock = crate::conversation::cutscene::clock::Clock::new(30.0, 10.0);
        let mut last = clock.time();
        for _ in 0..40 {
            clock.update(0.1);
            assert!(clock.time() >= last, "the clock never goes back");
            last = clock.time();
        }
    }

    /// `SoundEmitter::SoundEmitter` 0x005B8AA0 and `Actor::SetModelPlace` 0x007CF450: an actor's sound emitter is at the origin
    /// until the actor is placed, then at its place, lifted by half its creature's height (0.9 with no record) when it drives
    /// one.
    #[test]
    fn an_actors_sound_emitter_is_at_the_origin_until_placed_then_at_its_place_lifted_for_a_creature() {
        let place = Some(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(emitter_position(None, true, Some(2.0)), Vec3::ZERO);
        assert_eq!(emitter_position(place, false, Some(2.0)), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(emitter_position(place, true, None), Vec3::new(1.0, 2.0, 3.9));
        assert_eq!(emitter_position(place, true, Some(2.0)), Vec3::new(1.0, 2.0, 4.0));
    }

    /// `SampleLodPosition` 0x007D2CF0: the three curves' values (x, y, z) turned by the origin's orientation (0x007D2E21),
    /// plus the origin's place (0x007D2E40), turned by the stage's orientation (0x007D2E49), plus the stage's place
    /// (0x007D2E5C).
    #[test]
    fn sample_lod_position_0x007d2cf0_is_the_curves_through_the_origin_on_the_stage() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = (Vec3::new(10.0, 0.0, 0.0), quarter);
        let origin = (Vec3::new(0.0, 2.0, 0.0), quarter);
        // The curves' (1, 0, 0) turned to (0, 1, 0), plus the origin: (0, 3, 0), on the stage: (-3, 0, 0) from it.
        let at = sample_lod_position(stage, origin, &[1.0, 0.0, 0.0]);
        assert!(at.distance(Vec3::new(7.0, 0.0, 0.0)) < 1e-5, "{at:?}");
        // Each curve is its own axis, in the file's order: (0, 0, 1) is turned by neither quarter about z.
        let at = sample_lod_position(stage, origin, &[0.0, 0.0, 1.0]);
        assert!(at.distance(Vec3::new(8.0, 0.0, 1.0)) < 1e-5, "{at:?}");
    }

    /// `SampleLodPosition` 0x007D2CF0: a cut with other than exactly three LOD curves (the `JZ` at 0x007D2D09, the `CMP` at
    /// 0x007D2D16) is at the stage's place alone, whatever the curves say.
    #[test]
    fn sample_lod_position_0x007d2cf0_without_three_curves_is_the_stage_alone() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = (Vec3::new(10.0, 20.0, 30.0), quarter);
        let origin = (Vec3::new(1.0, 2.0, 3.0), quarter);
        let counts: [&[f32]; 4] = [&[], &[5.0], &[5.0, 6.0], &[5.0, 6.0, 7.0, 8.0]];
        for curves in counts {
            assert_eq!(sample_lod_position(stage, origin, curves), stage.0, "{curves:?}");
        }
    }

    /// `SampleLodPosition` 0x007D2CF0: the origin's turn turns only the curves; its place is added after (0x007D2E40) and
    /// the stage's turn turns both. The origin's place is not turned by the origin's orientation.
    #[test]
    fn sample_lod_position_0x007d2cf0_adds_the_origin_after_its_turn() {
        let half = Quat::from_rotation_z(std::f32::consts::PI);
        let stage = (Vec3::ZERO, Quat::IDENTITY);
        let origin = (Vec3::new(5.0, 0.0, 0.0), half);
        // (1, 0, 0) turned a half: (-1, 0, 0), plus (5, 0, 0): (4, 0, 0). Turning after the add would give (-6, 0, 0).
        let at = sample_lod_position(stage, origin, &[1.0, 0.0, 0.0]);
        assert!(at.distance(Vec3::new(4.0, 0.0, 0.0)) < 1e-5, "{at:?}");
        // The stage's half turns the whole sum: (-4, 0, 0).
        let at = sample_lod_position((Vec3::ZERO, half), origin, &[1.0, 0.0, 0.0]);
        assert!(at.distance(Vec3::new(-4.0, 0.0, 0.0)) < 1e-5, "{at:?}");
    }

    /// `SampleLodPosition` 0x007D2CF0 samples each curve at the time it is given (`ValueAt` 0x007D2440 at 0x007D2DC7,
    /// 0x007D2DD9, 0x007D2DEF): the position follows the curves' values as the time moves, the origin and the stage held.
    #[test]
    fn sample_lod_position_0x007d2cf0_follows_the_curves_values() {
        let stage = (Vec3::new(1.0, 1.0, 1.0), Quat::IDENTITY);
        let origin = (Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY);
        // A curve per axis, each its time times 1, 2 and 3.
        let at = |t: f32| sample_lod_position(stage, origin, &[t, 2.0 * t, 3.0 * t]);
        assert_eq!(at(0.0), Vec3::new(3.0, 1.0, 1.0));
        assert_eq!(at(1.0), Vec3::new(4.0, 3.0, 4.0));
        assert_eq!(at(2.0), Vec3::new(5.0, 5.0, 7.0));
    }

    /// `CutscenePlayer::UpdateLodPositions` 0x007D3A10 through `SampleLodPosition` 0x007D2CF0: an origin with no turn (a file
    /// whose orientation reads as zeros, taken as the identity) adds the curves to the origin unturned; the stage's turn
    /// still turns the sum.
    #[test]
    fn update_lod_positions_0x007d3a10_an_unturned_origin_adds_the_curves_as_they_are() {
        let origin = (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY);
        let curves: &[f32] = &[4.0, 5.0, 6.0];
        let still = (Vec3::new(10.0, 20.0, 30.0), Quat::IDENTITY);
        assert_eq!(sample_lod_position(still, origin, curves), Vec3::new(15.0, 27.0, 39.0));
        // The stage turned a quarter about z: the sum (5, 7, 9) becomes (-7, 5, 9), then the stage's place.
        let turned = (
            Vec3::new(10.0, 20.0, 30.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        );
        let at = sample_lod_position(turned, origin, curves);
        assert!(at.distance(Vec3::new(3.0, 25.0, 39.0)) < 1e-5, "{at:?}");
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): a cut that waits on its voice is not finished while a line speaks.
    #[test]
    fn is_finished_0x007cd290_waits_on_the_voice_only_for_a_play_until_vo_cut() {
        assert!(!is_finished(false, false, false));
        assert!(is_finished(true, false, true));
        assert!(!is_finished(true, true, true));
        assert!(is_finished(true, true, false));
    }

    /// `CutscenePlayer::GetCameraView` (0x007CDC90): the place (+0x70, 0x007CDC9F) and turn (+0x80, 0x007CDCA6-0x007CDCC9) are
    /// the player's camera copied unchanged, with no smoothing.
    #[test]
    fn get_camera_view_0x007cdc90_gives_the_camera_place_and_turn_unchanged() {
        let at = Vec3::new(1.0, -2.0, 3.5);
        let turn = Quat::from_rotation_z(0.75);
        let (position, orientation, _) = get_camera_view((at, turn, 40.0), 1.5);
        assert_eq!(position, at);
        assert_eq!(orientation, turn);
    }

    /// `CutscenePlayer::GetCameraView` (0x007CDC90): the field of view is the cut's (+0x90) over the camera's aspect (slot +0x1C,
    /// FDIVR at 0x007CDCF3): the same cut on a wider screen has a smaller vertical field, and a square one keeps the cut's.
    #[test]
    fn get_camera_view_0x007cdc90_divides_the_field_of_view_by_the_aspect() {
        let camera = (Vec3::ZERO, Quat::IDENTITY, 60.0);
        assert_eq!(get_camera_view(camera, 1.0).2, 60.0);
        assert_eq!(get_camera_view(camera, 2.0).2, 30.0);
        let wide = get_camera_view(camera, 16.0 / 9.0).2;
        let narrow = get_camera_view(camera, 4.0 / 3.0).2;
        assert!(wide < narrow, "{wide} {narrow}");
        assert!((wide - 60.0 * 9.0 / 16.0).abs() < 1e-4, "{wide}");
    }

    /// An animation's clip time is capped a millisecond before its length, and its weight is its curve over 100, within 0
    /// and 1; an action not covering the time plays nothing.
    #[test]
    fn an_animation_is_weighed_by_its_curve_and_capped_before_its_length() {
        let none = (0.0, &[][..]);
        assert_eq!(animation_weight(1.0, 3.0, 2.0, 0.5, none, 50.0, 2.0), Some((0.5, 2.5)));
        assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 250.0, 1.0), Some((1.0, 0.0)));
        assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 50.0, 3.0), None);
        assert_eq!(animation_weight(1.0, 3.0, 1.0, 0.0, none, 50.0, 0.5), None);
    }

    /// `ActionPlayAnimation::Update` (0x007DB400, 0x007DB5AD-0x007DB642): an action linked to movement takes its clip time from
    /// the distance keys, one each 1/30 s: `link * ((1 - f) * key[i] + f * key[i + 1]) + offset`, `i` the action's own time over
    /// 1/30 cut toward zero and `f` the seconds past that key (not a fraction of the step). The speed and the cap before the
    /// length play no part.
    #[test]
    fn a_clip_linked_to_movement_0x007db400_takes_its_time_from_the_distance_keys() {
        /// Fixture: three keys, metres moved by each 1/30 s.
        const KEYS: [f32; 3] = [0.0, 0.1, 0.3];
        let link = 2.0;
        let offset = 0.25;
        // At the action's start: the first key alone.
        assert_eq!(
            linked_clip_time(0.0, link, &KEYS, offset),
            Some(link * KEYS[0] + offset)
        );
        // 0.01 s past key 1: f is 0.01, the seconds past it.
        let past = (1.0 / 30.0 + 0.01) as f32;
        let f = 0.01;
        let want = link * ((1.0 - f) * KEYS[1] + f * KEYS[2]) + offset;
        let time = linked_clip_time(past, link, &KEYS, offset).unwrap();
        assert!((time - want).abs() < 1e-4, "{time} {want}");
        // Through the weight rule, the clock's time (speed times the capped time) gives way to it.
        let (_, through) = animation_weight(1.0, 3.0, 9.0, offset, (link, &KEYS), 100.0, 1.0 + past).unwrap();
        assert!((through - want).abs() < 1e-4, "{through}");
    }

    /// Where an animation action is linked to movement, its distance key shall be the action's time over the double at
    /// 0x00B23438, the float 0.033333 widened, cut toward zero: at 0.033333 s the second key is reached, where a thirtieth
    /// of a second would still give the first. [ActionPlayAnimation::Update 0x007DB400: 0x007DB5C6-0x007DB5CC]
    #[test]
    fn a_linked_clips_keys_are_the_float_0_033333_apart() {
        /// Fixture: three keys far apart, so the key taken shows.
        const KEYS: [f32; 3] = [0.0, 1.0, 5.0];
        assert_eq!(LINK_KEY_STEP.to_bits(), 0x3FA1_1105_E000_0000);
        assert_eq!(linked_clip_time(0.033_333, 1.0, &KEYS, 0.0), Some(1.0));
        assert_eq!(
            linked_clip_time(0.033_332, 1.0, &KEYS, 0.0).map(|t| t < 0.1),
            Some(true)
        );
    }

    /// `ActionPlayAnimation::Update` (0x007DB400): no link above 0 (0, negative, NaN: the `FCOMP` at 0x007DB5AF) leaves the
    /// clock's time; Paragon also keeps it for an empty list, and takes the last key past the list's end (the exe reads past it
    /// unchecked).
    #[test]
    fn a_clip_without_a_link_keeps_the_clocks_time_and_a_short_list_holds_its_last_key() {
        /// Fixture: two keys.
        const KEYS: [f32; 2] = [0.5, 0.75];
        for link in [0.0, -1.0, f32::NAN] {
            assert_eq!(linked_clip_time(0.5, link, &KEYS, 0.0), None);
        }
        assert_eq!(linked_clip_time(0.5, 1.0, &[], 0.0), None);
        assert_eq!(
            animation_weight(1.0, 3.0, 2.0, 0.5, (0.0, &KEYS), 50.0, 2.0),
            Some((0.5, 2.5))
        );
        let late = linked_clip_time(1.0, 1.0, &KEYS, 0.0).unwrap();
        assert!((late - KEYS[1]).abs() < 1e-6, "{late}");
    }

    /// `ActionDrawWeapon::Reset` (0x007D1260): slot 3 is attached by the sheathed column 0x7083F7D4 (PUSH at 0x007D1261), so
    /// the main hand comes back undrawn.
    #[test]
    fn action_draw_weapon_reset_0x007d1260_sheathes_the_main_hand() {
        let (main, _) = action_draw_weapon_reset();
        assert!(!main);
    }

    /// `ActionDrawWeapon::Reset` (0x007D1260): slot 4 is attached by the sheathed column 0xA4C2C80B (PUSH at 0x007D126F), by
    /// its own call, so the off hand comes back undrawn too.
    #[test]
    fn action_draw_weapon_reset_0x007d1260_sheathes_the_off_hand() {
        let (_, off) = action_draw_weapon_reset();
        assert!(!off);
    }

    /// The teardown's `Actor::Reset` (0x007D8920, slot +0x8 at 0x007D8A91) runs `ActionDrawWeapon::Reset` (0x007D1260): a
    /// creature the conversation keeps bound between two line cuts holds its weapons sheathed, whatever the last cut drew,
    /// while the cut playing keeps its own asks.
    #[test]
    fn action_draw_weapon_reset_0x007d1260_leaves_a_bound_creature_sheathed_between_cuts() {
        // No cut playing (the last torn down): the bound creature sheathed.
        assert_eq!(wanted_weapons(&[], &[7]), [(7, action_draw_weapon_reset())]);
        assert_eq!(wanted_weapons(&[], &[7]), [(7, (false, false))]);
        // A cut playing: its own asks stand; a bound creature not in it is sheathed.
        let playing = [(5, (true, true))];
        assert_eq!(
            wanted_weapons(&playing, &[5, 7]),
            [(5, (true, true)), (7, (false, false))]
        );
        // Nothing bound, nothing playing: nothing held, so the creatures are let go.
        assert!(wanted_weapons(&[], &[]).is_empty());
    }

    /// Fixture: a link's `NodeID` that names no node in particular, the target's default node.
    const DEFAULT_NODE: i32 = -1;
    /// Fixture: a crust hook id or a `weaponparts.gda` row.
    const NODE_ID: i32 = 3;

    fn link_of(node: i32, crust: bool) -> step::Link {
        step::Link {
            target: 1,
            node,
            crust,
            offset: None,
        }
    }

    /// `Object::AttachToObjectNode` (0x0054D860) attaches nothing to a target without the node (0x0054D898: a null node returns
    /// false): a crust link whose hook the target lacks, or a bone the row names that it lacks, finds no node.
    #[test]
    fn attach_to_object_node_0x0054d860_attaches_nothing_without_the_node() {
        let target = 1u32;
        let bone = 2u32;
        let no_hook = |_| None;
        let no_name = |_, _: &str| false;
        assert_eq!(
            link_node(&link_of(NODE_ID, true), target, [bone], no_hook, no_name, |_| {
                String::new()
            }),
            None,
            "a crust link with no hook of its id attaches nothing"
        );
        assert_eq!(
            link_node(&link_of(NODE_ID, false), target, [bone], no_hook, no_name, |_| "Prop01"
                .into()),
            None,
            "a bone the target does not have attaches nothing"
        );
        assert_eq!(
            link_node(
                &link_of(NODE_ID, true),
                target,
                [bone],
                |e| (e == bone).then_some(NODE_ID),
                no_name,
                |_| String::new()
            ),
            Some(bone),
            "the crust hook of the id is the node"
        );
        assert_eq!(
            link_node(
                &link_of(NODE_ID, false),
                target,
                [bone],
                no_hook,
                |e, n| e == bone && n.eq_ignore_ascii_case("prop01"),
                |_| "Prop01".into()
            ),
            Some(bone),
            "the bone the row names is the node, in any case"
        );
        assert_eq!(
            link_node(&link_of(DEFAULT_NODE, false), target, [bone], no_hook, no_name, |_| {
                "Prop01".into()
            }),
            Some(target),
            "NodeID -1 is the target's default node"
        );
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): a row whose `AttachNode` cell is empty leaves the node's name empty
    /// (0x007D3D83..0x007D3DAA), and an empty name takes the target's default node (virtual +0x68, 0x007D3DF3); the row
    /// asked for is the link's NodeID.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_an_empty_attach_node_is_the_default_node() {
        let target = 1u32;
        let bone = 2u32;
        let mut asked = None;
        assert_eq!(
            link_node(
                &link_of(NODE_ID, false),
                target,
                [bone],
                |_| None,
                |_, _: &str| true,
                |row| {
                    asked = Some(row);
                    String::new()
                }
            ),
            Some(target)
        );
        assert_eq!(asked, Some(NODE_ID), "the row read is the link's NodeID");
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): NodeID -1 reads no table (0x007D3D29) and is the target's default node,
    /// even for a crust link.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_node_minus_one_is_the_default_node() {
        let target = 1u32;
        let bone = 2u32;
        for crust in [false, true] {
            assert_eq!(
                link_node(
                    &link_of(DEFAULT_NODE, crust),
                    target,
                    [bone],
                    |_| Some(DEFAULT_NODE),
                    |_, _: &str| true,
                    |_| panic!("no row is read for NodeID -1")
                ),
                Some(target)
            );
        }
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): without IsTargetCrust the node is the target's node named by the row's
    /// `AttachNode` (0x007D3D83..0x007D3DAA, found by name at 0x007D3DFE), not a crust hook of the same id.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_a_row_names_the_node() {
        let (target, hooked, bone) = (1u32, 2u32, 3u32);
        assert_eq!(
            link_node(
                &link_of(NODE_ID, false),
                target,
                [hooked, bone],
                |e| (e == hooked).then_some(NODE_ID),
                |e, n: &str| e == bone && n == "Prop01",
                |row| if row == NODE_ID { "Prop01".into() } else { String::new() }
            ),
            Some(bone)
        );
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): with IsTargetCrust the node is the target's crust hook of the id
    /// (`CrustHookMap::FindSlot`, 0x007D3D35..0x007D3D7C), and no table row is read.
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_a_crust_link_takes_the_hook_of_its_id() {
        let (target, other, hooked) = (1u32, 2u32, 3u32);
        assert_eq!(
            link_node(
                &link_of(NODE_ID, true),
                target,
                [other, hooked],
                |e| Some(if e == hooked { NODE_ID } else { NODE_ID + 1 }),
                |_, _: &str| true,
                |_| panic!("a crust link reads no row")
            ),
            Some(hooked)
        );
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0): a target with no node of the name or the hook gives no node, and nothing is
    /// attached or detached (0x007D3E0E).
    #[test]
    fn action_link_to_actor_update_0x007d3cf0_a_target_without_the_node_gives_none() {
        let (target, bone) = (1u32, 2u32);
        for crust in [false, true] {
            assert_eq!(
                link_node(
                    &link_of(NODE_ID, crust),
                    target,
                    [bone],
                    |_| None,
                    |_, _: &str| false,
                    |_| "Prop01".into()
                ),
                None
            );
        }
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the dependency on the same node of the same target is kept (0x0054D950), and
    /// the model's emitters keep their motion frames (0x0054DA2C skips `UpdateMotionFrames`).
    #[test]
    fn attach_to_object_node_0x0054d860_keeps_the_dependency_on_the_same_node() {
        let model = 1u32;
        let node = 2u32;
        let parent = 3u32;
        let mut active = HashMap::new();
        assert_eq!(
            attach_to_object_node(&mut active, model, node, Some(parent), None).0,
            Attachment::Made
        );
        let (kept, _) = attach_to_object_node(&mut active, model, node, Some(node), None);
        assert_eq!(kept, Attachment::Kept);
        assert!(!kept.resets_motion_frames());
        assert_eq!(
            active.get(&model),
            Some(&(Some(parent), node)),
            "the parent it had before the link stays the one Unlink puts back"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): a dependency on another node of the target is detached and deleted
    /// (0x0054D928..0x0054D94C) and a new one made on the node asked for, whose emitters' motion frames are reset (0x0054DA2C).
    #[test]
    fn attach_to_object_node_0x0054d860_moves_the_model_to_another_node() {
        let model = 1u32;
        let first = 2u32;
        let second = 3u32;
        let parent = 4u32;
        let mut active = HashMap::new();
        attach_to_object_node(&mut active, model, first, Some(parent), None);
        let (moved, _) = attach_to_object_node(&mut active, model, second, Some(first), None);
        assert_eq!(moved, Attachment::Moved);
        assert!(moved.resets_motion_frames());
        assert_eq!(
            active.get(&model),
            Some(&(Some(parent), second)),
            "one dependency, on the new node; the old one is gone"
        );
        assert_eq!(active.len(), 1);
    }

    /// `Object::AttachToObjectNode` (0x0054D860) with no dependency: a new one is made (0x0054D973..0x0054D9CB) and the attach
    /// succeeds (0x0054DAA4: true), its emitters' motion frames reset (`UpdateMotionFrames(1)`, 0x0054DA2C).
    #[test]
    fn attach_to_object_node_0x0054d860_makes_a_dependency_where_there_is_none() {
        let model = 1u32;
        let node = 2u32;
        let mut active = HashMap::new();
        let (made, _) = attach_to_object_node(&mut active, model, node, None, None);
        assert_eq!(made, Attachment::Made);
        assert!(made.resets_motion_frames());
        assert_eq!(active.get(&model), Some(&(None, node)));
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the offset translation and rotation given (`SetOffsetTranslation` 0x00542EA0,
    /// `SetOffsetRotation` 0x00542ED0) are written to the dependency, new or kept (0x0054D9CD..0x0054DA18): the model's place on
    /// its node.
    #[test]
    fn attach_to_object_node_0x0054d860_places_the_model_by_its_offset() {
        let model = 1u32;
        let node = 2u32;
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let other = (Vec3::new(-4.0, 0.5, 2.0), Quat::from_rotation_x(1.25));
        let mut active = HashMap::new();
        assert_eq!(
            attach_to_object_node(&mut active, model, node, None, Some(offset)),
            (Attachment::Made, Some(offset)),
            "a new dependency takes the offset given"
        );
        assert_eq!(
            attach_to_object_node(&mut active, model, node, None, Some(other)),
            (Attachment::Kept, Some(other)),
            "a kept dependency takes the offset given, in place of the one it had"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): given no offset (0x0054D9D3 and 0x0054D9F4 skip the setters), a new dependency
    /// has its constructor's (0x00542DD0: no translation, no turn), the model on its node, whether it is the first or one
    /// moved to another node of the target, and whatever offset the dropped one had.
    #[test]
    fn attach_to_object_node_0x0054d860_a_new_attachment_given_no_offset_sits_on_its_node() {
        let model = 1u32;
        let first = 2u32;
        let second = 3u32;
        let on_the_node = Some((Vec3::ZERO, Quat::IDENTITY));
        let mut active = HashMap::new();
        assert_eq!(
            attach_to_object_node(&mut active, model, first, None, None),
            (Attachment::Made, on_the_node)
        );
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        attach_to_object_node(&mut active, model, first, None, Some(offset));
        assert_eq!(
            attach_to_object_node(&mut active, model, second, Some(first), None),
            (Attachment::Moved, on_the_node),
            "the dependency moved to another node is new: the old one's offset went with it"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): a kept dependency (0x0054D950) given no offset keeps the one it had: the
    /// setters are skipped on null (0x0054D9D3, 0x0054D9F4), so nothing is written to the model's place on its node.
    #[test]
    fn attach_to_object_node_0x0054d860_a_kept_attachment_given_no_offset_keeps_its_offset() {
        let model = 1u32;
        let node = 2u32;
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let mut active = HashMap::new();
        attach_to_object_node(&mut active, model, node, None, Some(offset));
        assert_eq!(
            attach_to_object_node(&mut active, model, node, Some(node), None),
            (Attachment::Kept, None),
            "no offset is written: the one it had stays"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the emitters' motion frames are reset (`UpdateMotionFrames(1)`,
    /// 0x0054DA33..0x0054DA86) after a first attachment and after one moved to another node, and not after a kept one (the
    /// flag set at 0x0054D958, tested at 0x0054DA2C), with or without an offset.
    #[test]
    fn attach_to_object_node_0x0054d860_resets_motion_frames_only_for_a_new_attachment() {
        let model = 1u32;
        let first = 2u32;
        let second = 3u32;
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let mut active = HashMap::new();
        let mut resets = |node, offset| {
            attach_to_object_node(&mut active, model, node, None, offset)
                .0
                .resets_motion_frames()
        };
        assert!(resets(first, None), "the first attachment");
        assert!(!resets(first, None), "the same node: kept");
        assert!(!resets(first, Some(offset)), "the same node with an offset: kept");
        assert!(resets(second, Some(offset)), "another node: new");
        assert!(!resets(second, None), "kept again");
    }

    /// `ActionLinkToActor::Unlink` (0x007D1150): a link no longer updated (reset, or past its length) has its model detached
    /// from the target's node (slot 0xF8 at 0x007D11D2): its dependency is gone.
    #[test]
    fn action_link_to_actor_unlink_0x007d1150_detaches_the_model_from_its_node() {
        let model = 1u32;
        let node = 2u32;
        let mut active = HashMap::new();
        attach_to_object_node(&mut active, model, node, None, None);
        assert_eq!(action_link_to_actor_unlink(&mut active, |_| false), vec![(model, None)]);
        assert!(active.is_empty(), "no dependency is left on the node");
    }

    /// `ActionLinkToActor::Unlink` (0x007D1150): the detached model goes back under the parent it had before the link was made,
    /// not the node it hung on, even after the link moved it to another node of the target.
    #[test]
    fn action_link_to_actor_unlink_0x007d1150_puts_the_model_back_under_its_parent() {
        let model = 1u32;
        let first = 2u32;
        let second = 3u32;
        let parent = 4u32;
        let mut active = HashMap::new();
        attach_to_object_node(&mut active, model, first, Some(parent), None);
        attach_to_object_node(&mut active, model, second, Some(first), None);
        assert_eq!(
            action_link_to_actor_unlink(&mut active, |_| false),
            vec![(model, Some(parent))]
        );
    }

    /// `ActionLinkToActor::Unlink` (0x007D1150): a model that was never linked has no node to detach from (the test at
    /// 0x007D11C4 skips slot 0xF8), so nothing is answered and the links held are left as they are.
    #[test]
    fn action_link_to_actor_unlink_0x007d1150_leaves_a_model_never_linked() {
        let mut active: HashMap<u32, (Option<u32>, u32)> = HashMap::new();
        assert!(action_link_to_actor_unlink(&mut active, |_| false).is_empty());
        let linked = 1u32;
        let node = 2u32;
        attach_to_object_node(&mut active, linked, node, None, None);
        assert!(action_link_to_actor_unlink(&mut active, |e| e == linked).is_empty());
        assert_eq!(active.get(&linked), Some(&(None, node)));
    }

    /// `ActionLinkToActor::Unlink` (0x007D1150) is each action's own: Reset (0x007D35F0) of one link detaches only its
    /// model, and another actor's link, still updated, stays on its node.
    #[test]
    fn action_link_to_actor_unlink_0x007d1150_detaches_only_the_link_reset() {
        let (done, live) = (1u32, 2u32);
        let (node, other_node, parent) = (3u32, 4u32, 5u32);
        let mut active = HashMap::new();
        attach_to_object_node(&mut active, done, node, Some(parent), None);
        attach_to_object_node(&mut active, live, other_node, None, None);
        assert_eq!(
            action_link_to_actor_unlink(&mut active, |e| e == live),
            vec![(done, Some(parent))]
        );
        assert_eq!(active.len(), 1);
        assert_eq!(active.get(&live), Some(&(None, other_node)));
    }

    /// `ActionLinkToActor::Update` (0x007D3CF0) and Unlink (0x007D1150): a link inside its length is updated and stays
    /// attached, kept across updates (no motion-frame reset); at its length (0x007D4015) it is no longer updated and Unlink
    /// detaches it.
    #[test]
    fn action_link_to_actor_unlink_0x007d1150_runs_only_once_the_link_is_no_longer_updated() {
        let model = 1u32;
        let node = 2u32;
        let parent = 3u32;
        let (start, stop) = (1.0, 3.0);
        let mut active = HashMap::new();
        let mut detached = Vec::new();
        for t_local in [0.0, 1.0, 1.9, 2.0] {
            let live = crate::conversation::cutscene::actions::link_attached(start, stop, t_local);
            if live {
                let now = active.get(&model).map(|&(_, at)| at).or(Some(parent));
                attach_to_object_node(&mut active, model, node, now, None);
            }
            detached.extend(action_link_to_actor_unlink(&mut active, |_| live));
            assert_eq!(active.contains_key(&model), live, "at {t_local}");
        }
        assert_eq!(
            detached,
            vec![(model, Some(parent))],
            "detached once, at the link's length"
        );
    }
}
