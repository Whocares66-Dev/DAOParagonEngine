use crate::Materials;

fn materials() -> Option<Materials> {
    let game = crate::game_install();
    game.join("bin_ship")
        .exists()
        .then(|| Materials::open(&game).expect("materials.erf"))
}

/// MaterialManager::LoadMaterial (0x004F8150) appends ".xml" and GetMaterial (0x004F8370)
/// looks up names without regard to case and falls back to Default_Missing.mat.
/// Expect the first passes in the shipped materials.erf, including on repeated lookups.
#[test]
fn material_names_select_their_shipped_pass_or_the_missing_material() {
    let Some(materials) = materials() else { return };
    let fallback = (
        "DefaultVertexShader.vsh",
        "DefaultPixelShader.psh",
        "DefaultState.sta",
        "Opaque,Debug",
    );
    let statics = ("Static1.vsh", "Static1.psh", "DAMshOpqe1S.sta", "Opaque,Static1");
    let water = ("Water0.vsh", "Water0.psh", "Water.sta", "Transparent, Water");
    let clouds = ("Clouds.vsh", "Clouds.psh", "Clouds.sta", "sky");
    let distortion = ("Prop1.vsh", "PropAlpha1.psh", "DAMshNorm1S.sta", "Distortion_Diffuse");
    for (name, expected) in [
        ("Static.mat", statics),
        ("STATIC.MAT", statics),
        ("static.mat", statics),
        ("Static.mat.xml", fallback),
        ("Water.mat", water),
        ("Clouds.mat", clouds),
        ("DistortionMaskDiffuse.mat", distortion),
        ("aaaaaaaaaaaaaaaaaaaaaaaaa.mat", fallback), // 33 characters with .xml
        ("Default_Missing.mat", fallback),
        ("DEFAULT_MISSING.MAT", fallback),
        ("default_missing.mat", fallback),
        ("NoSuchMaterial.mat", fallback),
        ("NOSUCHMATERIAL.MAT", fallback),
        ("NoSuchMaterial.mat", fallback),
        ("NOSUCHMATERIAL.MAT", fallback),
        ("Static.mat", statics),
    ] {
        let pass = materials.pass(name, "").expect(name);
        assert_eq!(
            (
                pass.vertex_shader.as_str(),
                pass.pixel_shader.as_str(),
                pass.state.as_str(),
                pass.render_class.as_str()
            ),
            expected,
            "{name}"
        );
    }
}

/// Material::FindSemanticByName (0x00503140) matches a whole name without case.
/// On a miss the caller uses the default (0x00507BB2). These are Water.mat.xml's SM3 passes.
#[test]
fn water_semantics_match_whole_names_in_any_case() {
    let Some(materials) = materials() else { return };
    for (semantic, pixel) in [
        ("NoSpec", "Water0NoSpec.psh"),
        ("noSPEC", "Water0NoSpec.psh"),
        ("NOSPEC", "Water0NoSpec.psh"),
        ("", "Water0.psh"),
        ("NoSuchSemantic", "Water0.psh"),
        ("NoSpe", "Water0.psh"),
        ("NoSpecX", "Water0.psh"),
        ("Default", "Water0.psh"),
    ] {
        let pass = materials.pass("Water.mat", semantic).expect("Water.mat");
        assert_eq!(
            (
                pass.vertex_shader.as_str(),
                pass.pixel_shader.as_str(),
                pass.state.as_str(),
                pass.render_class.as_str()
            ),
            ("Water0.vsh", pixel, "Water.sta", "Transparent, Water"),
            "{semantic:?}"
        );
    }
}

/// An archive of version 2.0 (DAOLib's Erf.cpp): "ERF V2.0" as UTF-16, the count, twelve bytes unread, then an
/// entry of 72 bytes a file (the name as 32 UTF-16 units, where its bytes start, how many) and the files' bytes.
fn erf(files: &[(&str, &str)]) -> Vec<u8> {
    let mut bytes: Vec<u8> = "ERF V2.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.extend((files.len() as u32).to_le_bytes());
    bytes.extend([0u8; 12]);
    let mut at = (32 + 72 * files.len()) as u32;
    for (name, text) in files {
        let mut units: Vec<u16> = name.encode_utf16().collect();
        assert!(units.len() <= 32, "{name} does not fit an entry");
        units.resize(32, 0);
        bytes.extend(units.into_iter().flat_map(u16::to_le_bytes));
        bytes.extend(at.to_le_bytes());
        bytes.extend((text.len() as u32).to_le_bytes());
        at += text.len() as u32;
    }
    for (_, text) in files {
        bytes.extend(text.as_bytes());
    }
    bytes
}

