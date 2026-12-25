//! The shader families the host's materials draw a pass's pixel shader with, and the draw groups' order (moved from the
//! app's render/material.rs, #392).

/// The game draws in the groups of `dadefaultsub.sub.xml` (packages/core/data/subqueuefiles.erf; core's
/// SubmissionProgram, DAOLib #293; dev/EFFECTS.md, "The draw order"), in the order the file lists them: among them the
/// sky dome (`SkyDome`, the clouds' draw among it), the water (`WaterPlanes`: "render water planes before everything
/// else transparent"), and `TransparentGeometry`, the emitters and the transparent class sorted farthest first. Paragon
/// sorts its one transparent phase by the eye's distance from each mesh's origin plus the material's bias (the sort
/// key, `Transparent3d`'s distance, which paragon's render/draw_order.rs puts in place of Bevy's view depth, #430), so
/// a material is given a bias of its group's distance in groups from `TransparentGeometry`, `GROUP_STEP` a group, past
/// any depth a level has: a water plane's middle can lie behind the camera (the Fade's, 1000 m square, put it after the
/// anvil's fire and over the flames, #212). `group` is the group the program puts the material in, the one that claims
/// it (`paragon_assets::Materials::draw_group`; a `keep copy` class draws it in an earlier group too) among `groups`
/// (`paragon_assets::Materials::draw_groups`); 0 where it is in none or the program has no `TransparentGeometry`.
pub fn order_bias(groups: &[String], group: Option<usize>) -> f32 {
    let Some(transparent) = groups.iter().position(|g| g == "TransparentGeometry") else {
        return 0.0;
    };
    group.map_or(0.0, |g| (g as f32 - transparent as f32) * GROUP_STEP)
}

/// The bias a group takes, per group from `TransparentGeometry` (see [`order_bias`]).
pub const GROUP_STEP: f32 = 1.0e5;

/// The pixel shader whose family draws a given one: an SM2_ shader whose listing does the same arithmetic as its
/// shader model 3 twin (the constants and the instruction kinds compared, 2026-11-03; SM2 spells a `lrp`, an `abs` or a
/// `mov` where SM3 has another form) is drawn by the twin's family. INFERRED (#169) for the water pair's specular
/// guard, where SM3 has one `cmp` more than SM2, and for the vertex shaders' sameness, which is not compared.
pub fn family_shader(pixel_shader: &str) -> &str {
    const TWINS: &[&str] = &[
        "black.psh",
        "vista3.psh",
        "sky.psh",
        "clouds.psh",
        "water0.psh",
        "water0nospec.psh",
        "waterflowing0.psh",
        "lava0.psh",
        "vfxchunky0.psh",
        "vfxchunkydd.psh",
        "reticle.psh",
        "reticletint.psh",
        "vfx0_addv.psh",
        "vfx0_addv_alt.psh",
        "vfx0_alt.psh",
        "vfx0_atm.psh",
        "vfx0_dba.psh",
        "vfx0_volumetexture.psh",
        "vfx0_vt_addv.psh",
    ];
    match pixel_shader.strip_prefix("sm2_") {
        Some(rest) if TWINS.contains(&rest) => rest,
        _ => pixel_shader,
    }
}

/// `DaoCharacterParams::variant`'s x for HairAlpha.mat's hair cards (Hair0.psh).
pub const HAIR_VARIANT: u8 = 3;

/// `DaoCharacterParams::variant`'s x for Eye.mat's eyeball (Eye0.psh) and its lashes (Eyelash0.psh).
pub const EYE_VARIANT: u8 = 6;

pub const EYELASH_VARIANT: u8 = 7;

/// `DaoCharacterParams::variant`'s x for HairAlpha.mat's LOD2 and LOD3 semantics (Hair2.vsh with Hair2.psh,
/// Character.sta: opaque), a head's lower hair (model_lod.rs).
pub const HAIR2_VARIANT: u8 = 8;

