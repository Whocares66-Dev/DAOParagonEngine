//! A frame effect's render targets as they are created: `Renderer::FBRenderTargetResource::Create` (0x00461C00), which the
//! effect file's builder calls at each target's end element (`FBEffectBuilderXML2::OnEndElement` 0x00469CC0, slot +4 at
//! 0x00469E1D), and the registry of shared targets by name it reads and writes (`s_sharedTargets`, the map at 0x00C1EA80).

use std::collections::HashSet;

/// 0x00AE7BC4: what `Create` puts between a target's name and its count in the name of the texture it makes (pushed at
/// 0x00461CA2).
pub const ANONYMOUS_SUFFIX: &str = "_FBE";

/// A target resource as `Create` reads it: its name (+0xC) and the flags at +0x4C its attributes set
/// (`FBRenderTargetResource::ParseAttribute` 0x00461640).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTarget<'a> {
    pub name: &'a str,
    /// Flag 0x10: `shared="true"`.
    pub shared: bool,
    /// Flags 1 or 2, the mask of 3 tested at 0x00461C5E: the target gives a `format`, or a `depth` other than
    /// `backbuffer` (which is flag 4, outside the mask).
    pub own_texture: bool,
}

/// What `Create` did with a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Created {
    /// Neither adopted nor made: `Create` returns false (0x00461C64) and the created byte +0x28 stays clear.
    Refused,
    /// A shared target whose name was registered: it is the registered target (`AdoptShared` 0x00461B30 at 0x00461C54).
    Adopted,
    /// A texture of its own, of this name (`CreateRenderTarget` 0x00847330 at 0x00461D03): the target's name,
    /// [`ANONYMOUS_SUFFIX`] and the count. A shared one is registered under the target's name and found by it.
    Made(String),
}

/// The shared targets registered by name (`s_sharedTargets` 0x00C1EA80) and the count of the textures `Create` made
/// (`Create::s_anonymousCount` 0x00C1EDAC).
#[derive(Clone, Debug, Default)]
pub struct SharedTargets {
    registered: HashSet<String>,
    anonymous_count: u32,
}

impl SharedTargets {
    /// `FBEclipseResource::IsRegistered` 0x00457150: whether a shared target of exactly this name was made.
    pub fn is_registered(&self, name: &str) -> bool {
        self.registered.contains(name)
    }

    /// `Renderer::FBRenderTargetResource::Create` 0x00461C00.
    ///
    /// A shared target (0x00461C34) whose name is registered (`IsRegistered` 0x00457150 at 0x00461C3C, the name matched
    /// exactly) adopts the registered target, whatever else it says. Any other is made only with a texture of its own to
    /// make (0x00461C5E) and is refused otherwise (0x00461C64). One made takes the count for its texture's name and
    /// raises it (0x00461C98 to 0x00461CB6), and a shared one is then registered under its name (`RegisterSharedTarget`
    /// 0x00458E50 at 0x00461DCD, behind the test at 0x00461DC2); an unshared one never is, so each is its own texture.
    ///
    /// Left to the caller, which holds the textures: the guard on a target already created (flag 8 at 0x00461C2E, set by
    /// `AdoptShared`; the builder calls `Create` once a resource), `ReleaseTexture` 0x0045DDB0 before the making
    /// (0x00461C7C; a new resource holds none), the size, format and depth flags given to `CreateRenderTarget`
    /// (0x00461CD9 to 0x00461D03), the driver surface and its viewport (0x00461D62 to 0x00461DBF), a target left not
    /// created because the device gave no surface (0x00461D6C), and the autoclear list (`AddClearedResource` 0x00457B30
    /// at 0x00461DE2, read only by `ClearTargets` 0x00456D20).
    pub fn fb_render_target_resource_create(&mut self, target: &RenderTarget) -> Created {
        if target.shared && self.is_registered(target.name) {
            return Created::Adopted;
        }
        if !target.own_texture {
            return Created::Refused;
        }
        let count = self.anonymous_count;
        self.anonymous_count = count.wrapping_add(1);
        if target.shared {
            self.registered.insert(target.name.to_owned());
        }
        Created::Made(format!("{}{ANONYMOUS_SUFFIX}{count}", target.name))
    }

    /// How many of a file's effects its builder keeps, given each effect's targets in the file's order, every target
    /// put through `Create` as it is read. A target refused leaves its created byte +0x28 clear, which
    /// `FBEffectBuilderXML2::OnEndElement` 0x00469CC0 tests at 0x00469E22 and answers with the error state (`PushState(10)`
    /// at 0x00469E2C); in that state it reads nothing more (0x00469CC7), so the refused target's effect and every effect
    /// after it are not there. The effects before it are, and every target made before the refused one stays made and
    /// registered.
    pub fn effects_created<'a, E, T>(&mut self, effects: E) -> usize
    where
        E: IntoIterator<Item = T>,
        T: IntoIterator<Item = RenderTarget<'a>>,
    {
        let mut kept = 0;
        for targets in effects {
            for target in targets {
                if self.fb_render_target_resource_create(&target) == Created::Refused {
                    return kept;
                }
            }
            kept += 1;
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str, shared: bool, own_texture: bool) -> RenderTarget<'_> {
        RenderTarget {
            name,
            shared,
            own_texture,
        }
    }