/// MaterialStateManager::Load (0x004FC720) appends .xml, substitutes DefaultState.sta
/// for rejected names only, and returns no state for a missing or unparseable file.
#[test]
fn state_names_distinguish_invalid_names_from_missing_or_broken_files() {
    let game = std::env::temp_dir().join(format!("paragon-state-load-{}", std::process::id()));
    let data = game.join("packages/core/data");
    std::fs::create_dir_all(&data).unwrap();
    let state = |alpha_ref| {
        format!(r#"<MaterialState Name="made"><DeviceState State="DS_ALPHAREF" Value="{alpha_ref}"/></MaterialState>"#)
    };
    let states = erf(&[
        ("DefaultState.sta.xml", &state(7)),
        ("Mine.sta.xml", &state(21)),
        ("TwentyFourCharactersLong.sta.xml", &state(21)),
        ("My State.sta.xml", &state(21)),
        ("My!State.sta.xml", &state(22)),
        ("My_State-(2).sta.xml", &state(23)),
        ("Broken.sta.xml", "no state is written here"),
    ]);
    std::fs::write(data.join("materials.erf"), erf(&[])).unwrap();
    std::fs::write(data.join("states.erf"), states).unwrap();
    let materials = Materials::open(&game).expect("materials.erf");
    for (name, expected) in [
        ("Mine.sta", Some(21)),
        ("Mine.sta.xml", None),
        ("TwentyFourCharactersLong.sta", Some(21)), // exactly 32 with .xml
        ("TwentyFourCharactersLongX.sta", Some(7)),
        ("My State.sta", Some(7)),
        ("My!State.sta", Some(7)),
        ("My_State-(2).sta", Some(23)),
        ("Broken.sta", None),
        ("Absent.sta", None),
        ("DefaultState.sta", Some(7)),
        ("Not Mine.sta", Some(7)),
        ("Absent.sta", None),
        ("Not Mine.sta", Some(7)),
        ("Mine.sta", Some(21)),
    ] {
        // Device state 9 is DS_ALPHAREF.
        let alpha = materials.state(name).map(|s| s.device[9].expect("alpha reference"));
        assert_eq!(alpha, expected, "{name}");
    }
    drop(materials);
    let _ = std::fs::remove_dir_all(game);
}

mod select_technique_tests {
    //! `MaterialLogicBlock::SelectTechnique` (0x005073C0), the walk [`Materials::semantics`] and
    //! [`Materials::pass_loaded`] choose a semantic's technique by (core's `mat::Select`), on a shader model 3 device.
    //! Each test writes its own materials.erf under the temporary directory; none reads the install.
    use super::{Materials, erf};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Fixture: the definition each archive holds, and its one semantic.
    const DEFINITION: &str = "M.mat";
    const SEMANTIC: &str = "S";
    /// Fixture: the shader of a technique whose passes do not load (`ValidatePasses` 0x00506E40 false).
    const GONE: &str = "gone";
    /// Fixture: the shader of a technique whose passes load.
    const THERE: &str = "there";

    /// LoadMaterial (0x004F8150) validates the name even when the file exists.
    #[test]
    fn invalid_resource_names_use_the_default_despite_an_archive_entry() {
        let game = std::env::temp_dir().join(format!("paragon-bad-material-{}", std::process::id()));
        let data = game.join("packages/core/data");
        std::fs::create_dir_all(&data).unwrap();
        let material = |shader| {
            format!(
                r#"<Material Name="M"><Semantic Name="S">{}</Semantic></Material>"#,
                leaf_of("", "T", shader)
            )
        };
        let invalid = material("invalid");
        let files = erf(&[
            ("Default_Missing.mat.xml", &material("fallback")),
            ("Static mat.xml", &invalid),
            ("Static/.mat.xml", &invalid),
            ("Static!.mat.xml", &invalid),
        ]);
        std::fs::write(data.join("materials.erf"), files).unwrap();
        let materials = Materials::open(&game).expect("materials.erf");
        for name in ["Static mat", "Static/.mat", "Static!.mat"] {
            for _ in 0..2 {
                assert_eq!(
                    materials.pass(name, "").expect(name).pixel_shader,
                    "fallback.psh",
                    "{name}"
                );
            }
        }
        drop(materials);
        let _ = std::fs::remove_dir_all(game);
    }

    /// The technique the semantic of a definition whose tree is `logic` draws with at `detail`, and whether the
    /// semantic is valid; "" for no technique. A shader named [`GONE`] is not found, every other is.
    fn chosen(logic: &str, detail: i32) -> (String, bool) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let game: PathBuf = std::env::temp_dir().join(format!(
            "paragon_select_technique_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let data = game.join("packages").join("core").join("data");
        std::fs::create_dir_all(&data).expect("a temporary directory");
        let xml = format!(r#"<Material Name="M"><Semantic Name="{SEMANTIC}">{logic}</Semantic></Material>"#);
        std::fs::write(data.join("materials.erf"), erf(&[("m.mat.xml", &xml)])).expect("the archive written");
        let found = {
            let materials = Materials::open(&game).expect("the archive opened");
            materials.set_detail(detail);
            let exists = |resource: &str| !resource.starts_with(GONE);
            let semantics = materials
                .semantics(DEFINITION, Some(&exists))
                .unwrap_or_else(|e| panic!("{logic}: {e:?}"));
            assert_eq!(semantics.len(), 1, "{logic}");
            assert_eq!(semantics[0].name, SEMANTIC);
            (semantics[0].technique.clone(), semantics[0].valid)
        };
        let _ = std::fs::remove_dir_all(&game);
        found
    }

    /// A technique called `name` of one pass whose two shaders are `shader`'s.
    fn technique(name: &str, shader: &str) -> String {
        format!(
            r#"<Technique Name="{name}"><Pass Name="P" VertexShader="{shader}.vsh" PixelShader="{shader}.psh" State="a.sta"/></Technique>"#
        )
    }

    /// A block with the test `test` ("" for none) holding the technique `name`, whose passes load.
    fn leaf(test: &str, name: &str) -> String {
        leaf_of(test, name, THERE)
    }

    /// [`leaf`] with the technique's shaders named `shader`.
    fn leaf_of(test: &str, name: &str, shader: &str) -> String {
        let test = if test.is_empty() {
            String::new()
        } else {
            format!("<LogicTest {test}/>")
        };
        format!("<Logic>{test}{}</Logic>", technique(name, shader))
    }

    /// A block whose tests fail gives nothing and the blocks inside it are not walked (0x005073D0): a shader model 2
    /// block fails on the shader model 3 device above detail 0 (`TestsPass` 0x00507280), with the block inside that
    /// would have given a technique; at detail 0 the same tree gives it.
    #[test]
    fn select_technique_0x005073c0_a_block_whose_tests_fail_gives_nothing_with_its_blocks() {
        let tree = format!(r#"<Logic><LogicTest ShaderModel="2"/>{}</Logic>"#, leaf("", "inner"));
        assert_eq!(chosen(&tree, 3), (String::new(), false));
        assert_eq!(chosen(&tree, 0), ("inner".to_owned(), true));
    }

    /// A block's own technique requires its passes to load (0x005073E0), with or without a test.
    #[test]
    fn a_leaf_is_valid_only_if_its_passes_load() {
        for test in ["", r#"ShaderModel="3""#] {
            assert_eq!(chosen(&leaf(test, "own"), 3), ("own".to_owned(), true));
            assert_eq!(chosen(&leaf_of(test, "own", GONE), 3), (String::new(), false));
        }
    }

    /// A block with no technique gives the first technique the blocks inside it give, in the file's order; one whose
    /// tests fail and one whose passes do not load do not stop the ones after them (0x00507437 to 0x00507440).
    #[test]
    fn select_technique_0x005073c0_the_first_inner_block_that_gives_a_technique_is_taken() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
            leaf("", "first"),
            leaf("", "second"),
        );
        assert_eq!(chosen(&tree, 3), ("first".to_owned(), true));
    }

    /// The walk goes into a block inside a block (the call to itself at 0x00507432): the inner one's technique comes
    /// back through both, ahead of a later block of the root; an inner block none of whose own gives one hands on to
    /// the root's next.
    #[test]
    fn select_technique_0x005073c0_an_inner_blocks_inner_block_is_walked() {
        let tree = format!(
            r#"<Logic><Logic><LogicTest ShaderModel="3"/>{}{}</Logic>{}</Logic>"#,
            leaf_of("", "unloaded", GONE),
            leaf("", "deep"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("deep".to_owned(), true));
        let tree = format!(
            "<Logic><Logic>{}{}</Logic>{}</Logic>",
            leaf_of("", "unloaded", GONE),
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("later".to_owned(), true));
    }

    /// A block with no technique, none of whose inner blocks gives one, gives nothing (0x00507442 to 0x00507446), and
    /// the semantic it is the tree of is not valid.
    #[test]
    fn select_technique_0x005073c0_no_inner_block_giving_one_gives_nothing() {
        let tree = format!(
            "<Logic>{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
        );
        assert_eq!(chosen(&tree, 3), (String::new(), false));
    }

    /// The blocks are taken by `TestsPass` 0x00507280 at the graphics detail: of blocks for HIGH, MEDIUM, LOW and
    /// shader model 2 in that order, detail 3 takes the first, 2 the MEDIUM one (HIGH is admitted at 3 alone), 1 the
    /// LOW one, and 0, where every detail test and shader model 3 test fails, the shader model 2 one.
    #[test]
    fn select_technique_0x005073c0_the_detail_level_picks_the_first_block_it_admits() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="3" Detail="HIGH""#, "high"),
            leaf(r#"ShaderModel="3" Detail="MEDIUM""#, "medium"),
            leaf(r#"ShaderModel="3" Detail="LOW""#, "low"),
            leaf(r#"ShaderModel="2""#, "sm2"),
        );
        for (detail, wanted) in [(3, "high"), (2, "medium"), (1, "low"), (0, "sm2")] {
            assert_eq!(chosen(&tree, detail), (wanted.to_owned(), true), "detail {detail}");
        }
    }
}
