//! Compiled frame effect program representation, target instantiation, and host loader trait.

use super::parameters::Runtime;
use crate::frame_target::{self, Created, SharedTargets};
use std::sync::Arc;

/// A surface a step draws to or copies.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    BackBuffer,
    Target(Arc<str>),
}

/// A texture a draw reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Texture {
    None,
    Target(Arc<str>),
    SaturateMask,
    EffectMask,
    Curve,
}

/// Where a parameter takes its value from when its filter runs (the assignment parser 0x00460590).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Literal(f32),
    Float(usize),
    Vector(usize),
    Runtime(Runtime),
    TargetSize(Arc<str>, bool),
}

/// A filter's `run`: a semantic drawn over the full-screen quad (FBIRunSemantic 0x0045D890).
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub semantic: usize,
    pub into: Surface,
    pub inputs: [Texture; 2],
    pub values: Vec<Source>,
}

/// A step of an effect's `EndFrame` stage.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Copy { source: Surface, destination: Surface },
    Draw(Draw),
}

/// A render target an effect names, sized by its attributes: a shared one is shared by name between effects
/// (0x00458E50), any other is each instance's own (FBRenderTargetResource::Create 0x00461C00).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetSize {
    pub name: Arc<str>,
    pub width: String,
    pub height: String,
    /// `shared="true"`, either word in any case (flag 0x10, ParseAttribute 0x00461640).
    pub shared: bool,
    /// Whether the target makes a texture of its own: it gives a `format`, or a `depth` other than `backbuffer` (flags
    /// 1 and 2, ParseAttribute 0x00461640, tested by Create 0x00461C00 at 0x00461C5E).
    pub own_texture: bool,
}

/// A load's own copy of a program read. The engine reads the file anew at each load (LoadEffectFile 0x0045F1D0 makes a
/// builder each time, 0x0045F28C), so FBRenderTargetResource::Create 0x00461C00 runs for each load's own resources: a
/// shared target is the one registered under its name at the file's reading (adopted at 0x00461C54), and an unshared
/// one, never registered (0x00461DC6), makes a texture of its own (0x00461D03), which only that load's instance draws
/// into and reads. The copy has each unshared target renamed to its own texture's name throughout.
pub fn loaded(mut program: Arc<Program>, shared_targets: &mut SharedTargets) -> Arc<Program> {
    let mut renamed: Vec<(Arc<str>, Arc<str>)> = Vec::new();
    for target in program.targets.iter().filter(|t| !t.shared) {
        let created = shared_targets.fb_render_target_resource_create(&frame_target::RenderTarget {
            name: &target.name,
            shared: target.shared,
            own_texture: target.own_texture,
        });
        if let Created::Made(texture) = created {
            let texture: Arc<str> = texture.into();
            if let Some(entry) = renamed.iter_mut().find(|(from, _)| *from == target.name) {
                entry.1 = texture;
            } else {
                renamed.push((Arc::clone(&target.name), texture));
            }
        }
    }
    if renamed.is_empty() {
        return program;
    }
    let own = Arc::make_mut(&mut program);
    let rename = |name: &mut Arc<str>| {
        if let Some((_, to)) = renamed.iter().find(|(from, _)| from == name) {
            *name = Arc::clone(to);
        }
    };
    let surface = |s: &mut Surface| {
        if let Surface::Target(name) = s {
            rename(name);
        }
    };
    for target in &mut own.targets {
        rename(&mut target.name);
    }
    for step in &mut own.steps {
        match step {
            Step::Copy { source, destination } => {
                surface(source);
                surface(destination);
            }
            Step::Draw(draw) => {
                surface(&mut draw.into);
                for input in &mut draw.inputs {
                    if let Texture::Target(name) = input {
                        rename(name);
                    }
                }
                for value in &mut draw.values {
                    if let Source::TargetSize(name, _) = value {
                        rename(name);
                    }
                }
            }
        }
    }
    program
}

/// A float parameter (`FBFloat32Resource`) and the value its file gives it.
#[derive(Clone, Debug)]
pub struct FloatResource {
    pub name: String,
    pub value: f32,
}

