// SPDX-License-Identifier: Apache-2.0
//! The bounded matcher for a project's `id_regex`: a regular subset, matched from the start without backtracking.
//!
//! Sphinx-Needs matches a need's identifier with Python's `re.match(id_regex, id)` (Sphinx-Needs 9.2.0,
//! `docs/configuration.rst`, "needs_id_regex" and the `id_regex` of "needs_types": anchored at the start of
//! the identifier and open at its end). The pattern is the project's own data, and ReGen carries no regular
//! expression engine, so the profile reads the subset below and refuses every other pattern
//! (`sphinx_needs_id_regex`). The subset is compiled to a non-deterministic automaton and simulated breadth
//! first: time is at most states times characters, and no input makes it backtrack.
//!
//! Read: literals; `\` before an ASCII punctuation character; `.` (any character but a line feed); classes
//! `[...]` with ranges, negation and the same escapes; groups `(...)`, `(?:...)` and `(?P<name>...)`; `|`;
//! `?`, `*`, `+`, `{m}`, `{m,}`, `{,n}`, `{m,n}`; `^` and `$`; and the shorthand classes `\d \w \s` with
//! their negations. Python defines those three by Unicode properties, which ReGen does not carry: they are
//! decided for ASCII characters, and an identifier that brings a non-ASCII character to one of them is
//! [`Admission::Undecided`], never guessed.
//!
//! Not read, each a refusal of the pattern: lazy and possessive quantifiers, back references, look-around,
//! inline flags, comments, conditional groups, `\A \Z \b \B`, numeric and named escapes, a quantifier
//! without an operand, a `{` that is not a counted repetition.
use regen_core::{Error, Result};

/// The default of Sphinx-Needs 9.2.0 (`docs/configuration.rst`, "needs_id_regex").
pub const DEFAULT: &str = "^[A-Z0-9_]{5,}";
/// A pattern has at most this many characters (design 4.2).
pub const MAX_PATTERN: usize = 256;
/// An identifier offered to a pattern has at most this many characters.
pub const MAX_SUBJECT: usize = 1024;
const MAX_STATES: usize = 4096;
const MAX_DEPTH: usize = 32;
const MAX_REPEAT: u32 = 1000;

