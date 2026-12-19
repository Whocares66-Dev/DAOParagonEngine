use super::{BindSubject, Effect, Filter, Instruction, Resource, ResourceKind, ViewportMode, same};
use crate::crt::wcstol;

fn starts_with_digit(text: &str) -> bool {
    text.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// `_wtof` of a text that starts with a digit, matching DAOLib's `std::from_chars` into `double` cast to `float`.
fn number(text: &str) -> f32 {
    let b = text.as_bytes();
    let digits = |p: usize| b[p..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut p = digits(0);
    if b.get(p) == Some(&b'.') {
        p += 1 + digits(p + 1);
    }
    if matches!(b.get(p), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(p + 1), Some(b'+' | b'-')));
        let exp = digits(p + 1 + sign);
        if exp > 0 {
            p += 1 + sign + exp;
        }
    }
    let prefix = &text[..p];
    let Ok(value) = prefix.parse::<f64>() else {
        return 0.0;
    };
    let mantissa = prefix.split(['e', 'E']).next().unwrap_or_default();
    let not_zero = mantissa.bytes().any(|c| (b'1'..=b'9').contains(&c));
    if value.is_infinite() || (value == 0.0 && not_zero) {
        return 0.0;
    }
    value as f32
}

fn is_target(resource: Option<&Resource>) -> bool {
    resource.is_some_and(|r| r.kind == ResourceKind::RenderTarget)
}

fn is_surface(resource: Option<&Resource>) -> bool {
    resource.is_some_and(|r| matches!(r.kind, ResourceKind::RenderTarget | ResourceKind::BackBuffer))
}

/// `wcstok(line, " \t")` and `wcstok(NULL, " \t")`.
struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(line: &'a str) -> Self {
        Self { rest: line }
    }

    fn next(&mut self) -> Option<&'a str> {
        let start = self.rest.find(|c| c != ' ' && c != '\t')?;
        self.rest = &self.rest[start..];
        let end = self.rest.find([' ', '\t']).unwrap_or(self.rest.len());
        let token = &self.rest[..end];
        self.rest = &self.rest[end..];
        Some(token)
    }
}

pub(super) struct LineParser<'a> {
    effect: &'a Effect,
    filter: &'a mut Filter,
}

impl<'a> LineParser<'a> {
    pub(super) fn new(effect: &'a Effect, filter: &'a mut Filter) -> Self {
        Self { effect, filter }
    }

    /// `FBParseFilterLine`, 0x00461570: the first word picks the parser, any other is an assignment.
    pub(super) fn parse(&mut self, line: &str) -> bool {
        let mut tokens = Tokens::new(line);
        let Some(first) = tokens.next() else {
            return false;
        };
        if same(first, "copy") {
            return self.parse_copy(&mut tokens);
        }
        if same(first, "bind") {
            return self.parse_bind(&mut tokens);
        }
        if same(first, "run") {
            return self.parse_run(&mut tokens);
        }
        if same(first, "dump") {
            return self.parse_dump(&mut tokens);
        }
        self.parse_assignment(first, &mut tokens)
    }

    /// `FBParseAssignment`, 0x00460590. Every `"="` token is skipped, so `"a = b"`, `"a b"` and `"a = = b"` agree.
    fn parse_assignment(&mut self, lhs: &str, tokens: &mut Tokens<'_>) -> bool {
        let mut rhs;
        loop {
            rhs = tokens.next();
            if rhs != Some("=") {
                break;
            }
        }
        let Some(rhs) = rhs else {
            return false;
        };
        if self.effect.resource_named(lhs).is_some() {
            // Only a number sets it; anything else fails the line (`iswdigit` 0x00460653, false at 0x004609ED).
            if starts_with_digit(rhs) {
                self.filter.instructions.push(Instruction::SetResource {
                    resource: lhs.to_owned(),
                    value: number(rhs),
                });
            }
            return starts_with_digit(rhs);
        }
        if let Some(source) = self.effect.resource_named(rhs) {
            if is_surface(Some(source)) {
                self.filter.instructions.push(Instruction::TextureFromResource {
                    parameter: lhs.to_owned(),
                    resource: source.id.clone(),
                });
            } else {
                self.filter.instructions.push(Instruction::ParameterFromResource {
                    parameter: lhs.to_owned(),
                    resource: source.id.clone(),
                    kind: source.kind,
                });
            }
            return true;
        }
        // A number must start with a digit: "-3.5", ".5" and "+1" are not numbers (0x004607ED).
        if starts_with_digit(rhs) {
            self.filter.instructions.push(Instruction::ParameterValue {
                parameter: lhs.to_owned(),
                value: number(rhs),
            });
            return true;
        }
        // name.width or name.height of a target; a word with no "." fails at its lookup (0x0046085D).
        let Some((target_name, member)) = rhs.split_once('.') else {
            return false;
        };
        let target = self.effect.resource_named(target_name);
        if !is_surface(target) || !(same(member, "width") || same(member, "height")) {
            return false;
        }
        let Some(target) = target else {
            return false;
        };
        self.filter.instructions.push(Instruction::ParameterSize {
            parameter: lhs.to_owned(),
            target: target.id.clone(),
            height: same(member, "height"),
        });
        true
    }