/// `DaoCharacterParams::variant`'s x for Cloth.mat's Cloth1.psh with Cloth1.vsh (DAOElgaraShaders out-asm
/// cloth1.vsh.fxo and cloth1.psh.fxo, fxc /dumpbin, read 2026-10-24), on a level's banners, flags and tent cloth: Ch1
/// (variant 5)'s four tints with the vertex's normal in place of the normal map (as Ch2), a heraldry map (smpHeraldry,
/// s6) under the colour. DAMshOpqe2S.sta and, for the Blend semantic, DAMshNorm2S.sta: both cull nothing.
pub const CLOTH_VARIANT: u8 = 9;

/// `DaoCharacterParams::variant`'s x for the `multnt` shaders (Ch1MulTnt.psh and its Ch2, Alph and Em twins; listing of
/// ch1multnt.psh from the install's shaders.erf, read against ch1notnt.psh and ch1.psh): Ch1ArmTnt's skin and tinted
/// colours multiplied on the texture, `decal x skin x (1 + (tinted - 1) x (w.r + w.g + w.b))`, and Ch1's four-channel
/// tinted highlight.
const MULTNT_VARIANT: u8 = 10;

/// Which of the game's character shaders draws a pixel shader (in lower case): 0 Ch1ArmTnt, 1 Ch1NoTnt, 5 Ch1
/// (LerpedTint: helmets, weapons), 10 Ch1MulTnt. Each comes also as its Ch1Alph twin, which differs only in taking the
/// decal's alpha times the opacity as its alpha (Ch1AlphArmTnt.psh against Ch1ArmTnt.psh), and as its Em twin, which
/// adds the emissive mask as light (`character_emissive`); the four tints with `em`, `alph`, and both
/// (`ch1alphemmultnt.psh`) are the install's. Each Ch2 shader is its Ch1 one's (`character_ch2`).
pub fn character_variant(pixel_shader: &str) -> Option<u8> {
    match pixel_shader {
        // Weapon1 (Weapon.mat) is Ch1 with a heraldry texture under the albedo (lerped to it by its alpha, the
        // highlight by the same) and an emissive mask added to the lit colour (weapon1.psh.asm lines 188-196):
        // the emissive mask by `character_emissive`, the heraldry in the noise slot (`dao_character.wesl`).
        "weapon1.psh" => return Some(5),
        "cloth1.psh" => return Some(CLOTH_VARIANT),
        _ => {}
    }
    let name = pixel_shader.strip_suffix(".psh")?;
    let rest = name.strip_prefix("ch1").or_else(|| name.strip_prefix("ch2"))?;
    let rest = rest.strip_prefix("alph").unwrap_or(rest);
    let rest = rest.strip_prefix("em").unwrap_or(rest);
    match rest {
        "armtnt" => Some(0),
        "notnt" => Some(1),
        "" => Some(5),
        "multnt" => Some(MULTNT_VARIANT),
        _ => None,
    }
}

/// Whether a character pixel shader reads the emissive mask (smpEmissiveMask, s4) and adds it to the lit colour as
/// light: the `em` variants of Ch1, Ch2 and Weapon1 (DAOElgaraShaders' survey of Character.mat: `D * albedo +
/// emissive`, then the highlights).
pub fn character_emissive(pixel_shader: &str) -> bool {
    ["ch1em", "ch2em", "ch1alphem", "ch2alphem"]
        .iter()
        .any(|prefix| pixel_shader.starts_with(prefix))
        || pixel_shader == "weapon1.psh"
}

/// Whether a character pixel shader writes the decal's alpha times the opacity (a Ch1Alph or Ch2Alph one), where the
/// others write the opacity alone; whether it is blended is its state's.
pub fn writes_decal_alpha(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch1alph") || pixel_shader.starts_with("ch2alph")
}

