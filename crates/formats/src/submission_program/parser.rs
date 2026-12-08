use std::borrow::Cow;

use crate::tags;

use super::{Class, Group, Program};

mod statements;

use statements::Continuation;

#[derive(Default)]
struct Builder {
    program: Program,
    open: bool,
    cls: Option<usize>,
    last: Continuation,
    failed: bool,
}

impl Builder {
    fn open_instruction(&mut self, tag: &str) {
        self.program.id = tags::attribute(tag, "id").unwrap_or_default();
    }

    fn open_group(&mut self, tag: &str, directly_inside: bool) {
        if !directly_inside || self.open {
            self.failed = true;
            return;
        }
        self.open = true;
        self.cls = None;
        self.last = Continuation::None;
        self.program.groups.push(Group {
            id: tags::attribute(tag, "id").unwrap_or_default(),
            classes: Vec::new(),
            exclusions: Vec::new(),
        });
    }

    fn close_group(&mut self) {
        self.open = false;
        self.cls = None;
    }

    fn text(&mut self, text: &str) {
        if !self.open {
            return;
        }
        for line in text.split('\n') {
            self.chunk(line);
        }
    }

    fn current_group(&mut self) -> &mut Group {
        self.program.groups.last_mut().expect("group is open")
    }

    fn chunk(&mut self, mut line: &str) {
        const LONGEST: usize = 255;
        const MAX_PIECES: usize = 16;
        while let Some(&first) = line.as_bytes().first()
            && tags::space(first)
        {
            line = &line[1..];
        }
        line = line.trim_end_matches('\r');
        if line.len() > LONGEST {
            self.failed = true;
            return;
        }
        let unescaped = if line.contains('&') {
            Cow::Owned(tags::unescape(line))
        } else {
            Cow::Borrowed(line)
        };
        let line = unescaped.split('#').next().unwrap_or(&unescaped);
        for piece in line
            .split(',')
            .map(|part| part.trim_start_matches([' ', '\t']))
            .filter(|piece| !piece.is_empty())
            .take(MAX_PIECES)
        {
            self.statement(piece);
            if self.failed {
                return;
            }
        }
    }

    fn select_class(&mut self, name: &str) -> &mut Class {
        let cls = &mut self.cls;
        let group = self.program.groups.last_mut().expect("group is open");
        if name.is_empty() {
            let idx = if let Some(i) = *cls {
                i
            } else {
                group.classes.push(Class::default());
                let i = group.classes.len() - 1;
                *cls = Some(i);
                i
            };
            return &mut group.classes[idx];
        }
        if let Some(i) = group.classes.iter().position(|c| c.name.eq_ignore_ascii_case(name)) {
            *cls = Some(i);
            &mut group.classes[i]
        } else {
            group.classes.push(Class {
                name: name.to_owned(),
                ..Class::default()
            });
            let i = group.classes.len() - 1;
            *cls = Some(i);
            &mut group.classes[i]
        }
    }
}

fn is_group(element: &str) -> bool {
    element.eq_ignore_ascii_case("SubmissionGroup") || element.eq_ignore_ascii_case("SubmissionClass")
}

fn past_markup(rest: &str) -> Option<usize> {
    if let Some(after) = rest.strip_prefix("<!--") {
        after.find("-->").map(|end| 4 + end + 3)
    } else if let Some(after) = rest.strip_prefix("<?") {
        after.find("?>").map(|end| 2 + end + 2)
    } else {
        rest[2..].find('>').map(|end| 2 + end + 1)
    }
}

fn give_end_tag(tag: &str, open: &mut Vec<&str>, builder: &mut Builder) -> bool {
    let element = tags::element_of(tag);
    if open.last().is_none_or(|&top| top != element) {
        return false;
    }
    if is_group(element) {
        builder.close_group();
    }
    open.pop();
    true
}

fn give_start_tag<'a>(tag: &'a str, open: &mut Vec<&'a str>, root: &mut bool, builder: &mut Builder) -> bool {
    let closes = tag.ends_with('/');
    let element = tags::element_of(tag);
    if element.is_empty() || (open.is_empty() && *root) {
        return false;
    }
    let directly_inside = open.len() == 1 && open[0].eq_ignore_ascii_case("SubmissionInstruction");
    *root = true;
    if element.eq_ignore_ascii_case("SubmissionInstruction") {
        builder.open_instruction(tag);
    } else if is_group(element) {
        builder.open_group(tag, directly_inside);
    }
    if builder.failed {
        return false;
    }
    if !closes {
        open.push(element);
    } else if is_group(element) {
        builder.close_group();
    }
    true
}

fn walk(text: &str, builder: &mut Builder) -> bool {
    let mut open = Vec::new();
    let mut root = false;
    let mut at = 0;
    loop {
        let Some(rel_lt) = text[at..].find('<') else {
            builder.text(&text[at..]);
            break;
        };
        let lt = at + rel_lt;
        builder.text(&text[at..lt]);
        let rest = &text[lt..];
        if rest.starts_with("<?") || rest.starts_with("<!") {
            let Some(past) = past_markup(rest) else {
                return false;
            };
            at = lt + past;
            continue;
        }
        let Some(gt) = rest.find('>') else {
            return false;
        };
        let mut tag = &rest[1..gt];
        at = lt + gt + 1;
        while let Some(&last) = tag.as_bytes().last()
            && tags::space(last)
        {
            tag = &tag[..tag.len() - 1];
        }
        let taken = if let Some(end_tag) = tag.strip_prefix('/') {
            give_end_tag(end_tag, &mut open, builder)
        } else {
            give_start_tag(tag, &mut open, &mut root, builder)
        };
        if !taken {
            return false;
        }
    }
    root && open.is_empty() && !builder.failed
}

/// Reads a submission program from its file's bytes; `None` where the engine would refuse the file.
pub fn read(bytes: &[u8]) -> Option<Program> {
    read_str(&String::from_utf8_lossy(bytes))
}

/// Reads a submission program from its file's text; `None` where the engine would refuse the file.
pub fn read_str(text: &str) -> Option<Program> {
    let mut builder = Builder::default();
    if !walk(text, &mut builder) {
        return None;
    }
    Some(builder.program)
}
