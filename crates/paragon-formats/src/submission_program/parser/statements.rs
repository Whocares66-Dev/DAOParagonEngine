use super::Builder;
use crate::frame_effect::{Event, event_named};
use crate::submission_program::{
    Directive, DirectiveKind, Gate, Operation, OperationType, OperationWhen, RenderMode, attribute_bit, category_mask,
};
use crate::tags;

fn to_int(text: &str) -> i32 {
    let b = text.as_bytes();
    let mut at = 0;
    while at < b.len() && tags::space(b[at]) {
        at += 1;
    }
    let mut negative = false;
    if at < b.len() && (b[at] == b'-' || b[at] == b'+') {
        negative = b[at] == b'-';
        at += 1;
    }
    let mut value: i32 = 0;
    while at < b.len() && b[at].is_ascii_digit() {
        value = value.wrapping_mul(10).wrapping_add(i32::from(b[at] - b'0'));
        at += 1;
    }
    if negative { value.wrapping_neg() } else { value }
}

fn partition_mask(partition: i32) -> u32 {
    if partition == -1 {
        0xFFFF_FFFF
    } else {
        1u32 << ((partition as u32) & 31)
    }
}

fn can_merge(kind: DirectiveKind) -> bool {
    matches!(
        kind,
        DirectiveKind::Always
            | DirectiveKind::Class
            | DirectiveKind::Attribute
            | DirectiveKind::NoShadowCast
            | DirectiveKind::ShadowCaster
    )
}

fn add_directive(list: &mut Vec<Directive>, directive: Directive) {
    if can_merge(directive.kind) {
        for present in list.iter_mut() {
            if present.kind == directive.kind {
                present.categories |= directive.categories;
                present.bits |= directive.bits;
                return;
            }
        }
    }
    list.push(directive);
}

struct Words<'a>(std::str::Split<'a, [char; 2]>);

impl<'a> Words<'a> {
    fn new(piece: &'a str) -> Self {
        Self(piece.split([' ', '\t']))
    }
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.find(|word| !word.is_empty())
    }
}

#[derive(Default)]
pub(super) enum Continuation {
    #[default]
    None,
    Include,
    Exclude,
    Effect,
    Requires,
    Ignore,
}

#[derive(Clone, Copy)]
enum Statement {
    Include,
    Exclude,
    Force,
    Trigger,
    Effect,
    Requires,
    Shadows,
    SpeedTree,
    ForceDraw,
    Select,
    Sort,
    Depth,
    Keep,
    Render,
}

impl Statement {
    fn named(word: &str) -> Option<Self> {
        const NAMES: [(&str, Statement); 15] = [
            ("include", Statement::Include),
            ("exclude", Statement::Exclude),
            ("except", Statement::Exclude),
            ("force", Statement::Force),
            ("trigger", Statement::Trigger),
            ("effect", Statement::Effect),
            ("requires", Statement::Requires),
            ("shadows", Statement::Shadows),
            ("speedtree", Statement::SpeedTree),
            ("forcedraw", Statement::ForceDraw),
            ("select", Statement::Select),
            ("sort", Statement::Sort),
            ("depth", Statement::Depth),
            ("keep", Statement::Keep),
            ("render", Statement::Render),
        ];
        NAMES
            .iter()
            .find_map(|&(name, statement)| word.eq_ignore_ascii_case(name).then_some(statement))
    }
}

impl Builder {
    pub(super) fn statement(&mut self, piece: &str) {
        let mut rest = Words::new(piece);
        let Some(first) = rest.next() else {
            return;
        };
        match Statement::named(first) {
            Some(Statement::Include) => self.include(rest),
            Some(Statement::Exclude) => self.exclude(rest),
            Some(Statement::Force) => self.force(rest),
            Some(Statement::Trigger) => self.trigger(rest),
            Some(Statement::Effect) => self.effect(rest),
            Some(Statement::Requires) => self.requires(rest),
            Some(Statement::Shadows) => self.shadows(rest),
            Some(Statement::SpeedTree) => {
                if rest
                    .next()
                    .is_none_or(|w| !w.eq_ignore_ascii_case("renderAllFadedTrees"))
                {
                    self.failed = true;
                    return;
                }
                self.add_op(OperationType::RenderFadedSpeedTrees, OperationWhen::After, 0, "", "");
            }
            Some(Statement::ForceDraw) => {
                self.select_class("").force_draw = true;
                self.last = Continuation::None;
            }
            Some(Statement::Select) => {
                let Some(name) = rest.next() else {
                    self.failed = true;
                    return;
                };
                self.select_class(name);
                self.last = Continuation::None;
            }
            Some(Statement::Sort) => self.sort(rest),
            Some(Statement::Depth) => {}
            Some(Statement::Keep) => self.keep(rest),
            Some(Statement::Render) => self.render(rest),
            None => self.continue_last(Words::new(piece)),
        }
    }

