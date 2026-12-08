//! Where a visual effect is put and how it stays with its owner (`VfxManager::FinishPlacement` 0x0079D9F0 and its
//! steps, `CCVisualEffect::LoadFromRow` 0x007EA550's tint): the scene it enters, how it is joined to its owner's model,
//! and its place at each update.
//!
//! In order, as a placement runs:
//! 1. The row is loaded: its tint is the caller's, else the row's `Tint` ([`tint`]); a crust row with no crust target
//!    fails (0x007EA853).
//! 2. The scene it enters ([`add_effect_to_scene`], 0x0079D410): its crust target's, else its owner object's, else the
//!    scene shown; none, and the effect is removed.
//! 3. Its join to its owner's model ([`attach_to_owner_model`], 0x0079D690): a crust row whose model has crust hooks is
//!    attached hook to hook at the owner's `GOB` node ([`attach_effect_object`], 0x00543BD0;
//!    [`has_same_node_counts`], 0x00562E50); any other stays a scene object of its own, its emitters bound to the
//!    owner's physics shapes. No owner model, and the effect is removed.
//! 4. Its place ([`follow_owner`], 0x0079D580): on an object, the owner's position and, unless the row's
//!    `FixedOrientation`, its orientation, at the placement and at each update after; in an area, the place it was
//!    made with.

use paragon_math::math::Vec3;

/// A colour byte's greatest value, which a tint's channels are shares of.
const BYTE_MOST: f32 = 255.0;

/// The row's `Tint` as `LoadFromRow` (0x007EA550) reads the text the row loader kept (0x007E9EF2): `String::WideToLong`
/// (0x004C0990, CALL 0x007EA5C8; [`paragon_math::parse::wcstoul`]), so decimal, `0x` hex or `0` octal as far as
/// its digits go, read as 0xAARRGGBB and made (R, G, B, A) / 255 (0x007EA5D5-0x007EA678); none for 0 (JZ at
/// 0x007EA5CF).
pub fn row_tint(text: &str) -> Option<[f32; 4]> {
    let value = paragon_math::parse::wcstoul(text);
    (value != 0).then(|| {
        let [a, r, g, b] = value.to_be_bytes();
        [r, g, b, a].map(|channel| f32::from(channel) / BYTE_MOST)
    })
}

/// The tint `LoadFromRow` (0x007EA550) gives the effect's model (`VfxObject::SetTint` 0x007E9C70): the caller's
/// (`CGameEffect::GetVisualParams` 0x0079F540) where it gives one, the row's `Tint` then never read (JNZ at
/// 0x007EA5B4); else the row's ([`row_tint`]); else none.
pub fn tint(params: Option<[f32; 4]>, row: &str) -> Option<[f32; 4]> {
    params.or_else(|| row_tint(row))
}

/// `VfxManager::AddEffectToScene` (0x0079D410): the scene an effect enters, or none, where its placement fails
/// (`FinishPlacement` then removes it, 0x0079DA2F).
///
/// `current` is the scene shown (the graphics' slot +0x24), the choice where nothing below replaces it. `crust_target`
/// is given where the effect has a crust target (0x0079D42B): the scene that target is in, taken whole, so a target in
/// no scene leaves the effect in none. `owner` is given where the effect has no crust target and its owner is a game
/// object drawn by a model (0x0079D451): that model's scene, taken whole as well (a creature's from its animated model,
/// `AnimBase::GetSceneInstance` 0x00A5CBA0; any other object's from its model's +0x62C). An effect with no owner, an
/// area as owner, or an owner with no model keeps the current scene.
pub fn add_effect_to_scene<S>(
    current: Option<S>,
    crust_target: Option<Option<S>>,
    owner: Option<Option<S>>,
) -> Option<S> {
    match (crust_target, owner) {
        (Some(scene), _) | (None, Some(scene)) => scene,
        (None, None) => current,
    }
}

/// How [`attach_to_owner_model`] joins an effect to the model it chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerAttach<M> {
    /// Hook to hook at the model's GOB node (its slot 0xDC, [`attach_effect_object`]), the effect marked crust-bound
    /// (+0x440 = 1): it moves with those hooks.
    Crust(M),
    /// Not attached: the model binds the effect's emitters to its physics shapes (`Object::BindEmittersToPhysics`
    /// 0x0054DD80, its slot 0xD4) and the effect is put at the model's place (`SetPlaceTeleport` 0x00547940); it stays
    /// a scene object of its own, which [`follow_owner`] keeps with its owner.
    Bound(M),
}

impl<M> OwnerAttach<M> {
    /// The effect's +0x440, by which `DuplicateAttachedEffects` (0x0079EF50) copies, `MoveAttachedEffects` (0x0079E580)
    /// moves and `ApplyRemoteMaterial` (0x0079ECA0) lays.
    pub fn crust_bound(&self) -> bool {
        matches!(self, Self::Crust(_))
    }
}

