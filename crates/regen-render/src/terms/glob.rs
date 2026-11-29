// SPDX-License-Identifier: Apache-2.0
//! Page contexts of an auto entry: path globs, a leading `!` excluding, each
//! matched against a page's source path relative to the directory of the
//! glossary file, as the glossary's own relative links are (`case/argument.md`
//! for `docs/case/argument.md` beside `docs/glossary.json`; a page outside that
//! directory starts with `../`). An entry applies on a page that matches at
//! least one positive glob, or any page when it has none, and no excluding glob.
//!
//! A glob is `/`-separated segments. `**` alone as a segment matches zero or
//! more whole segments, `..` segments included; inside a segment `*` matches
//! any run of characters and `?` one character, never `/`, and neither matches
//! a `.` or `..` segment, so only `**` reaches a page outside the glossary's
//! directory. Every other character is literal; `[`, `]`, `{`, `}`, `\` and
//! `!` (other than the leading one) are reserved.
//!
//! [`overlap`] decides exactly whether two entries can apply on one page: a
//! breadth-first walk of the product of the globs' automata and the automaton
//! of valid paths (non-empty segments, dot segments whole, a name last), within
//! a budget of explored states.
use super::{Result, invalid};
use std::collections::{BTreeSet, VecDeque};

/// A path's `.` and `..` segments, as the automata read them: one character
/// no glob writes (globs hold no control character).
const DOTS: char = '\u{1}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Symbol {
    Char(char),
    /// A character of a name, as `*` and `?` match: neither `/` nor a dot segment.
    NotSlash,
    /// A character of any segment, as `**` matches: not `/`.
    Segment,
    Slash,
    Any,
}
impl Symbol {
    fn accepts(self, character: char) -> bool {
        match self {
            Self::Char(expected) => expected == character,
            Self::NotSlash => character != '/' && character != DOTS,
            Self::Segment => character != '/',
            Self::Slash => character == '/',
            Self::Any => true,
        }
    }
}

/// One glob as a nondeterministic automaton over characters; state 0 starts.
#[derive(Clone, Debug, Default)]
struct Nfa {
    edges: Vec<Vec<(Symbol, usize)>>,
    epsilon: Vec<Vec<usize>>,
    accept: usize,
}
impl Nfa {
    fn state(&mut self) -> usize {
        self.edges.push(Vec::new());
        self.epsilon.push(Vec::new());
        self.edges.len() - 1
    }
    fn edge(&mut self, from: usize, symbol: Symbol, to: usize) {
        self.edges[from].push((symbol, to));
    }
    fn closure(&self, states: &mut BTreeSet<usize>) {
        let mut pending: Vec<usize> = states.iter().copied().collect();
        while let Some(state) = pending.pop() {
            for &next in &self.epsilon[state] {
                if states.insert(next) {
                    pending.push(next);
                }
            }
        }
    }
    fn start(&self) -> BTreeSet<usize> {
        let mut states = BTreeSet::from([0]);
        self.closure(&mut states);
        states
    }
    fn step(&self, states: &BTreeSet<usize>, character: char) -> BTreeSet<usize> {
        let mut next = BTreeSet::new();
        for &state in states {
            for &(symbol, to) in &self.edges[state] {
                if symbol.accepts(character) {
                    next.insert(to);
                }
            }
        }
        self.closure(&mut next);
        next
    }
    fn matches(&self, path: &str) -> bool {
        let read: Vec<&str> = path
            .split('/')
            .map(|segment| {
                if segment == "." || segment == ".." {
                    "\u{1}"
                } else {
                    segment
                }
            })
            .collect();
        let mut states = self.start();
        for character in read.join("/").chars() {
            states = self.step(&states, character);
            if states.is_empty() {
                return false;
            }
        }
        states.contains(&self.accept)
    }
    fn literals(&self, into: &mut BTreeSet<char>) {
        for edges in &self.edges {
            for (symbol, _) in edges {
                if let Symbol::Char(character) = symbol {
                    into.insert(*character);
                }
            }
        }
    }
}

