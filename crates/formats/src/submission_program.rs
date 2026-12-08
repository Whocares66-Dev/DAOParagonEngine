//! The renderer's draw-order program (`.sub.xml`, e.g. `dadefaultsub` in `packages/core/data/subqueuefiles.erf`) and
//! the engine's rule for which of its groups takes a renderable: a list of groups in the file's order, each group a
//! list of classes and a list of exclusions, each class a set of includes (affinity directives) and how to draw what
//! they take.
//!
//! Sources: DAOLib's reading (`src/dao/core/SubmissionProgram.h`, `SubmissionProgram.cpp`), and the GOG executable
//! (`SQProgramBuilderXML2`, `0x00472800` to `0x00474000`; `Renderer::SubmissionGroup::Classify`, `0x0046EF40`).

mod affinity;
mod operation;
mod parser;

pub use affinity::{
    CATEGORY_COUNT, CATEGORY_NAMES, Directive, DirectiveKind, Node, attribute, attribute_bit, category_mask,
    category_names, matches,
};
pub use operation::{Gate, Operation, OperationType, OperationWhen, RenderMode, trigger_event};
pub use parser::{read, read_str};

/// A submission class inside a [`Group`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Class {
    /// `in <name>` or `select <name>`; empty for the group's first, unnamed class.
    pub name: String,
    /// Directives of the same mergeable kind are merged by ORing their masks.
    pub includes: Vec<Directive>,
    /// `keep copy`: a node it takes goes on to the next class and group.
    pub keep_copy: bool,
    /// `forcedraw`.
    pub force_draw: bool,
    pub mode: RenderMode,
    /// `render pass <n>`'s `n`.
    pub pass: i32,
    pub gate: Gate,
    pub operations: Vec<Operation>,
}

impl Class {
    /// Returns the operations that run at a given time, in order.
    pub fn operations_at(&self, when: OperationWhen) -> Vec<&Operation> {
        self.operations.iter().filter(|op| op.when == when).collect()
    }

    /// Returns whether any include was given.
    pub fn has_includes(&self) -> bool {
        !self.includes.is_empty()
    }

    /// Returns whether the class takes the node: it has a material and any include matches (`0x00470920`).
    pub fn accepts(&self, node: &Node) -> bool {
        node.has_material && self.includes.iter().any(|d| matches(d, node))
    }
}

/// Where a node went: the group and class indices into the program's and the group's lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Placement {
    pub group: usize,
    pub cls: usize,
}

/// A submission group of a [`Program`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The element's `id`; empty where it has none.
    pub id: String,
    /// In the file's order.
    pub classes: Vec<Class>,
    /// `exclude` and `except`, whatever class they came after, merged by kind.
    pub exclusions: Vec<Directive>,
}

impl Group {
    /// Returns whether any class in this group has an include.
    pub fn has_includes(&self) -> bool {
        self.classes.iter().any(Class::has_includes)
    }

    /// Offers a node to the group (`0x0046EF40`): refused whole if any exclusion matches; else each class in order
    /// takes it if it accepts, and a class that does not keep a copy ends the search. Appends the classes that took it
    /// to `into` as `Placement { group: group_index, cls }`.
    ///
    /// Returns `true` if the group claimed the node (some class took it and the last to take it kept no copy).
    pub fn classify(&self, node: &Node, group_index: usize, into: &mut Vec<Placement>) -> bool {
        if self.exclusions.iter().any(|d| matches(d, node)) {
            return false;
        }
        for (i, class) in self.classes.iter().enumerate() {
            if class.accepts(node) {
                into.push(Placement {
                    group: group_index,
                    cls: i,
                });
                if !class.keep_copy {
                    return true;
                }
            }
        }
        false
    }
}

/// A whole submission program: its groups in the file's order, which is the order they are drawn in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    /// The `SubmissionInstruction`'s `id`.
    pub id: String,
    pub groups: Vec<Group>,
}

impl Program {
    /// Offers a node to each group in order until one claims it (`0x0046CB64`). Returns every class it was put in,
    /// in order.
    pub fn classify(&self, node: &Node) -> Vec<Placement> {
        let mut placed = Vec::new();
        for (i, group) in self.groups.iter().enumerate() {
            if group.classify(node, i, &mut placed) {
                break;
            }
        }
        placed
    }
}

/// A program as the engine ends up with it: the file's, or [`fallback`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub program: Program,
    /// `true` when the file was missing or bad and `program` is [`fallback`].
    pub fell_back: bool,
}

/// The program the engine draws with when the file is missing or bad (`0x0046CE65` to `0x0046CE89`): one group of one
/// class that includes everything and draws by the plain mode.
pub fn fallback() -> Program {
    Program {
        id: String::new(),
        groups: vec![Group {
            id: String::new(),
            classes: vec![Class {
                includes: vec![Directive::default()],
                ..Class::default()
            }],
            exclusions: Vec::new(),
        }],
    }
}

/// Reads the program a camera would load from the file's bytes, or returns [`fallback`] where missing or invalid.
pub fn read_or_fallback(bytes: Option<&[u8]>) -> Loaded {
    if let Some(data) = bytes
        && let Some(program) = read(data)
    {
        return Loaded {
            program,
            fell_back: false,
        };
    }
    Loaded {
        program: fallback(),
        fell_back: true,
    }
}

#[cfg(test)]
mod tests;