/// `VfxManager::AttachToOwnerModel` (0x0079D690): how an effect is joined to its owner's model, or none where it is not
/// and its placement fails (`FinishPlacement` removes it, 0x0079DA6E; the `xor al, al` at 0x0079D768).
///
/// `owner` is the owner's own model (slot 0x10C) where the owner is a game object the client finds, none where it is
/// not; `given` (the crust target's model) replaces it (0x0079D6C4); with neither there is no model. `has_object` is
/// whether the effect has its model (0x0079D6E8). A crust row (0x0079D6FB) whose effect model holds crust hooks (its
/// slot 0x80, the model's byte +0x270, 0x0079D70C) is attached at the model's GOB; any other is bound.
pub fn attach_to_owner_model<M>(
    owner: Option<Option<M>>,
    given: Option<M>,
    has_object: bool,
    crust_row: bool,
    crust_hooks: bool,
) -> Option<OwnerAttach<M>> {
    let own = owner?;
    let model = given.or(own)?;
    if !has_object {
        return None;
    }
    Some(if crust_row && crust_hooks {
        OwnerAttach::Crust(model)
    } else {
        OwnerAttach::Bound(model)
    })
}

/// The name of the owner's node an effect is attached at (the wide string at 0x00AF83B8).
pub const EFFECT_OBJECT_NODE: &str = "GOB";

/// `GraphicsStructures::Object::AttachEffectObject` (0x00543BD0): which of the owner's nodes a crust-bound effect sits
/// on. `names` are the owner's nodes depth first from its root, each before its children, as `FindNodeByName`
/// (0x005426A0, `ObjectNode::FindNodeByName` 0x0055E280) walks them: the first named [`EFFECT_OBJECT_NODE`] in any case
/// (0x0055E29F), its index answered; the effect sits on the node itself with no offset (0x00543C7D). None where no node
/// has the name: the effect is left attached to nothing (`AttachToObjectNode` 0x0054D860 refuses a null node,
/// 0x0054D898). Before the lookup the effect's crust hooks are paired with the owner's (`CrustHookMap::AttachObject`
/// 0x00562FE0), which the host does as it makes the effect's nodes; the pairing does not decide the attach.
pub fn attach_effect_object<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    names
        .into_iter()
        .position(|name| name.eq_ignore_ascii_case(EFFECT_OBJECT_NODE))
}

/// `CrustHookMap::HasSameNodeCounts` (0x00562E50): whether `CrustHookMap::AttachObject` (0x00562FE0) may pair an
/// effect's crust nodes with the owner's. `own` and `other` hold the hook id of each crust node of the effect and of
/// the owner, one entry a node (`CrustHookMap::AddNode` 0x00563450). Every id of `own` that the other also holds must
/// have as many nodes in each (0x00562F80); an id the other lacks is not compared (0x00562F52). A map with no id
/// answers true.
pub fn has_same_node_counts<T: PartialEq>(own: &[T], other: &[T]) -> bool {
    if own.is_empty() || other.is_empty() {
        return true;
    }
    for (i, id) in own.iter().enumerate() {
        if own[..i].contains(id) {
            continue;
        }
        let theirs = other.iter().filter(|o| *o == id).count();
        if theirs == 0 {
            continue;
        }
        let ours = 1 + own[i + 1..].iter().filter(|o| *o == id).count();
        if theirs != ours {
            return false;
        }
    }
    true
}

/// An object's place as the game holds it: its position (`CCObject` +0x120) and its orientation (+0x130), the direction
/// it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub position: Vec3,
    pub orientation: Vec3,
}

