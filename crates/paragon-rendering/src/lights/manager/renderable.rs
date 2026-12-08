//! Renderable classification (`ChooseLightsOf` 0x004654E0): which renderables take lights and whether each is lit as a
//! figure or as a level renderable (prop or not).

/// A renderable's kind that takes lights, what its slot 0x1C answers (`ChooseLightsOf` 0x004654E0): a mesh node.
pub const RENDERABLE_MESH: u32 = 1;
/// A cloth node's kind (`ObjectNodeCloth::GetKind` 0x00564940).
pub const RENDERABLE_CLOTH: u32 = 10;
/// The third kind lit as a mesh is (`CMP EAX, 0x8` at 0x004654FE).
pub const RENDERABLE_KIND_8: u32 = 8;
/// The renderable's flag (+0x24) of a mesh whose material class is `character`
/// (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050): it is lit as a figure.
pub const LIT_AS_FIGURE: u32 = 0x4000;
/// The owner object's flag (slot 0xA4) a mesh whose material class is `prop` gives it: its level renderables are lit as
/// props, with an ambient light and the subset's say over the sun.
pub const OWNER_PROP: u32 = crate::scene_object::KEEPS_SPHERE;

/// Which of the manager's two choices lights a renderable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightsChoice {
    /// [`super::LightManager::choose_for_level`], a prop's or not.
    Level { prop: bool },
    /// [`super::LightManager::choose_for_figure`].
    Figure,
}

/// `ChooseLightsOf` (0x004654E0): the choice that lights a visible renderable of that kind (slot 0x1C), flags (+0x24)
/// and owner's flags (slot 0xA4); a renderable of another kind takes no lights.
pub fn choice_for(kind: u32, flags: u32, owner_flags: u32) -> Option<LightsChoice> {
    if !matches!(kind, RENDERABLE_MESH | RENDERABLE_CLOTH | RENDERABLE_KIND_8) {
        return None;
    }
    if flags & LIT_AS_FIGURE != 0 {
        return Some(LightsChoice::Figure);
    }
    Some(LightsChoice::Level {
        prop: owner_flags & OWNER_PROP != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ChooseLightsOf` (0x004654E0): a mesh, a cloth and kind 8 take lights; the flag 0x4000 lights it as a figure,
    /// else as the level's, a prop where its owner has the flag 0x10000; any other kind takes none.
    #[test]
    fn a_renderable_is_lit_by_its_kind_and_flags() {
        let cases = [
            (
                "a mesh",
                RENDERABLE_MESH,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            (
                "a cloth",
                RENDERABLE_CLOTH,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            (
                "kind 8",
                RENDERABLE_KIND_8,
                0,
                0,
                Some(LightsChoice::Level { prop: false }),
            ),
            ("another kind", 2, LIT_AS_FIGURE, OWNER_PROP, None),
            (
                "a figure's mesh",
                RENDERABLE_MESH,
                LIT_AS_FIGURE,
                OWNER_PROP,
                Some(LightsChoice::Figure),
            ),
            (
                "a prop's mesh",
                RENDERABLE_MESH,
                0,
                OWNER_PROP,
                Some(LightsChoice::Level { prop: true }),
            ),
        ];
        for (case, kind, flags, owner, choice) in cases {
            assert_eq!(choice_for(kind, flags, owner), choice, "{case}");
        }
    }
}