/// What a pattern says of one identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Admitted,
    Refused,
    /// A shorthand class met a non-ASCII character: Python decides it by a Unicode property.
    Undecided,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shorthand {
    Digit,
    Word,
    Space,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Set {
    negated: bool,
    ranges: Vec<(char, char)>,
    /// A shorthand class and whether it is negated.
    classes: Vec<(Shorthand, bool)>,
}
impl Set {
    /// `None` where the answer needs a Unicode property.
    fn holds(&self, c: char) -> Option<bool> {
        let mut found = self
            .ranges
            .iter()
            .any(|(low, high)| *low <= c && c <= *high);
        if !found {
            for (class, negated) in &self.classes {
                if !c.is_ascii() {
                    return None;
                }
                let member = match class {
                    Shorthand::Digit => c.is_ascii_digit(),
                    Shorthand::Word => c.is_ascii_alphanumeric() || c == '_',
                    // Python's `\s` on ASCII: space, tab, line feed, carriage return, form feed, vertical tab and the four separators.
                    Shorthand::Space => matches!(
                        c,
                        ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1f'
                    ),
                };
                if member != *negated {
                    found = true;
                    break;
                }
            }
        }
        Some(found != self.negated)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Empty,
    Set(Set),
    Any,
    Start,
    End,
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Inst {
    Set(Set),
    Any,
    Start,
    End,
    Split(usize, usize),
    Jump(usize),
    Match,
}
/// A compiled identifier pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    source: String,
    program: Vec<Inst>,
}
fn bad(message: impl Into<String>) -> Error {
    Error::invalid("sphinx_needs_id_regex", message)
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    source: &'a str,
}
impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn outside(&self, what: &str) -> Error {
        bad(format!(
            "the identifier pattern {:?} is outside the profile's subset at character {}: {what}",
            self.source, self.at
        ))
    }
    fn alternation(&mut self, depth: usize) -> Result<Node> {
        if depth > MAX_DEPTH {
            return Err(self.outside("groups nest too deep"));
        }
        let mut branches = vec![self.concatenation(depth)?];
        while self.peek() == Some('|') {
            self.at += 1;
            branches.push(self.concatenation(depth)?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().expect("one branch")
        } else {
            Node::Alt(branches)
        })
    }
    fn concatenation(&mut self, depth: usize) -> Result<Node> {
        let mut parts = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom(depth)?;
            parts.push(self.quantified(atom)?);
        }
        Ok(match parts.len() {
            0 => Node::Empty,
            1 => parts.pop().expect("one part"),
            _ => Node::Concat(parts),
        })
    }
    fn atom(&mut self, depth: usize) -> Result<Node> {
        let c = self.peek().expect("an atom starts at a character");
        self.at += 1;
        Ok(match c {
            '(' => {
                if self.peek() == Some('?') {
                    self.at += 1;
                    match self.peek() {
                        Some(':') => self.at += 1,
                        Some('P') if self.chars.get(self.at + 1) == Some(&'<') => {
                            self.at += 2;
                            let start = self.at;
                            while self
                                .peek()
                                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                            {
                                self.at += 1;
                            }
                            if self.at == start
                                || self.chars[start].is_ascii_digit()
                                || self.peek() != Some('>')
                            {
                                return Err(self.outside("a group name is an ASCII identifier"));
                            }
                            self.at += 1;
                        }
                        _ => {
                            return Err(self
                                .outside("only (...), (?:...) and (?P<name>...) groups are read"));
                        }
                    }
                }
                let inner = self.alternation(depth + 1)?;
                if self.peek() != Some(')') {
                    return Err(self.outside("a group is not closed"));
                }
                self.at += 1;
                inner
            }
            '[' => Node::Set(self.class()?),
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '\\' => match self.escape()? {
                Escaped::Literal(c) => Node::Set(Set {
                    negated: false,
                    ranges: vec![(c, c)],
                    classes: Vec::new(),
                }),
                Escaped::Class(class, negated) => Node::Set(Set {
                    negated: false,
                    ranges: Vec::new(),
                    classes: vec![(class, negated)],
                }),
            },
            '*' | '+' | '?' => return Err(self.outside("a quantifier has no operand")),
            '{' => return Err(self.outside("a brace that is not a counted repetition")),
            ')' => return Err(self.outside("a group is closed that was not opened")),
            c => Node::Set(Set {
                negated: false,
                ranges: vec![(c, c)],
                classes: Vec::new(),
            }),
        })
    }
    fn escape(&mut self) -> Result<Escaped> {
        let Some(c) = self.peek() else {
            return Err(self.outside("a backslash ends the pattern"));
        };
        self.at += 1;
        Ok(match c {
            'd' => Escaped::Class(Shorthand::Digit, false),
            'D' => Escaped::Class(Shorthand::Digit, true),
            'w' => Escaped::Class(Shorthand::Word, false),
            'W' => Escaped::Class(Shorthand::Word, true),
            's' => Escaped::Class(Shorthand::Space, false),
            'S' => Escaped::Class(Shorthand::Space, true),
            c if c.is_ascii_punctuation() => Escaped::Literal(c),
            _ => {
                return Err(self.outside(
                    "only \\d \\w \\s, their negations and escaped punctuation are read",
                ));
            }
        })
    }
    fn class(&mut self) -> Result<Set> {
        let mut set = Set::default();
        if self.peek() == Some('^') {
            set.negated = true;
            self.at += 1;
        }
        let mut first = true;
        loop {
            let Some(c) = self.peek() else {
                return Err(self.outside("a class is not closed"));
            };
            self.at += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let low = match c {
                '\\' => match self.escape()? {
                    Escaped::Literal(c) => c,
                    Escaped::Class(class, negated) => {
                        if self.peek() == Some('-')
                            && self.chars.get(self.at + 1).is_some_and(|c| *c != ']')
                        {
                            return Err(self.outside("a range cannot start at a shorthand class"));
                        }
                        set.classes.push((class, negated));
                        continue;
                    }
                },
                // Python warns of a possible nested set here and may give it meaning in a later release.
                '[' => return Err(self.outside("an unescaped [ inside a class")),
                c => c,
            };
            if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                self.at += 1;
                let high = match self.peek() {
                    Some('\\') => {
                        self.at += 1;
                        match self.escape()? {
                            Escaped::Literal(c) => c,
                            Escaped::Class(..) => {
                                return Err(self.outside("a range cannot end at a shorthand class"));
                            }
                        }
                    }
                    Some('[') => return Err(self.outside("an unescaped [ inside a class")),
                    Some(c) => {
                        self.at += 1;
                        c
                    }
                    None => return Err(self.outside("a class is not closed")),
                };
                if high < low {
                    return Err(self.outside("a range runs backwards"));
                }
                set.ranges.push((low, high));
            } else {
                set.ranges.push((low, low));
            }
        }
        Ok(set)
    }
    fn number(&mut self) -> Result<Option<u32>> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at == start {
            return Ok(None);
        }
        let text: String = self.chars[start..self.at].iter().collect();
        match text.parse::<u32>() {
            Ok(value) if value <= MAX_REPEAT => Ok(Some(value)),
            _ => Err(self.outside("a repetition count above 1000")),
        }
    }
    fn quantified(&mut self, atom: Node) -> Result<Node> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.at += 1;
                (0, None)
            }
            Some('+') => {
                self.at += 1;
                (1, None)
            }
            Some('?') => {
                self.at += 1;
                (0, Some(1))
            }
            Some('{') => {
                self.at += 1;
                let min = self.number()?;
                let (min, max) = if self.peek() == Some(',') {
                    self.at += 1;
                    (min.unwrap_or(0), self.number()?)
                } else {
                    let Some(count) = min else {
                        return Err(self.outside("a brace that is not a counted repetition"));
                    };
                    (count, Some(count))
                };
                if self.peek() != Some('}') {
                    return Err(self.outside("a brace that is not a counted repetition"));
                }
                self.at += 1;
                if max.is_some_and(|max| max < min) {
                    return Err(self.outside("a repetition whose maximum is below its minimum"));
                }
                (min, max)
            }
            _ => return Ok(atom),
        };
        if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
            return Err(self.outside("lazy, possessive and repeated quantifiers are not read"));
        }
        if matches!(atom, Node::Start | Node::End) {
            return Err(self.outside("a quantifier on an anchor"));
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }
}
enum Escaped {
    Literal(char),
    Class(Shorthand, bool),
}