    fn continue_last(&mut self, words: Words<'_>) {
        match self.last {
            Continuation::None => self.failed = true,
            Continuation::Include => self.include(words),
            Continuation::Exclude => self.exclude(words),
            Continuation::Effect => self.effect(words),
            Continuation::Requires => self.requires(words),
            Continuation::Ignore => {}
        }
    }

    fn kind_of(word: &str) -> Option<DirectiveKind> {
        const NAMES: [(&str, DirectiveKind); 7] = [
            ("class", DirectiveKind::Class),
            ("material", DirectiveKind::MaterialName),
            ("semantic", DirectiveKind::SemanticName),
            ("attribute", DirectiveKind::Attribute),
            ("shadowcaster", DirectiveKind::ShadowCaster),
            ("invisibleshadowcaster", DirectiveKind::InvisibleShadowCaster),
            ("supportsmultipass", DirectiveKind::MultiPass),
        ];
        NAMES
            .iter()
            .find_map(|&(name, kind)| word.eq_ignore_ascii_case(name).then_some(kind))
    }

    fn value(&mut self, kind: DirectiveKind, word: &str) -> Option<Directive> {
        let mut directive = Directive {
            kind,
            ..Directive::default()
        };
        match kind {
            DirectiveKind::Class => {
                let Some(mask) = category_mask(word) else {
                    self.failed = true;
                    return None;
                };
                directive.categories = mask;
            }
            DirectiveKind::Attribute => {
                let Some(bit) = attribute_bit(word) else {
                    self.failed = true;
                    return None;
                };
                directive.bits = bit;
            }
            DirectiveKind::ShadowCaster | DirectiveKind::InvisibleShadowCaster => {
                directive.bits = partition_mask(to_int(word));
            }
            DirectiveKind::MultiPass => {
                directive.flag = word.eq_ignore_ascii_case("true");
            }
            _ => {
                directive.name = word.to_owned();
            }
        }
        Some(directive)
    }

    fn include(&mut self, words: Words<'_>) {
        #[derive(PartialEq, Eq)]
        enum State {
            Kind,
            Wanted,
            Made,
            ClassName,
            Done,
        }

        self.last = Continuation::Include;
        let mut state = State::Kind;
        let mut directive = None;
        let mut kind = None;
        let mut class_name = "";

        for word in words {
            match state {
                State::Done => break,
                State::Kind => {
                    if word.eq_ignore_ascii_case("all") {
                        directive = Some(Directive::default());
                        state = State::Made;
                        continue;
                    }
                    let Some(k) = Self::kind_of(word) else {
                        return;
                    };
                    kind = Some(k);
                    state = State::Wanted;
                }
                State::Wanted => {
                    let Some(d) = self.value(kind.expect("set in Kind"), word) else {
                        return;
                    };
                    directive = Some(d);
                    state = State::Made;
                }
                State::Made => {
                    if !word.eq_ignore_ascii_case("in") {
                        self.failed = true;
                        return;
                    }
                    state = State::ClassName;
                }
                State::ClassName => {
                    class_name = word;
                    state = State::Done;
                }
            }
        }

        let Some(directive) = directive else {
            self.failed = true;
            return;
        };
        if state != State::Made && state != State::Done {
            self.failed = true;
            return;
        }
        add_directive(&mut self.select_class(class_name).includes, directive);
    }

    fn exclude(&mut self, words: Words<'_>) {
        self.last = Continuation::Exclude;
        let mut directive = None;
        let mut kind = None;

        for word in words {
            if directive.is_some() {
                break;
            }
            if let Some(k) = kind {
                let Some(d) = self.value(k, word) else {
                    return;
                };
                directive = Some(d);
            } else if word.eq_ignore_ascii_case("all") {
                directive = Some(Directive::default());
            } else {
                let Some(k) = Self::kind_of(word) else {
                    return;
                };
                kind = Some(k);
            }
        }

        let Some(directive) = directive else {
            self.failed = true;
            return;
        };
        add_directive(&mut self.current_group().exclusions, directive);
    }

    fn add_op(&mut self, op_type: OperationType, when: OperationWhen, number: i32, first: &str, second: &str) {
        self.select_class("").operations.push(Operation {
            op_type,
            when,
            number,
            first: first.to_owned(),
            second: second.to_owned(),
        });
    }

    fn force(&mut self, mut words: Words<'_>) {
        self.last = Continuation::None;
        let (Some(kind), Some(value)) = (words.next(), words.next()) else {
            return;
        };
        if kind.eq_ignore_ascii_case("semantic") {
            self.add_op(OperationType::SemanticOverride, OperationWhen::PerObject, 0, value, "");
        } else if kind.eq_ignore_ascii_case("material")
            && let Some((lib, obj)) = value.split_once('.')
        {
            self.add_op(OperationType::MaterialOverride, OperationWhen::PerObject, 0, lib, obj);
        }
    }