    /// The name of the texture `Create` makes for a target `name` at the count `count`.
    fn texture(name: &str, count: u32) -> Created {
        Created::Made(format!("{name}{ANONYMOUS_SUFFIX}{count}"))
    }

    /// Create 0x00461C00: a shared target (0x00461C34) whose name is registered (0x00461C3C) adopts the registered target
    /// (AdoptShared at 0x00461C54) and makes no texture, so the count is not raised. The lookup comes before the test at
    /// 0x00461C5E, so one with neither format nor depth is created too.
    #[test]
    fn create_0x00461c00_adopts_a_registered_shared_target() {
        let mut targets = SharedTargets::default();
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, true)),
            texture("S", 0)
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, true)),
            Created::Adopted
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, false)),
            Created::Adopted
        );
        // No texture was made by adopting: the next one made has the next count.
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, true)),
            texture("U", 1)
        );
    }

    /// Create 0x00461C00: a target adopting nothing is made only with a format or a depth of its own (the mask of 3 at
    /// 0x00461C5E); otherwise it is refused (0x00461C64) before anything is made, counted or registered.
    #[test]
    fn create_0x00461c00_refuses_a_target_with_nothing_to_make() {
        let mut targets = SharedTargets::default();
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, false)),
            Created::Refused
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, false)),
            Created::Refused
        );
        assert!(!targets.is_registered("S"));
        // Refused again: the refusal registered nothing to adopt.
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, false)),
            Created::Refused
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, true)),
            texture("U", 0)
        );
    }

    /// Create 0x00461C00: a shared target made is registered under its name (0x00461DC2, RegisterSharedTarget at
    /// 0x00461DCD), and a later shared one of that name adopts it.
    #[test]
    fn create_0x00461c00_registers_a_shared_target_made() {
        let mut targets = SharedTargets::default();
        assert!(!targets.is_registered("S"));
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, true)),
            texture("S", 0)
        );
        assert!(targets.is_registered("S"));
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, false)),
            Created::Adopted
        );
    }

    /// Create 0x00461C00: the registry is a map of names found exactly (IsRegistered 0x00457150 on 0x00C1EA80), so a
    /// shared target named in another case does not adopt, and once made is registered as its own.
    #[test]
    fn create_0x00461c00_matches_registered_names_exactly() {
        let mut targets = SharedTargets::default();
        targets.fb_render_target_resource_create(&target("Shared", true, true));
        assert_eq!(
            targets.fb_render_target_resource_create(&target("shared", true, false)),
            Created::Refused
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("shared", true, true)),
            texture("shared", 1)
        );
        assert!(targets.is_registered("Shared") && targets.is_registered("shared"));
    }

    /// Create 0x00461C00: an unshared target is not looked up (JZ at 0x00461C36), so a registered name does not let it
    /// adopt, and is not registered (JZ at 0x00461DC6), so a later shared target cannot adopt it.
    #[test]
    fn create_0x00461c00_neither_looks_up_nor_registers_an_unshared_target() {
        let mut targets = SharedTargets::default();
        targets.fb_render_target_resource_create(&target("S", true, true));
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", false, false)),
            Created::Refused
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", false, true)),
            texture("S", 1)
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, true)),
            texture("U", 2)
        );
        assert!(!targets.is_registered("U"));
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", true, false)),
            Created::Refused
        );
    }

    /// Create 0x00461C00: each texture made is named the target's name, "_FBE" (0x00AE7BC4) and the count 0x00C1EDAC,
    /// which every making raises (0x00461C98 to 0x00461CB6), a shared target's too: an unshared target created twice is
    /// two textures.
    #[test]
    fn create_0x00461c00_names_each_texture_made_by_the_count() {
        assert_eq!(ANONYMOUS_SUFFIX, "_FBE");
        let mut targets = SharedTargets::default();
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, true)),
            Created::Made("U_FBE0".to_owned())
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("S", true, true)),
            Created::Made("S_FBE1".to_owned())
        );
        assert_eq!(
            targets.fb_render_target_resource_create(&target("U", false, true)),
            Created::Made("U_FBE2".to_owned())
        );
    }

    /// Create 0x00461C00 returns the created byte (0x00461DEA), which OnEndElement 0x00469CC0 tests (0x00469E22): a
    /// target refused ends the file (state 10 at 0x00469E2C), so its effect and those after it are not kept and their
    /// targets never created; the effects before it are kept, and what was made before the refused target stays
    /// registered. With every target made or adopted every effect is kept.
    #[test]
    fn create_0x00461c00_a_target_refused_ends_the_file() {
        let mut targets = SharedTargets::default();
        let file = vec![
            vec![target("One", false, true)],
            vec![
                target("Early", true, true),
                target("Bad", false, false),
                target("Late", true, true),
            ],
            vec![target("After", true, true)],
        ];
        assert_eq!(targets.effects_created(file), 1);
        assert!(targets.is_registered("Early"));
        assert!(!targets.is_registered("Late"));
        assert!(!targets.is_registered("After"));

        let mut targets = SharedTargets::default();
        let file = vec![
            vec![target("S", true, true), target("U", false, true)],
            vec![],
            vec![target("S", true, false)],
        ];
        assert_eq!(targets.effects_created(file), 3);
    }
}