/// An effect's file made ready: what one instance of it is made from.
#[derive(Clone, Debug, Default)]
pub struct Program {
    /// The effect's name (`FrameBufferEffect` +0x08), which a list's `Find` 0x00456CA0 matches without regard to case.
    pub id: String,
    /// The list's sort key (+0x80), an unsigned word: the sort compares it unsigned (`ja` at 0x00456930 and
    /// 0x0045695C), so a file's negative layer sorts after every other.
    pub layer: u32,
    /// The lowest detail level at which the effect runs (+0x84, compared signed by `Run` 0x004600B0).
    pub min_lod: i32,
    /// The effect runs with the frame effects option off too (+0x88, `SendEvent` 0x00456C10).
    pub available: bool,
    pub floats: Vec<FloatResource>,
    pub vectors: Vec<(String, [f32; 4])>,
    /// The engine values (`FBEclipseResource`, kind 5) by their names: whether `Time` is the effect's time decides
    /// whether a cut's action or the colour fade holds it ([`Program::holds_time`]).
    pub runtimes: Vec<(String, Runtime)>,
    /// The effects its file names in `<requires>`, in the file's order.
    pub requires: Vec<String>,
    pub targets: Vec<TargetSize>,
    pub steps: Vec<Step>,
}

impl Program {
    /// Whether an owner that holds `Time` holds this effect's time. A cut's action and the colour fade find `Time` and
    /// mark it held only when it is an engine value (kind 5: 0x007DC038 in the action's constructor 0x007DBB60,
    /// 0x0064C77E in `ScreenFade::CreateEffects` 0x0064C630); held, a frame no longer moves it and the owner writes it.
    /// Paragon keeps one effect time an instance, so it is held where `Time` is that effect time.
    pub fn holds_time(&self) -> bool {
        self.runtimes
            .iter()
            .any(|(name, runtime)| name == "Time" && *runtime == Runtime::EffectTime)
    }
}

/// What reads an effect's file for the lists.
pub trait EffectFiles {
    /// `LoadEffectFile` (0x0045F1D0): the file `<name>.ffx.xml` read and made a program, its targets put through
    /// FBRenderTargetResource::Create 0x00461C00 as they are read (`shared_targets`); none where the game has no such
    /// file or it cannot be read. Asked once for a name: the lists keep what it answers.
    fn load_effect_file(&mut self, name: &str, shared_targets: &mut SharedTargets) -> Option<Arc<Program>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Create 0x00461C00 gives each unshared texture its own name, used by all references in that load.
    #[test]
    fn each_load_uses_its_own_texture_for_copies_draws_and_dimensions() {
        let mut shared_targets = SharedTargets::default();
        let refused = Arc::new(Program {
            targets: vec![TargetSize {
                name: Arc::from("Temp"),
                width: "256".to_owned(),
                height: "256".to_owned(),
                shared: false,
                own_texture: false,
            }],
            ..Program::default()
        });
        let kept = loaded(refused, &mut shared_targets);
        assert_eq!(kept.targets[0].name.as_ref(), "Temp");

        let own_target = Arc::new(Program {
            targets: vec![TargetSize {
                name: Arc::from("Blur"),
                width: "256".to_owned(),
                height: "256".to_owned(),
                shared: false,
                own_texture: true,
            }],
            steps: vec![
                Step::Copy {
                    source: Surface::BackBuffer,
                    destination: Surface::Target(Arc::from("Blur")),
                },
                Step::Draw(Draw {
                    semantic: 1,
                    into: Surface::BackBuffer,
                    inputs: [Texture::Target(Arc::from("Blur")), Texture::None],
                    values: vec![Source::TargetSize(Arc::from("Blur"), true)],
                }),
            ],
            ..Program::default()
        });
        let instance = loaded(Arc::clone(&own_target), &mut shared_targets);
        let second = loaded(own_target, &mut shared_targets);
        assert_eq!(second.targets[0].name.as_ref(), "Blur_FBE1");
        let renamed = &instance.targets[0].name;
        assert_eq!(renamed.as_ref(), "Blur_FBE0");
        assert_eq!(
            instance.steps[0],
            Step::Copy {
                source: Surface::BackBuffer,
                destination: Surface::Target(Arc::clone(renamed)),
            }
        );
        assert_eq!(
            instance.steps[1],
            Step::Draw(Draw {
                semantic: 1,
                into: Surface::BackBuffer,
                inputs: [Texture::Target(Arc::clone(renamed)), Texture::None],
                values: vec![Source::TargetSize(Arc::clone(renamed), true)],
            })
        );
    }
}