struct Compiler {
    program: Vec<Inst>,
}
impl Compiler {
    fn push(&mut self, inst: Inst) -> Result<usize> {
        if self.program.len() >= MAX_STATES {
            return Err(bad(format!(
                "the identifier pattern needs more than {MAX_STATES} states"
            )));
        }
        self.program.push(inst);
        Ok(self.program.len() - 1)
    }
    fn node(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Empty => {}
            Node::Set(set) => {
                self.push(Inst::Set(set.clone()))?;
            }
            Node::Any => {
                self.push(Inst::Any)?;
            }
            Node::Start => {
                self.push(Inst::Start)?;
            }
            Node::End => {
                self.push(Inst::End)?;
            }
            Node::Concat(parts) => {
                for part in parts {
                    self.node(part)?;
                }
            }
            Node::Alt(branches) => {
                let mut exits = Vec::new();
                for (index, branch) in branches.iter().enumerate() {
                    if index + 1 < branches.len() {
                        let split = self.push(Inst::Split(0, 0))?;
                        self.node(branch)?;
                        exits.push(self.push(Inst::Jump(0))?);
                        let next = self.program.len();
                        self.program[split] = Inst::Split(split + 1, next);
                    } else {
                        self.node(branch)?;
                    }
                }
                let end = self.program.len();
                for exit in exits {
                    self.program[exit] = Inst::Jump(end);
                }
            }
            Node::Repeat { node, min, max } => {
                for _ in 0..*min {
                    self.node(node)?;
                }
                match max {
                    None => {
                        let split = self.push(Inst::Split(0, 0))?;
                        self.node(node)?;
                        self.push(Inst::Jump(split))?;
                        let end = self.program.len();
                        self.program[split] = Inst::Split(split + 1, end);
                    }
                    Some(max) => {
                        let mut splits = Vec::new();
                        for _ in *min..*max {
                            splits.push(self.push(Inst::Split(0, 0))?);
                            self.node(node)?;
                        }
                        let end = self.program.len();
                        for split in splits {
                            self.program[split] = Inst::Split(split + 1, end);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
impl Pattern {
    /// Read a pattern of the subset; any other is `sphinx_needs_id_regex`.
    pub fn parse(source: &str) -> Result<Self> {
        if source.chars().count() > MAX_PATTERN {
            return Err(bad(format!(
                "an identifier pattern has at most {MAX_PATTERN} characters"
            )));
        }
        let mut parser = Parser {
            chars: source.chars().collect(),
            at: 0,
            source,
        };
        let tree = parser.alternation(0)?;
        if parser.at != parser.chars.len() {
            return Err(parser.outside("a group is closed that was not opened"));
        }
        let mut compiler = Compiler {
            program: Vec::new(),
        };
        compiler.node(&tree)?;
        compiler.push(Inst::Match)?;
        Ok(Self {
            source: source.to_owned(),
            program: compiler.program,
        })
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    /// Follow the instructions that consume no character from `state`; true when a match is reached.
    fn close(
        &self,
        state: usize,
        at_start: bool,
        at_end: bool,
        seen: &mut [bool],
        list: &mut Vec<usize>,
        stack: &mut Vec<usize>,
    ) -> bool {
        stack.push(state);
        while let Some(state) = stack.pop() {
            if std::mem::replace(&mut seen[state], true) {
                continue;
            }
            match &self.program[state] {
                Inst::Match => return true,
                Inst::Jump(to) => stack.push(*to),
                Inst::Split(first, second) => {
                    stack.push(*second);
                    stack.push(*first);
                }
                Inst::Start => {
                    if at_start {
                        stack.push(state + 1);
                    }
                }
                Inst::End => {
                    if at_end {
                        stack.push(state + 1);
                    }
                }
                Inst::Set(_) | Inst::Any => list.push(state),
            }
        }
        false
    }
    /// `re.match(pattern, identifier)`: whether some prefix of the identifier matches.
    pub fn admits(&self, identifier: &str) -> Admission {
        let chars: Vec<char> = identifier.chars().collect();
        if chars.len() > MAX_SUBJECT {
            return Admission::Refused;
        }
        let size = self.program.len();
        let (mut current, mut next, mut stack) = (
            Vec::with_capacity(size),
            Vec::with_capacity(size),
            Vec::new(),
        );
        let mut seen = vec![false; size];
        // `$` also matches before one final line feed (Python `re`, "$"): an identifier holds none, so the end is the end.
        if self.close(
            0,
            true,
            chars.is_empty(),
            &mut seen,
            &mut current,
            &mut stack,
        ) {
            return Admission::Admitted;
        }
        let mut undecided = false;
        for (index, c) in chars.iter().enumerate() {
            seen.iter_mut().for_each(|flag| *flag = false);
            next.clear();
            let at_end = index + 1 == chars.len();
            for state in &current {
                let step = match &self.program[*state] {
                    Inst::Any => Some(*c != '\n'),
                    Inst::Set(set) => set.holds(*c),
                    _ => Some(false),
                };
                match step {
                    // One certain match is a match, whatever another thread could not decide.
                    Some(true) => {
                        if self.close(state + 1, false, at_end, &mut seen, &mut next, &mut stack) {
                            return Admission::Admitted;
                        }
                    }
                    Some(false) => {}
                    None => undecided = true,
                }
            }
            std::mem::swap(&mut current, &mut next);
            if current.is_empty() {
                break;
            }
        }
        if undecided {
            Admission::Undecided
        } else {
            Admission::Refused
        }
    }
}
