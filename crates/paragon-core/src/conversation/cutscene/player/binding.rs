use crate::world::World;
use crate::world::state::object::ObjectType;

/// What a cut remembers of the party's members it has put on its stage: the player's counter (+0x17C, 0 at the start)
/// of the `HENCHMAN` actors bound, and the ids of the objects bound by a resolved tag (the vector at +0xFC).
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
    /// Its model made the null one (the actor's +0x28 given "tools_null", 0x007E32F8): unless its mapping tag binds it
    /// a creature, it is drawn as nothing, whatever model or template its file names.
    pub null_model: bool,
}

impl Paired {
    /// The object `Actor::Bind` (0x007E36B0) binds for the actor with no lookup of its mapping tag: the mapped creature
    /// (+0x1C0), else the bind record's placeable.
    pub fn object(&self) -> Option<u32> {
        self.creature.or(self.placeable)
    }
}

/// `CutscenePlayer::BindObjectIdToActorByTag` (0x007E3390), one of LoadCutscene's pairs (its loop at
/// 0x0066D493..0x0066D4EA, in the tags' order): the first actor whose own name (the actor's +0 string, the file's field
/// 2, not its mapping tag at +0x44; `FindActorByTag` 0x007D0510) is `tag`, exactly (`std::operator==` 0x004C0DE0, a
/// `wstring::compare`: with case), is given `object` by `BindObjectIdToActor` (0x007E3330) and `BindObjectToActor`
/// (0x007E30B0), in `paired`, one entry an actor:
/// - a creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140), a later pair's
///   creature in an earlier one's place;
/// - a placeable (slot 0x24) gives the actor its model and is the bind record's object;
/// - any other object, and the id -1 (the `JZ` at 0x007E3344 to 0x007E3379, `BindObjectToActor` with no object), make
///   the actor's model the null one (0x007E32F8) and map nothing: what an earlier pair mapped stays.
///
/// The answer is the exe's, which LoadCutscene drops: false for a tag no actor is named (the `JZ` at 0x007E339F) and
/// for an id that is no object (`GetGameObjectById` 0x005D5840 or its slot 0x18 null: the `JZ`s at 0x007E334E and
/// 0x007E335B), which change nothing; true for the rest.
///
/// Mapped here, before the player's state 1 binds, the actor is not resolved there: `Actor::Bind` 0x007E36B0 asks the
/// resolver only while its mapped object (+0x1C0) is -1 ([`bound_object`]), and the object goes into no list of bound
/// objects ([`Henchmen::bound`], which only that resolution fills at 0x007E385D).
///
/// Left: the bind record's put-back byte (+0x38, LoadCutscene's `PUSH 1` at 0x0066D4C1, stored at 0x007E328F), which
/// the release works out itself ([`crate::conversation::cutscene::cutscene_player::CutscenePlayer::puts_back`]); the
/// object's +0x23D cleared (0x007E310B), the renderer's; and the player's henchman actor
/// taken where the creature's tag is the cut's henchman tag (0x007E319B..0x007E31CF,
/// [`bind_object_to_actor_takes_henchman`]), which the host's bind asks for every object it binds.
pub fn bind_object_id_to_actor_by_tag(
    world: &mut World,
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
    bind_object_to_actor(world, object, actor)
}

