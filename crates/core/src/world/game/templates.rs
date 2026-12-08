/// A placeable's transition animation: its animation row, and what the placeable's own tree says of its clip for
/// `CCObject::IsAnimationLooping` (0x00695390, to `AnimBase::IsAnimationLooping` 0x00A5E940): none where the placeable
/// has no tree, `Some(None)` where the tree has no node for the clip, else the node's flag
/// ([`crate::animation::ClipNodeLoops`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceableTransition {
    pub animation: i32,
    pub tree_loops: crate::animation::ClipNodeLoops,
}

/// What an object takes of its template when it is made (`CreateObject`; an area's spawn reads
/// the same fields of a placed one): its tag, its EventScript, its VarTable, its state (Rank,
/// Combatant, race, ... as creature.rs keys them; GroupId, TeamId, Plot, Immortal and the name are
/// `CCObject::ReadFields`'s, read over [`super::Data::with_template_fields`]), its abilities (TalentList,
/// SpellList, SkillList), its perception range (ranges.gda's PrimaryRange at its PerceptionClass),
/// its appearance (apr_base's row, a creature's) and its conversation.
#[derive(Clone, Debug, Default)]
pub struct ObjectTemplate {
    pub tag: String,
    pub script: String,
    pub locals: crate::world::state::script_variables::Locals,
    pub state: Vec<(&'static str, i32)>,
    pub abilities: Vec<i32>,
    pub perception_range: Option<f32>,
    pub appearance: i32,
    /// Its DialogResRef; empty for none.
    pub dialog: String,
    /// A creature's SoundSet (`creature::load_sound_set`); empty for none.
    pub sound_set: String,
    /// A creature's HeadMorph (its `Appearance Data`'s, `CAppearance::ReadFromGff3` 0x00748AE0), as the file has it;
    /// empty for none.
    pub head_morph: String,
}