/// Character passes whose color can come from an authored metallic-roughness bake.
/// Alpha variants still sample coverage from the original diffuse atlas.
pub fn character_supports_pbr(pixel_shader: &str) -> bool {
    matches!(character_variant(pixel_shader), Some(0 | 1 | 5 | CLOTH_VARIANT))
}

/// Whether a character pixel shader is of the Ch2 family, which Char2.vsh feeds (Character.mat's L2 and L3 semantics, a
/// part's lower models: model_lod.rs). Each is its Ch1 twin with the normal map's lines taken out and the vertex's
/// normal, normalised, in their place (DAOElgaraShaders build/scratch/materials/listings: ch2armtnt.psh.asm against
/// ch1armtnt.psh.asm, and every other pair of the sixteen, differ in nothing else once the registers are set aside;
/// read 2026-10-23).
pub fn character_ch2(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch2")
}

/// Which of the game's static shaders a `DaoStatic` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticVariant {
    /// Static1.psh: opaque.
    Opaque = 0,
    /// Static1_Alpha.psh: blended by the diffuse texture's alpha.
    Alpha = 1,
    /// Static1_Punch.psh: cut out where the diffuse texture's alpha is under 0.3.
    Punch = 2,
    /// Black.psh.
    Black = 3,
    /// Prop1.psh: no lightmap; the room probe's irradiance and an emissive mask.
    Prop = 4,
    /// PropAlpha1.psh: Prop1 blended by the diffuse texture's alpha.
    PropAlpha = 5,
    /// Prop1_Punch.psh: Prop1 cut out where the diffuse texture's alpha times the opacity is under 0.3.
    PropPunch = 6,
    /// Static1_Relief.psh: Static1 with the uv walked through a height map (smpReliefMap) first.
    Relief = 7,
    /// Static3.psh: the far level meshes' vertex-lit shader (static.mat's LOD3): lightmap, the
    /// lamps and sun worked out at the vertices, no normal map or highlight.
    Static3 = 8,
    /// Static3_Alpha.psh: Static3 with the diffuse texture's alpha times the opacity as its alpha (static.mat's
    /// LOD3Punch).
    Static3Alpha = 9,
}

/// Which of the game's lighting models a static shader is, `DaoStaticParams::variant`'s z: the shader model and detail
/// level it belongs to (Static.mat's Default semantic picks Static1.psh at detail 2 and 3, Static1_Fast.psh at 1 and
/// SM2_Static3.psh at 0, through `SelectTechnique` 0x005073C0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticModel {
    /// The shader model 3 listings at detail 2 and 3.
    Full = 0,
    /// Static1_Fast.psh (detail 1): Static1.psh with the points' and the dynamic light's highlights left out and the
    /// shadow's maps read once.
    Fast = 1,
    /// The SM2_ shaders (detail 0): half-lambert diffuse from the first lamp and the sun, no normal map, no shadow.
    Sm2 = 2,
}

/// A static pixel shader of the game's: its [`StaticVariant`] and [`StaticModel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticShader {
    pub variant: StaticVariant,
    pub model: StaticModel,
}