/// `CutscenePlayer::BindObjectToActor` (0x007E30B0) given an object, on what it leaves on the actor (`actor`): resets
/// the object's fade to opaque (`CCObject::ResetFade` 0x006951D0 at 0x007E30E1), then maps a creature (the object's
/// slot 0x10) as its mapped object (`SetMappedObject` 0x007CD140 at 0x007E3196), a placeable (slot 0x24) as its
/// placeable, whose model it takes (+0x1BC, 0x007E31E4); any other kind makes its model the null one
/// (the `JZ` at 0x007E312D to 0x007E32F8) and binds nothing: no bind record, so `Actor::Bind` (0x007E36B0) calls no
/// `BindObject` for it (the record's test at 0x007E39DD). True but for an id that is no object. Its two callers:
/// LoadCutscene's pairs ([`bind_object_id_to_actor_by_tag`]) and `Actor::Bind` for the object its mapping tag resolved
/// ([`bound_object`], the CALL at 0x007E3847). The henchman actor a creature's bind may take is
/// [`bind_object_to_actor_takes_henchman`].
///
/// Left, of the bind record (the 0x4C bytes at the actor's +0x4F4, pushed on the player's +0xEC at 0x007E32EF):
/// - its put-back byte (+0x38, 0x007E328F), which the release works out itself
///   ([`crate::conversation::cutscene::cutscene_player::CutscenePlayer::puts_back`]);
/// - the object's place and facing (+0x120, +0x130: 0x007E323E..0x007E3282), which the host's bind keeps from the
///   object as it binds it, and the actor's own place and turn (+0x100, +0x110: 0x007E3292..0x007E32DF), which nothing
///   here reads;
/// - a placeable's model's entry names (`AppendEntryNames` 0x0054B600 at 0x007E3218) and the actor's model made the
///   placeable's (`SetModel` 0x007DE970 at 0x007E3229): the host draws the bound object's own entity;
/// - the object's +0x23D cleared (0x007E310B), the renderer's;
/// - the record's allocation failing (the `JZ` at 0x007E317D) and an actor id the player has not (the `JZ` at
///   0x007E30F6): no game state, both callers passing the id of an actor they hold (0x007E3330's from `FindActorByTag`,
///   `Actor::Bind`'s own).
pub fn bind_object_to_actor(world: &mut World, object: u32, actor: &mut Paired) -> bool {
    let Some(kind) = world.object(object).map(|found| found.kind) else {
        return false;
    };
    crate::world::objects::scene::reset_fade(world, object); // CALL 0x006951D0 at 0x007E30E1
    match kind {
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

/// `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3862..0x007E39B3), for an actor with no model (+0x154), no mapped
/// creature (+0x1C0) and no figure (+0x1E0) once its mapping tag is resolved: what it makes of its own. An actor that
/// names a model (`model`, the name at +0x28, its length at +0x3C tested at 0x007E3889) has that model made, whatever
/// template it names too; only one that names none has the figure of its creature template (`creature`, +0x1C4, its
/// length at +0x1D8 tested at 0x007E3902), its look cleared of the slots the actor does not keep (`ClearUnmaskedSlots`
/// 0x007CD1C0 at 0x007E3928, [`crate::animation::character::cut_keeps`]); one that names neither has nothing. A pair or
/// a resolved object that left the null model ([`Paired::null_model`]) has given the actor a name, so its template is
/// not looked at.
///
/// Left:
/// - a crust's model (+0x508 not -1, 0x007E38C0..0x007E38F7), made over its parent actor's model handle (the graphics'
///   slot 0x88) and not made where the player has no actor of that id (the `JZ` at 0x007E38CE): the host draws a crust
///   as the effects' own;
/// - the figure's weapon models of slots 3 and 4 (`EquipWeaponModel` 0x006A6940, the loop at 0x007E3980) and its
///   overlay tree (`AddOverlayTree` 0x007DDA00), the host's as it draws a template's creature;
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

/// The scale `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3B35..0x007E3B5F) gives the actor's model (`GetModelHandle`
/// 0x007D0640: a mapped creature's, its template's figure's, else its bare model; the model's slot 0xAC, its one scale
/// factor): the actor's CutsceneActorScale (+0x510, the file's field 5226, 1 where unwritten: 0x007E03E6), only where
/// it is not exactly 1 (`FLD1`, `FCOMP` and the `JNP` at 0x007E3B42); none leaves the model's scale as it is. Nothing
/// of `Bind` puts a mapped creature's scale back.
pub fn bind_model_scale(scale: f32) -> Option<f32> {
    (scale != 1.0).then_some(scale)
}

/// Whether `CutscenePlayer::BindObjectToActor` (0x007E30B0) makes the actor it binds the cut's henchman actor (+0x22C,
/// set at 0x007E31C9 before `ApplyHenchmanActions` 0x007DF120 is called at 0x007E31CF): only for a creature (the
/// object's slot 0x10, the branch at 0x007E3189; a placeable's at 0x007E31D6 never asks), only while the player has
/// none yet (+0x22C zero, 0x007E31A8) and the cut names a henchman tag (+0x224, the tag's length, 0x007E319B), and only
/// where the creature's tag (+0xB8) is that tag (+0x210) exactly (`std::operator==` 0x004C0DE0 at 0x007E31BE, a
/// `wstring::compare`: with case).
///
/// Left: the exe asks at each call, so LoadCutscene's pairs ask before the player's state 1 binds the rest; the host
/// asks for every object in its one bind pass, in the bind's order. The two differ only for a cut that binds two
/// creatures of the henchman tag, one by a pair and one by a mapping tag, the pair's actor later in the bind's order.
pub fn bind_object_to_actor_takes_henchman(
    henchman: Option<usize>,
    henchman_tag: &str,
    kind: ObjectType,
    tag: &str,
) -> bool {
    kind == ObjectType::Creature && henchman.is_none() && !henchman_tag.is_empty() && tag == henchman_tag
}

/// The object an actor's mapping tag binds where LoadCutscene mapped it none ([`bind_object_id_to_actor_by_tag`]): the
/// cut's owner for OWNER (`owner`'s `OWNER` entry, a line's cut's alone) and the party's leader for PLAYER (the
/// resolver's party +0x1E8, #297), else the active object of that tag in the hero's area nearest the hero (the
/// conversation's resolver 0x007F2D80, 0x006973B0: lib-agent-2); none, and the actor is a bare model of its own.
///
/// An actor named `HENCHMAN...` takes the next of the party's members, not the one its number says (`Actor::Bind`
/// 0x007E3751: the cut player's counter at +0x17C goes up first, and is the `index` `Conversation::ResolveObjectTag`
/// takes over the tag's digits; a member already bound by an actor of the cut is passed over, the next tried, until the
/// list's end answers none), and any other tag's object is bound once to a cut ([`Henchmen::bound`], the vector at
/// +0xFC).
pub fn bound_object(world: &World, tag: &str, owner: &[(String, u32)], taken: &mut Henchmen) -> Option<u32> {
    if tag.is_empty() {
        return None;
    }
    let found = if tag.starts_with("HENCHMAN") {
        // The do-while of 0x007E3760..0x007E37A7: the counter up, the tag resolved with it (0x007E377B), round again
        // for one already bound.
        let mut before = None;
        loop {
            taken.counter += 1;
            let found = resolve_tag(world, tag, owner, taken.counter);
            if !found.is_some_and(|member| taken.bound.contains(&member)) {
                break found;
            }
            // A party's member comes at one place alone, so the same answer twice is a tag the counter does not move
            // (one under ten units, found by nearness), where the exe goes round for ever: none.
            if before == found {
                break None;
            }
            before = found;
        }
    } else {
        // Any other tag: `ResolveTag` with no index (`PUSH 0` at 0x007E374E).
        resolve_tag(world, tag, owner, 0)
    };
    // Bound where the object is (`GetObjectById` answers it) and was not bound before; the id is then kept
    // (0x007E385D).
    let found = found.filter(|id| !taken.bound.contains(id) && world.get(*id).is_some());
    taken.bound.extend(found);
    found
}

/// `CutscenePlayer::ResolveTag` (0x007CD0A0): an actor's mapping tag through the conversation's resolver
/// (`Conversation::ResolveObjectTag` 0x007F2D80, [`crate::conversation::tags::resolve_object_tag_at`]) given the cut
/// player's owner (+0x244), inactive objects passed over (`PUSH 0` at 0x007CD0B5) and `index` (`PUSH EDX` at
/// 0x007CD0B4: the cut's `HENCHMAN` counter, 0 for any other tag). The owner is the conversation's owner for a line's
/// cut (`MakeLineCutscene` 0x007F0B07) and -1 for any other (the constructors 0x007E26E0 and 0x007E2A70); here it is
/// the cut's `OWNER` replacement, [`crate::scripting::value::OBJECT_INVALID`] (that -1) for a cut without one, so
/// `OWNER` in such a cut answers none, not an object tagged `OWNER`.
///
/// Left: the resolver's last argument, a byte of this function's own stack zeroed at 0x007CD0B9 for `FindNearestByTag`
/// to write and dropped at the return (EAX alone is answered, 0x007CD0C6; `Actor::Bind` 0x007E36B0 reads only the id).
pub fn resolve_tag(world: &World, tag: &str, replacements: &[(String, u32)], index: usize) -> Option<u32> {
    let owner = replacements
        .iter()
        .find(|(t, _)| t == "OWNER")
        .map_or(crate::scripting::value::OBJECT_INVALID, |(_, o)| *o);
    // The resolver's -1 is none; its `OWNER` branch hands back the owner it was given (0x007F2DC8), -1 with it.
    crate::conversation::tags::resolve_object_tag_at(world, tag, owner, false, index)
        .filter(|&id| id != crate::scripting::value::OBJECT_INVALID)
}