/// The orientation an effect has before anything turns it: `CCObject`'s constructor (0x00699670) faces it along +y.
pub const UNTURNED: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// `VfxManager::SyncEffectToOwner` (0x0079D580), at the placement (from `FinishPlacement`) and at each update that
/// serves the effect: an effect on an object takes its owner's position (for an item, the place of the model it is
/// drawn on) and, unless its row is `FixedOrientation` (the row's +0xF, 0x0079D5C7), its owner's orientation; a fixed
/// one keeps its own, which for an effect on an object is [`UNTURNED`] (no caller of `Place` on an object gives one,
/// 0x00697830). This is the only thing that keeps an effect that is not crust-bound with its owner: nothing of the
/// owner's scale or of its model's own turns reaches it.
pub fn follow_owner(effect: Place, owner: Place, fixed_orientation: bool) -> Place {
    Place {
        position: owner.position,
        orientation: if fixed_orientation {
            effect.orientation
        } else {
            owner.orientation
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x007EA5D5-0x007EA678 and 0x007EA5C8, case by case: the row's `Tint` text read by `String::WideToLong`
    /// (`wcstoul` of base 0: blanks skipped, decimal, `0x` hex or `0` octal as far as the digits go; a minus sign wraps
    /// and a value past 32 bits is the greatest), as 0xAARRGGBB over 255; 0 is none (JZ at 0x007EA5CF).
    #[test]
    fn the_rows_tint_is_its_text_read_as_argb() {
        let blue = Some([0.0, 0.0, 1.0, 0.0]);
        let cases: &[(&str, Option<[f32; 4]>)] = &[
            ("0x80FF0033", Some([1.0, 0.0, 0.2, 128.0 / 255.0])),
            ("0xFF000000", Some([0.0, 0.0, 0.0, 1.0])),
            ("0xFFCC0000", Some([0.8, 0.0, 0.0, 1.0])),
            ("255", blue),
            ("0xff", blue),
            ("0XFF", blue),
            ("0377", blue),
            (" \t255", blue),
            ("255 rest", blue),
            ("-1", Some([1.0; 4])),
            ("4294967296", Some([1.0; 4])),
            ("0", None),
            ("0x0", None),
            ("00", None),
            ("", None),
            ("  ", None),
            ("none", None),
        ];
        for &(text, tint) in cases {
            assert_eq!(row_tint(text), tint, "{text:?}");
        }
        // Heal (90091) 4283203583 = 0xFF4C7FFF, light blue.
        let heal = row_tint("4283203583").unwrap();
        assert_eq!(heal.map(|c| (c * BYTE_MOST).round()), [76.0, 127.0, 255.0, 255.0]);
    }

    /// 0x007EA5B4, 0x007EAA6E, 0x007EAA84: the caller's tint wins over the row's; without it the row's; with neither
    /// none.
    #[test]
    fn the_callers_tint_comes_before_the_rows() {
        let params = [0.5, 0.25, 1.0, 1.0];
        assert_eq!(tint(Some(params), "0xFFFF0000"), Some(params));
        assert_eq!(tint(Some(params), "0"), Some(params));
        assert_eq!(tint(None, "0xFFFF0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(tint(None, "0"), None);
        assert_eq!(tint(None, ""), None);
    }

    /// `AttachToOwnerModel` (0x0079D690), case by case: the join an effect gets from its owner's model, the crust
    /// target's model, whether it has a model, its row and its model's hooks.
    #[test]
    fn an_effect_is_joined_to_its_owners_model_or_removed() {
        type Case = (
            &'static str,
            Option<Option<u32>>,
            Option<u32>,
            bool,
            bool,
            bool,
            Option<OwnerAttach<u32>>,
        );
        let cases: &[Case] = &[
            ("no owner found", None, Some(2), true, true, true, None),
            ("an owner with no model", Some(None), None, true, false, false, None),
            (
                "an owner with no model, a target's given",
                Some(None),
                Some(2),
                true,
                true,
                true,
                Some(OwnerAttach::Crust(2)),
            ),
            ("no effect model", Some(Some(1)), None, false, false, false, None),
            (
                "a crust row with hooks",
                Some(Some(1)),
                None,
                true,
                true,
                true,
                Some(OwnerAttach::Crust(1)),
            ),
            (
                "a crust row without hooks",
                Some(Some(1)),
                None,
                true,
                true,
                false,
                Some(OwnerAttach::Bound(1)),
            ),
            (
                "any other row",
                Some(Some(1)),
                None,
                true,
                false,
                true,
                Some(OwnerAttach::Bound(1)),
            ),
        ];
        for &(case, owner, given, has_object, crust_row, hooks, attach) in cases {
            assert_eq!(
                attach_to_owner_model(owner, given, has_object, crust_row, hooks),
                attach,
                "{case}"
            );
        }
        assert!(OwnerAttach::Crust(1).crust_bound() && !OwnerAttach::Bound(1).crust_bound());
    }

    /// `AddEffectToScene` (0x0079D410): the crust target's scene, taken whole; else the owner model's, taken whole;
    /// else the scene shown.
    #[test]
    fn an_effect_enters_its_targets_or_owners_scene_else_the_one_shown() {
        assert_eq!(add_effect_to_scene(Some(7), Some(Some(3)), Some(Some(4))), Some(3));
        assert_eq!(add_effect_to_scene(Some(7), Some(None), Some(Some(4))), None);
        assert_eq!(add_effect_to_scene(Some(7), None, Some(Some(4))), Some(4));
        assert_eq!(add_effect_to_scene(Some(7), None, Some(None)), None);
        assert_eq!(add_effect_to_scene(Some(7), None::<Option<u32>>, None), Some(7));
    }

    /// `AttachEffectObject` (0x00543BD0): the first node named GOB in any case, depth first; none where none is.
    #[test]
    fn a_crust_bound_effect_sits_on_the_owners_first_gob_node() {
        assert_eq!(attach_effect_object(["root", "spine", "gob", "GOB"]), Some(2));
        assert_eq!(attach_effect_object(["root", "spine"]), None);
    }

    /// `HasSameNodeCounts` (0x00562E50), case by case.
    #[test]
    fn hooks_pair_only_where_every_shared_id_has_as_many_nodes() {
        let cases: &[(&str, &[u8], &[u8], bool)] = &[
            ("no id", &[], &[1, 1], true),
            ("the same counts", &[1, 1, 2], &[2, 1, 1], true),
            ("an id the other lacks is not compared", &[1, 3], &[1], true),
            ("the other's extra ids are not looked at", &[1], &[1, 4, 4], true),
            ("one id short", &[1], &[1, 1], false),
            ("one id over", &[1, 1], &[1], false),
        ];
        for &(case, own, other, pairs) in cases {
            assert_eq!(has_same_node_counts(own, other), pairs, "{case}");
        }
    }
}