impl StaticShader {
    /// The shader a pixel shader of the game's is, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        let (name, model) = match pixel_shader.strip_prefix("sm2_") {
            Some(rest) => (rest, StaticModel::Sm2),
            None if pixel_shader == "static1_fast.psh" => ("static1.psh", StaticModel::Fast),
            None => (pixel_shader, StaticModel::Full),
        };
        let variant = match name {
            "static3_alpha.psh" => StaticVariant::Static3Alpha,
            // SM2_Static1_Relief.psh's listing is SM2_Static1.psh's to the instruction (the walk is SM3's alone).
            other => StaticVariant::of(other)?,
        };
        Some(Self { variant, model })
    }

    /// Static passes that sample the diffuse, normal and specular atlases in the shared pixel lighting path.
    pub fn supports_pbr(self) -> bool {
        self.model != StaticModel::Sm2
            && matches!(
                self.variant,
                StaticVariant::Opaque
                    | StaticVariant::Alpha
                    | StaticVariant::Punch
                    | StaticVariant::Prop
                    | StaticVariant::PropAlpha
                    | StaticVariant::PropPunch
                    | StaticVariant::Relief
            )
    }

    /// Whether an authored height map can give the surface parallax. The surfaces with alpha keep the walk's texture
    /// slot for their replacement color, and their coverage must not slide.
    pub fn supports_height(self) -> bool {
        self.supports_pbr()
            && matches!(
                self.variant,
                StaticVariant::Opaque | StaticVariant::Prop | StaticVariant::Relief
            )
    }

    /// Whether a PBR mask can preserve the authored lighting. For alpha variants, the mask describes
    /// the native diffuse, which supplies both color and coverage.
    pub fn supports_pbr_mask(self, uses_native_diffuse: bool) -> bool {
        self.supports_pbr()
            && (matches!(
                self.variant,
                StaticVariant::Opaque | StaticVariant::Prop | StaticVariant::Relief
            ) || (uses_native_diffuse && self.variant.writes_decal_alpha()))
    }
}

impl StaticVariant {
    /// Whether the shader uses a probe instead of a lightmap and samples an emissive texture.
    pub fn is_prop(self) -> bool {
        matches!(self, Self::Prop | Self::PropAlpha | Self::PropPunch)
    }

    /// Whether the shader uses the diffuse texture's alpha for its output coverage.
    pub fn writes_decal_alpha(self) -> bool {
        matches!(
            self,
            Self::Alpha | Self::Punch | Self::PropAlpha | Self::PropPunch | Self::Static3Alpha
        )
    }

    /// The variant drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "static1.psh" => Some(Self::Opaque),
            "static1_alpha.psh" => Some(Self::Alpha),
            "static1_punch.psh" => Some(Self::Punch),
            "black.psh" => Some(Self::Black),
            "prop1.psh" => Some(Self::Prop),
            "propalpha1.psh" => Some(Self::PropAlpha),
            "prop1_punch.psh" => Some(Self::PropPunch),
            "static1_relief.psh" => Some(Self::Relief),
            "static3.psh" => Some(Self::Static3),
            _ => None,
        }
    }
}

/// Which of the game's terrain pixel shaders a `DaoTerrain` is, `DaoTerrainParams::model`'s x.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainModel {
    /// Terrain1.psh with Terrain2.vsh (detail 2 and 3).
    Terrain1 = 0,
    /// Terrain3.psh with Terrain3.vsh (LowLod, and HighLod at detail 1).
    Terrain3 = 1,
    /// SM2_Terrain3.psh with SM2_Terrain3.vsh (every semantic at detail 0).
    Sm2Terrain3 = 2,
}

impl TerrainModel {
    /// The model drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "terrain1.psh" => Some(Self::Terrain1),
            "terrain3.psh" => Some(Self::Terrain3),
            "sm2_terrain3.psh" => Some(Self::Sm2Terrain3),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups() -> Vec<String> {
        ["SkyDome", "WaterPlanes", "TransparentGeometry", "Overlay"]
            .map(String::from)
            .to_vec()
    }

    /// A group sorts by its distance in groups from TransparentGeometry, before it or after; a material no group takes
    /// takes no bias.
    #[test]
    fn an_earlier_group_is_biased_by_its_distance_from_the_transparent_geometry() {
        let groups = groups();
        assert_eq!(order_bias(&groups, Some(0)), -200_000.0);
        assert_eq!(order_bias(&groups, Some(1)), -100_000.0);
        assert_eq!(order_bias(&groups, Some(2)), 0.0);
        assert_eq!(order_bias(&groups, Some(3)), 100_000.0);
        assert_eq!(order_bias(&groups, None), 0.0);
        assert_eq!(order_bias(&[], Some(0)), 0.0);
    }