    fn trigger(&mut self, mut words: Words<'_>) {
        self.last = Continuation::Ignore;
        // A name ParseFBEffectEvent does not know, or none, is 11, which fails the program (0x00473360).
        let event = words.next().map_or(Event::Other, event_named);
        if event == Event::Other {
            self.failed = true;
            return;
        }
        let when = if matches!(event, Event::EndFrame | Event::StaticGeomEnd | Event::MotionGeometryEnd) {
            OperationWhen::After
        } else {
            OperationWhen::Before
        };
        self.add_op(OperationType::EventTrigger, when, event as i32, "", "");
    }

    fn effect(&mut self, mut words: Words<'_>) {
        self.last = Continuation::Effect;
        let Some((eff, stage)) = words.next().and_then(|w| w.split_once('.')) else {
            self.failed = true;
            return;
        };
        self.add_op(OperationType::EffectStage, OperationWhen::Before, 0, eff, stage);
    }

    fn requires(&mut self, mut words: Words<'_>) {
        self.last = Continuation::Requires;
        let gate = match words.next() {
            Some(word) if word.eq_ignore_ascii_case("fbeffects") => Gate::FbEffects,
            Some(word)
                if word.eq_ignore_ascii_case("shadows")
                    && words.next().is_some_and(|w| w.eq_ignore_ascii_case("enabled")) =>
            {
                Gate::ShadowsEnabled
            }
            _ => Gate::None,
        };
        if gate == Gate::None {
            self.failed = true;
            return;
        }
        self.select_class("").gate = gate;
    }

    fn shadows(&mut self, mut words: Words<'_>) {
        let Some(cmd) = words.next() else {
            self.failed = true;
            return;
        };
        let number = words.next().map(to_int);
        if cmd.eq_ignore_ascii_case("partitiongroup") {
            let Some(n) = number else {
                self.failed = true;
                return;
            };
            self.add_op(OperationType::StartPartition, OperationWhen::Before, n, "", "");
            self.add_op(OperationType::StopPartition, OperationWhen::After, n, "", "");
        } else if cmd.eq_ignore_ascii_case("blurpartition") {
            self.add_op(
                OperationType::BlurPartition,
                OperationWhen::Before,
                number.unwrap_or(0),
                "",
                "",
            );
        } else if cmd.eq_ignore_ascii_case("bindbackbuffer") {
            self.add_op(OperationType::BindBackbuffer, OperationWhen::After, 0, "", "");
        } else if cmd.eq_ignore_ascii_case("resetinvisiblecasters") {
            self.add_op(
                OperationType::ResetInvisibleCasters,
                OperationWhen::PerObject,
                0,
                "",
                "",
            );
        } else {
            self.failed = true;
        }
    }

    fn sort(&mut self, mut words: Words<'_>) {
        let (Some(by), Some(key)) = (words.next(), words.next()) else {
            return;
        };
        if !by.eq_ignore_ascii_case("by") {
            return;
        }
        if key.eq_ignore_ascii_case("material") {
            self.add_op(OperationType::MaterialSort, OperationWhen::Before, 0, "", "");
        } else if key.eq_ignore_ascii_case("distance")
            && let Some(order) = words.next()
        {
            let op = if order.eq_ignore_ascii_case("farthest") {
                OperationType::DistanceSortFarthest
            } else {
                OperationType::DistanceSortNearest
            };
            self.add_op(op, OperationWhen::Before, 0, "", "");
        }
    }

    fn keep(&mut self, mut words: Words<'_>) {
        let Some(arg) = words.next() else {
            return;
        };
        let target = self.select_class("");
        if arg.eq_ignore_ascii_case("copy") {
            target.keep_copy = true;
        } else if arg.eq_ignore_ascii_case("original") {
            target.keep_copy = false;
        }
    }

    fn render(&mut self, mut words: Words<'_>) {
        let mut mode = words.next();
        if mode.is_some_and(|w| w.eq_ignore_ascii_case("with")) {
            mode = words.next();
        }
        let Some(mode) = mode else {
            self.failed = true;
            return;
        };
        let target = self.select_class("");
        if mode.eq_ignore_ascii_case("disabled") {
            target.mode = RenderMode::Disabled;
        } else if mode.eq_ignore_ascii_case("batched") {
            target.mode = RenderMode::Batched;
        } else if mode.eq_ignore_ascii_case("multipass") {
            target.mode = RenderMode::Multipass;
        } else if mode.eq_ignore_ascii_case("pass") {
            target.mode = RenderMode::Pass;
            let Some(pass_str) = words.next() else {
                self.failed = true;
                return;
            };
            target.pass = to_int(pass_str);
        } else {
            target.mode = RenderMode::Plain;
        }
    }
}