fn compile(pattern: &str) -> Result<Nfa> {
    let refuse = |reason: &str| invalid(format!("context \"{pattern}\" {reason}"));
    if pattern.is_empty() || pattern.len() > 512 {
        return Err(refuse("must be a path glob of 1 to 512 bytes"));
    }
    if pattern
        .chars()
        .any(|c| c.is_control() || matches!(c, '[' | ']' | '{' | '}' | '\\' | '!'))
    {
        return Err(refuse(
            "holds a reserved character ([ ] { } \\, ! after the first character, or a control character)",
        ));
    }
    let segments: Vec<&str> = pattern.split('/').collect();
    if segments
        .iter()
        .any(|segment| segment.is_empty() || *segment == "." || *segment == "..")
    {
        return Err(refuse("has an empty, . or .. segment"));
    }
    if segments
        .iter()
        .any(|segment| segment.contains("**") && *segment != "**")
    {
        return Err(refuse(
            "uses ** inside a segment; ** stands alone between slashes",
        ));
    }
    if segments
        .windows(2)
        .any(|pair| pair[0] == "**" && pair[1] == "**")
    {
        return Err(refuse("repeats **"));
    }
    let mut nfa = Nfa::default();
    let mut current = nfa.state();
    let mut separator = false;
    let last = segments.len() - 1;
    for (index, segment) in segments.iter().enumerate() {
        if *segment == "**" {
            if index == 0 && index == last {
                // Any path at all.
                nfa.edge(current, Symbol::Any, current);
            } else if index == last {
                // Zero or more further segments: ("/" name)*.
                let (slash, name) = (nfa.state(), nfa.state());
                nfa.edge(current, Symbol::Slash, slash);
                nfa.edge(slash, Symbol::Segment, name);
                nfa.edge(name, Symbol::Segment, name);
                nfa.epsilon[name].push(current);
            } else {
                // Zero or more leading segments: (name "/")*, then the next segment.
                if separator {
                    let next = nfa.state();
                    nfa.edge(current, Symbol::Slash, next);
                    current = next;
                }
                let (name, slash) = (nfa.state(), nfa.state());
                nfa.edge(current, Symbol::Segment, name);
                nfa.edge(name, Symbol::Segment, name);
                nfa.edge(name, Symbol::Slash, slash);
                nfa.epsilon[slash].push(current);
                separator = false;
            }
            continue;
        }
        if separator {
            let next = nfa.state();
            nfa.edge(current, Symbol::Slash, next);
            current = next;
        }
        for character in segment.chars() {
            let next = nfa.state();
            match character {
                '*' => {
                    nfa.epsilon[current].push(next);
                    nfa.edge(next, Symbol::NotSlash, next);
                }
                '?' => nfa.edge(current, Symbol::NotSlash, next),
                literal => nfa.edge(current, Symbol::Char(literal), next),
            }
            current = next;
        }
        separator = true;
    }
    nfa.accept = current;
    Ok(nfa)
}

/// The compiled contexts of one entry.
#[derive(Clone, Debug, Default)]
pub(super) struct Contexts {
    positive: Vec<Nfa>,
    negative: Vec<Nfa>,
}
impl Contexts {
    pub(super) fn parse(globs: &[String]) -> Result<Self> {
        let mut contexts = Self::default();
        let mut seen = BTreeSet::new();
        for glob in globs {
            if !seen.insert(glob.as_str()) {
                return Err(invalid(format!("context \"{glob}\" is listed twice")));
            }
            match glob.strip_prefix('!') {
                Some(excluded) => contexts.negative.push(compile(excluded)?),
                None => contexts.positive.push(compile(glob)?),
            }
        }
        Ok(contexts)
    }
    pub(super) fn applies(&self, path: &str) -> bool {
        (self.positive.is_empty() || self.positive.iter().any(|nfa| nfa.matches(path)))
            && !self.negative.iter().any(|nfa| nfa.matches(path))
    }
}

/// Whether some valid page path lies where both `first` and `second` apply;
/// `None` when deciding it would explore more than `budget` states.
pub(super) fn overlap(first: &Contexts, second: &Contexts, budget: usize) -> Option<bool> {
    let all: Vec<&Nfa> = first
        .positive
        .iter()
        .chain(&second.positive)
        .chain(&first.negative)
        .chain(&second.negative)
        .collect();
    let (one, two) = (
        first.positive.len(),
        first.positive.len() + second.positive.len(),
    );
    let mut alphabet = BTreeSet::new();
    for nfa in &all {
        nfa.literals(&mut alphabet);
    }
    // Every other character behaves alike: one stands for them all.
    let other = ('\u{E000}'..='\u{F8FF}')
        .find(|character| !alphabet.contains(character))
        .unwrap_or('\u{10FFFD}');
    alphabet.insert('/');
    alphabet.insert(DOTS);
    alphabet.insert(other);
    let accepting = |sets: &[BTreeSet<usize>], valid: u8| {
        let group = |range: std::ops::Range<usize>| {
            range.is_empty()
                || range
                    .clone()
                    .any(|index| sets[index].contains(&all[index].accept))
        };
        valid == 1
            && group(0..one)
            && group(one..two)
            && !(two..all.len()).any(|index| sets[index].contains(&all[index].accept))
    };
    let dead = |sets: &[BTreeSet<usize>]| {
        let empty = |range: std::ops::Range<usize>| {
            !range.is_empty() && range.clone().all(|index| sets[index].is_empty())
        };
        empty(0..one) || empty(one..two)
    };
    let start: (Vec<BTreeSet<usize>>, u8) = (all.iter().map(|nfa| nfa.start()).collect(), 0);
    let mut seen = BTreeSet::from([start.clone()]);
    let mut queue = VecDeque::from([start]);
    while let Some((sets, valid)) = queue.pop_front() {
        if accepting(&sets, valid) {
            return Some(true);
        }
        for &character in &alphabet {
            // Valid paths: non-empty segments separated by single slashes, a
            // dot segment whole (state 2) and the last segment a name (state 1).
            let next_valid = match (valid, character) {
                (0, '/') | (1, DOTS) => continue,
                (0, DOTS) => 2,
                (1 | 2, '/') => 0,
                (0 | 1, _) => 1,
                _ => continue,
            };
            let next: Vec<BTreeSet<usize>> = all
                .iter()
                .zip(&sets)
                .map(|(nfa, set)| nfa.step(set, character))
                .collect();
            if dead(&next) {
                continue;
            }
            let state = (next, next_valid);
            if !seen.contains(&state) {
                if seen.len() >= budget {
                    return None;
                }
                seen.insert(state.clone());
                queue.push_back(state);
            }
        }
    }
    Some(false)
}