    /// The install's character pixel shaders by family: every Ch1 and Ch2 name with its tint, `alph` and `em` parts.
    #[test]
    fn the_character_shaders_are_told_apart() {
        for (name, variant, emissive, alpha) in [
            ("ch1armtnt.psh", 0, false, false),
            ("ch2alphemarmtnt.psh", 0, true, true),
            ("ch1notnt.psh", 1, false, false),
            ("ch1alphemnotnt.psh", 1, true, true),
            ("ch1.psh", 5, false, false),
            ("ch1em.psh", 5, true, false),
            ("ch2alphem.psh", 5, true, true),
            ("ch1multnt.psh", 10, false, false),
            ("ch1alphmultnt.psh", 10, false, true),
            ("ch2emmultnt.psh", 10, true, false),
            ("ch1alphemmultnt.psh", 10, true, true),
        ] {
            assert_eq!(character_variant(name), Some(variant), "{name}");
            assert_eq!(character_emissive(name), emissive, "{name}");
            assert_eq!(writes_decal_alpha(name), alpha, "{name}");
        }
        assert_eq!(character_variant("ch1multnt_vl.psh"), None);
        assert_eq!(character_variant("eye0.psh"), None);
    }

    #[test]
    fn authored_bakes_only_replace_compatible_pixel_lighting_passes() {
        for shader in [
            "ch2notnt.psh",
            "ch1emarmtnt.psh",
            "ch1alpharmtnt.psh",
            "weapon1.psh",
            "cloth1.psh",
        ] {
            assert!(character_supports_pbr(shader), "{shader}");
        }
        for shader in ["ch1alphmultnt.psh", "ch1multnt.psh", "hair0.psh"] {
            assert!(!character_supports_pbr(shader), "{shader}");
        }
    }

    #[test]
    fn static_pbr_masks_preserve_native_coverage_and_relief() {
        for (shader, replacement, native) in [
            ("static1.psh", true, true),
            ("prop1.psh", true, true),
            ("static1_alpha.psh", false, true),
            ("static1_punch.psh", false, true),
            ("propalpha1.psh", false, true),
            ("prop1_punch.psh", false, true),
            ("static1_relief.psh", true, true),
            ("sm2_prop1_punch.psh", false, false),
            ("static3_alpha.psh", false, false),
        ] {
            let shader = StaticShader::of(shader).unwrap();
            assert_eq!(shader.supports_pbr_mask(false), replacement);
            assert_eq!(shader.supports_pbr_mask(true), native);
            assert_eq!(shader.supports_height(), replacement);
        }
    }

    #[test]
    fn static_pbr_supports_pixel_lighting_with_original_decal_coverage() {
        for (name, pbr, coverage) in [
            ("static1.psh", true, false),
            ("static1_fast.psh", true, false),
            ("static1_alpha.psh", true, true),
            ("static1_punch.psh", true, true),
            ("prop1.psh", true, false),
            ("propalpha1.psh", true, true),
            ("prop1_punch.psh", true, true),
            ("static1_relief.psh", true, false),
            ("sm2_static1_alpha.psh", false, true),
            ("sm2_prop1_punch.psh", false, true),
            ("sm2_static1_relief.psh", false, false),
            ("static3.psh", false, false),
            ("static3_alpha.psh", false, true),
            ("black.psh", false, false),
        ] {
            let shader = StaticShader::of(name).unwrap();
            assert_eq!(shader.supports_pbr(), pbr, "{name}");
            assert_eq!(shader.variant.writes_decal_alpha(), coverage, "{name}");
        }
    }

    #[test]
    fn family_shader_normalizes_sm2_vfx_chunky_dd_twin() {
        assert_eq!(family_shader("sm2_vfxchunkydd.psh"), "vfxchunkydd.psh");
        assert_eq!(family_shader("vfxchunkydd.psh"), "vfxchunkydd.psh");
    }
}