    fn copy_filter(word: &str) -> i32 {
        if same(word, "point") {
            6
        } else if same(word, "linear") {
            7
        } else {
            5
        }
    }

    /// `FBParseCopy`, 0x00460A40: `copy Source [to] Destination [filter point|linear]`.
    fn parse_copy(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let source = tokens.next();
        let mut destination = tokens.next();
        if destination.is_some_and(|w| same(w, "to")) {
            destination = tokens.next();
        }
        let (Some(source), Some(destination)) = (source, destination) else {
            return false;
        };
        let mut mode = 5;
        while let Some(word) = tokens.next() {
            if !same(word, "filter") {
                break;
            }
            let Some(kind) = tokens.next() else {
                break;
            };
            mode = Self::copy_filter(kind);
        }
        let to = self.effect.resource_named(destination);
        let from_back_buffer = same(source, "backbuffer");
        let allowed = if from_back_buffer {
            is_surface(to)
        } else {
            is_target(self.effect.resource_named(source)) && is_target(to)
        };
        if !allowed {
            return false;
        }
        let Some(to) = to else {
            return false;
        };
        self.filter.instructions.push(Instruction::Copy {
            source: if from_back_buffer {
                "backbuffer".to_owned()
            } else {
                source.to_owned()
            },
            destination: to.id.clone(),
            filter: mode,
            from_back_buffer,
        });
        true
    }

    fn viewport_named(word: &str) -> ViewportMode {
        if same(word, "recalculate") {
            ViewportMode::Recalculate
        } else if same(word, "stored") {
            ViewportMode::Stored
        } else {
            ViewportMode::Original
        }
    }

    fn bind_first_word(
        &self,
        subject_kind: &mut BindSubject,
        resource_id: &mut &'a str,
        index: &mut i32,
        word: &str,
        has_subject: &mut bool,
        state: &mut i32,
    ) -> bool {
        if let Some(resource) = self.effect.resource_named(word) {
            if !is_surface(Some(resource)) {
                return false;
            }
            *resource_id = &resource.id;
            *has_subject = true;
            *state = 1;
            if !is_target(Some(resource)) {
                *index = resource.index;
                *state = 3;
            }
        } else if same(word, "at") {
            *state = 2;
        } else if same(word, "viewport") {
            *state = 6;
        } else if same(word, "backbuffer") || same(word, "null") {
            *subject_kind = if same(word, "null") {
                BindSubject::Unbind
            } else {
                BindSubject::BackBuffer
            };
            *has_subject = true;
        }
        true
    }

    fn bind_later_word(index: &mut i32, viewport: &mut ViewportMode, word: &str, state: &mut i32) {
        match *state {
            1 => {
                if same(word, "at") {
                    *state = 2;
                } else if same(word, "viewport") {
                    *state = 6;
                }
            }
            2 => {
                *index = wcstol(word, 10);
                *state = 3;
            }
            3 | 5 | 6 => {
                if same(word, "viewport") {
                    *state = 7;
                }
            }
            _ => {
                // 7: the mode
                *viewport = Self::viewport_named(word);
                *state = 8;
            }
        }
    }

    /// `FBParseBind`, 0x00460CE0: a state machine over the words.
    fn parse_bind(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let mut subject = BindSubject::Resource;
        let mut resource = "";
        let mut index = 0;
        let mut viewport = ViewportMode::Original;
        let mut has_subject = false;
        let mut state = 0;
        while state != 8 {
            let Some(word) = tokens.next() else {
                break;
            };
            if state != 0 {
                Self::bind_later_word(&mut index, &mut viewport, word, &mut state);
            } else if !self.bind_first_word(
                &mut subject,
                &mut resource,
                &mut index,
                word,
                &mut has_subject,
                &mut state,
            ) {
                return false;
            }
        }
        if !has_subject {
            return false;
        }
        if subject == BindSubject::Unbind {
            viewport = ViewportMode::Original;
        }
        self.filter.instructions.push(Instruction::Bind {
            subject,
            resource: resource.to_owned(),
            index,
            viewport,
        });
        true
    }

    /// 0x004610A0: `run [preferred | semantic Name]`.
    fn parse_run(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let mut semantic = "";
        if let Some(word) = tokens.next()
            && !same(word, "preferred")
        {
            let name = if same(word, "semantic") { tokens.next() } else { None };
            let Some(name) = name else {
                return false;
            };
            semantic = name;
        }
        if self.filter.material.is_empty() {
            return false;
        }
        self.filter.instructions.push(Instruction::Run {
            semantic: semantic.to_owned(),
        });
        true
    }

    /// `FBParseDump`, 0x00461190: `dump Target [path]`.
    fn parse_dump(&mut self, tokens: &mut Tokens<'_>) -> bool {
        let resource = tokens.next().and_then(|target| self.effect.resource_named(target));
        if !is_target(resource) {
            return false;
        }
        let Some(resource) = resource else {
            return false;
        };
        let path = tokens
            .next()
            .map_or_else(|| format!("{}.dds", resource.id), str::to_owned);
        self.filter.instructions.push(Instruction::Dump {
            target: resource.id.clone(),
            path,
        });
        true
    }
}
