// SPDX-License-Identifier: Apache-2.0
//! Bounded Puppet 8 manifest (`podman::container`, `docker::run`, `docker::container`)
//! reader and canonical emitter.

use super::trace::{Fields, Locations};
use super::{
    DependencyCondition, DependencySpec, EnvSource, Healthcheck, MAX_LIST_ITEMS, MAX_SERVICES,
    MountKind, MountSpec, ProbeAction, ResourceLimits, RestartPolicy, ServiceSpec, WorkloadSpec,
    format_depends_on_label, format_port_short, format_user_spec, healthcheck_test_array, invalid,
    order_services_topologically, parse_depends_on_label, parse_healthcheck_test, parse_port_short,
    parse_user_str, parse_volume_short, require, screens, split_shell_words,
};
use regen_core::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;

const MAX_TOKENS: usize = 32_768;
const MAX_DEPTH: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Str(String),
    Int(i64),
    Bool(bool),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Colon,
    Comma,
    Semicolon,
    FatArrow,
    Arrow,
    TildeArrow,
}

fn tokenize_puppet(text: &str, mut mark: impl FnMut(Range<usize>)) -> Result<Vec<Tok>> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        require(
            out.len() < MAX_TOKENS,
            "invalid_encoding_or_structure",
            "Puppet manifest exceeds token bound",
        )?;
        let start = i;
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            require(
                closed,
                "invalid_encoding_or_structure",
                "Unterminated block comment in Puppet manifest",
            )?;
            continue;
        }
        if b == b'=' && bytes.get(i + 1) == Some(&b'>') {
            out.push(Tok::FatArrow);
            i += 2;
            mark(start..i);
            continue;
        }
        if b == b'-' && bytes.get(i + 1) == Some(&b'>') {
            out.push(Tok::Arrow);
            i += 2;
            mark(start..i);
            continue;
        }
        if b == b'~' && bytes.get(i + 1) == Some(&b'>') {
            out.push(Tok::TildeArrow);
            i += 2;
            mark(start..i);
            continue;
        }
        match b {
            b'{' => {
                out.push(Tok::LBrace);
                i += 1;
            }
            b'}' => {
                out.push(Tok::RBrace);
                i += 1;
            }
            b'[' => {
                out.push(Tok::LBracket);
                i += 1;
            }
            b']' => {
                out.push(Tok::RBracket);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b';' => {
                out.push(Tok::Semicolon);
                i += 1;
            }
            b'\'' | b'"' => {
                let quote = b;
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    let ch = bytes[i];
                    if ch == quote {
                        i += 1;
                        closed = true;
                        break;
                    }
                    if ch == b'\\' {
                        i += 1;
                        let esc = *bytes.get(i).ok_or_else(|| {
                            invalid(
                                "invalid_encoding_or_structure",
                                "Unterminated Puppet escape",
                            )
                        })?;
                        if quote == b'\'' {
                            match esc {
                                b'\'' => s.push('\''),
                                b'\\' => s.push('\\'),
                                other => {
                                    s.push('\\');
                                    s.push(other as char);
                                }
                            }
                        } else {
                            match esc {
                                b'"' => s.push('"'),
                                b'\\' => s.push('\\'),
                                b'n' => s.push('\n'),
                                b'r' => s.push('\r'),
                                b't' => s.push('\t'),
                                other => s.push(other as char),
                            }
                        }
                        i += 1;
                    } else if ch < 0x80 {
                        s.push(ch as char);
                        i += 1;
                    } else {
                        let rest = text.get(i..).ok_or_else(|| {
                            invalid("invalid_encoding_or_structure", "Invalid UTF-8")
                        })?;
                        let c = rest.chars().next().ok_or_else(|| {
                            invalid("invalid_encoding_or_structure", "Invalid UTF-8")
                        })?;
                        s.push(c);
                        i += c.len_utf8();
                    }
                }
                require(
                    closed,
                    "invalid_encoding_or_structure",
                    "Unterminated string literal in Puppet manifest",
                )?;
                if quote == b'"' && (s.contains("${") || s.contains("$::")) {
                    return Err(invalid(
                        "unrendered_template_forbidden",
                        "Puppet variable interpolation is refused in offline review",
                    ));
                }
                out.push(Tok::Str(s));
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let raw = text
                    .get(start..i)
                    .ok_or_else(|| invalid("invalid_encoding_or_structure", "Invalid integer"))?;
                let parsed = raw.parse::<i64>().map_err(|_e| {
                    invalid("invalid_encoding_or_structure", "Integer out of range")
                })?;
                out.push(Tok::Int(parsed));
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < bytes.len() {
                    let cur = bytes[i];
                    if cur.is_ascii_alphanumeric() || matches!(cur, b'_' | b'-') {
                        i += 1;
                    } else if cur == b':' && bytes.get(i + 1) == Some(&b':') {
                        i += 2;
                    } else {
                        break;
                    }
                }
                let ident = text.get(start..i).ok_or_else(|| {
                    invalid("invalid_encoding_or_structure", "Invalid identifier")
                })?;
                match ident {
                    "true" => out.push(Tok::Bool(true)),
                    "false" => out.push(Tok::Bool(false)),
                    _ => out.push(Tok::Ident(ident.to_owned())),
                }
            }
            _ => {
                return Err(invalid(
                    "invalid_encoding_or_structure",
                    "Unsupported syntax token in offline Puppet subset",
                ));
            }
        }
        mark(start..i);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum PVal {
    Str(String),
    Int(i64),
    Bool(bool),
    List(Vec<PVal>),
    Hash(BTreeMap<String, PVal>),
    ResRef { _kind: String, title: String },
}

#[derive(Debug)]
struct PResource {
    fields: Fields,
    kind: String,
    title: String,
    attrs: BTreeMap<String, PVal>,
}

struct PParser<'a> {
    toks: &'a [Tok],
    spans: &'a [Range<usize>],
    pos: usize,
    resources: Vec<PResource>,
    chain_edges: Vec<(String, String)>,
}

impl<'a> PParser<'a> {
    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn parse_statements(&mut self, stop_rbrace: bool, depth: usize) -> Result<()> {
        require(
            depth <= MAX_DEPTH,
            "invalid_encoding_or_structure",
            "Puppet manifest nesting exceeded",
        )?;
        let mut last_title: Option<String> = None;
        while let Some(tok) = self.peek() {
            if stop_rbrace && matches!(tok, Tok::RBrace) {
                self.pos += 1;
                return Ok(());
            }
            if matches!(tok, Tok::Arrow | Tok::TildeArrow) {
                self.pos += 1;
                let prev = last_title.clone();
                let next_title = self.parse_single_statement(depth)?;
                if let (Some(provider), Some(consumer)) = (prev, next_title.clone()) {
                    self.chain_edges.push((provider, consumer));
                }
                last_title = next_title;
                continue;
            }
            last_title = self.parse_single_statement(depth)?;
        }
        require(
            !stop_rbrace,
            "invalid_encoding_or_structure",
            "Unterminated Puppet block",
        )
    }

    fn parse_single_statement(&mut self, depth: usize) -> Result<Option<String>> {
        let Tok::Ident(word) = self
            .next()
            .ok_or_else(|| invalid("invalid_encoding_or_structure", "Expected Puppet statement"))?
        else {
            return Err(invalid(
                "invalid_encoding_or_structure",
                "Expected Puppet resource or class declaration",
            ));
        };
        if word == "exec" {
            return Err(invalid(
                "imperative_exec_forbidden",
                "Puppet exec resources are refused in offline container review",
            ));
        }
        if word == "generate" || word == "Deferred" {
            return Err(invalid(
                "imperative_exec_forbidden",
                "Puppet host command functions are refused in offline review",
            ));
        }
        if word == "class" || word == "define" || word == "node" {
            // Skip class/define name and optional (...) parameter list.
            let _name = self.next();
            if matches!(self.peek(), Some(Tok::LParen)) {
                self.pos += 1;
                let mut parens = 1usize;
                while parens > 0 {
                    match self.next() {
                        Some(Tok::LParen) => parens += 1,
                        Some(Tok::RParen) => parens -= 1,
                        Some(_) => {}
                        None => {
                            return Err(invalid(
                                "invalid_encoding_or_structure",
                                "Unterminated Puppet parameter list",
                            ));
                        }
                    }
                }
            }
            require(
                matches!(self.next(), Some(Tok::LBrace)),
                "invalid_encoding_or_structure",
                "Expected '{' after Puppet class/define header",
            )?;
            self.parse_statements(true, depth + 1)?;
            return Ok(None);
        }
        // Resource reference chaining: `Podman::Container['db'] -> Podman::Container['api']`
        if matches!(self.peek(), Some(Tok::LBracket)) {
            self.pos += 1;
            let title = match self.next() {
                Some(Tok::Str(s)) => s.clone(),
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Expected string title in Puppet resource reference",
                    ));
                }
            };
            require(
                matches!(self.next(), Some(Tok::RBracket)),
                "invalid_encoding_or_structure",
                "Expected ']' in Puppet resource reference",
            )?;
            return Ok(Some(title));
        }
        // Resource declaration: `podman::container { 'title': attr => val, ... }`
        require(
            matches!(self.next(), Some(Tok::LBrace)),
            "invalid_encoding_or_structure",
            "Expected '{' for Puppet resource declaration",
        )?;
        let mut last_declared = None;
        while let Some(t) = self.peek() {
            if matches!(t, Tok::RBrace) {
                self.pos += 1;
                return Ok(last_declared);
            }
            let title = match self.next() {
                Some(Tok::Str(s)) => s.clone(),
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Expected string resource title in Puppet declaration",
                    ));
                }
            };
            require(
                matches!(self.next(), Some(Tok::Colon)),
                "invalid_encoding_or_structure",
                "Expected ':' after Puppet resource title",
            )?;
            let mut fields = Fields::default();
            let mut attrs = BTreeMap::new();
            while let Some(at) = self.peek() {
                if matches!(at, Tok::RBrace) {
                    break;
                }
                if matches!(at, Tok::Semicolon) {
                    self.pos += 1;
                    break;
                }
                let attr_key = match self.next() {
                    Some(Tok::Ident(k)) => k.clone(),
                    _ => {
                        return Err(invalid(
                            "invalid_encoding_or_structure",
                            "Expected attribute name in Puppet resource",
                        ));
                    }
                };
                require(
                    matches!(self.next(), Some(Tok::FatArrow)),
                    "invalid_encoding_or_structure",
                    "Expected '=>' after Puppet attribute name",
                )?;
                let first = self.pos;
                let val = self.parse_val(depth + 1, Some((&attr_key, &mut fields)))?;
                if !matches!(val, PVal::Hash(_)) {
                    fields.tokens(&attr_key, self.spans, first..self.pos);
                }
                require(
                    !attrs.contains_key(&attr_key),
                    "duplicate_key",
                    "Duplicate attribute in Puppet resource",
                )?;
                attrs.insert(attr_key, val);
                if matches!(self.peek(), Some(Tok::Comma)) {
                    self.pos += 1;
                }
            }
            require(
                self.resources.len() < MAX_SERVICES * 2,
                "services_count",
                "Too many Puppet resources",
            )?;
            last_declared = Some(title.clone());
            self.resources.push(PResource {
                fields,
                kind: word.clone(),
                title,
                attrs,
            });
        }
        Err(invalid(
            "invalid_encoding_or_structure",
            "Unterminated Puppet resource declaration",
        ))
    }

    // Keep hash members separate. An environment value can itself spell
    // another member's KEY=VALUE assignment.
    fn parse_hash(
        &mut self,
        depth: usize,
        mut attribute: Option<(&str, &mut Fields)>,
    ) -> Result<PVal> {
        let mut map = BTreeMap::new();
        while let Some(t) = self.peek() {
            if matches!(t, Tok::RBrace) {
                self.pos += 1;
                return Ok(PVal::Hash(map));
            }
            let key = match self.next() {
                Some(Tok::Str(s) | Tok::Ident(s)) => s.clone(),
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Expected key in Puppet hash",
                    ));
                }
            };
            require(
                matches!(self.next(), Some(Tok::FatArrow)),
                "invalid_encoding_or_structure",
                "Expected '=>' in Puppet hash",
            )?;
            let first = self.pos;
            let val = self.parse_val(depth + 1, None)?;
            if let Some((prefix, fields)) = attribute.as_mut()
                && matches!(*prefix, "env" | "healthcheck")
                && !self.spans.is_empty()
            {
                fields.tokens(&format!("{prefix}.{key}"), self.spans, first..self.pos);
            }
            require(
                !map.contains_key(&key),
                "duplicate_key",
                "Duplicate key in Puppet hash",
            )?;
            map.insert(key, val);
            if matches!(self.peek(), Some(Tok::Comma)) {
                self.pos += 1;
            }
        }
        Err(invalid(
            "invalid_encoding_or_structure",
            "Unterminated Puppet hash",
        ))
    }

    fn parse_val(&mut self, depth: usize, attribute: Option<(&str, &mut Fields)>) -> Result<PVal> {
        require(
            depth <= MAX_DEPTH,
            "invalid_encoding_or_structure",
            "Puppet value nesting depth exceeded",
        )?;
        match self.next() {
            Some(Tok::Str(s)) => Ok(PVal::Str(s.clone())),
            Some(Tok::Int(n)) => Ok(PVal::Int(*n)),
            Some(Tok::Bool(b)) => Ok(PVal::Bool(*b)),
            Some(Tok::Ident(ident)) => {
                if ident == "generate" || ident == "Deferred" {
                    return Err(invalid(
                        "imperative_exec_forbidden",
                        "Puppet imperative functions are refused",
                    ));
                }
                if matches!(self.peek(), Some(Tok::LBracket)) {
                    self.pos += 1;
                    let title = match self.next() {
                        Some(Tok::Str(s)) => s.clone(),
                        _ => {
                            return Err(invalid(
                                "invalid_encoding_or_structure",
                                "Expected resource title in Puppet reference",
                            ));
                        }
                    };
                    require(
                        matches!(self.next(), Some(Tok::RBracket)),
                        "invalid_encoding_or_structure",
                        "Expected ']' in Puppet resource reference",
                    )?;
                    Ok(PVal::ResRef {
                        _kind: ident.clone(),
                        title,
                    })
                } else {
                    Ok(PVal::Str(ident.clone()))
                }
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                while let Some(t) = self.peek() {
                    if matches!(t, Tok::RBracket) {
                        self.pos += 1;
                        return Ok(PVal::List(items));
                    }
                    require(
                        items.len() < MAX_LIST_ITEMS,
                        "arguments_shape",
                        "Puppet array exceeds maximum entry count",
                    )?;
                    items.push(self.parse_val(depth + 1, None)?);
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.pos += 1;
                    }
                }
                Err(invalid(
                    "invalid_encoding_or_structure",
                    "Unterminated Puppet array",
                ))
            }
            Some(Tok::LBrace) => self.parse_hash(depth, attribute),
            _ => Err(invalid(
                "invalid_encoding_or_structure",
                "Unexpected token in Puppet value",
            )),
        }
    }
}

fn pval_str(v: &PVal) -> Option<&str> {
    match v {
        PVal::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn pval_str_or_list(v: &PVal, code: &'static str) -> Result<Vec<String>> {
    match v {
        PVal::Str(s) => split_shell_words(s),
        PVal::List(items) => items
            .iter()
            .map(|i| {
                pval_str(i)
                    .map(str::to_owned)
                    .ok_or_else(|| invalid(code, "Expected strings in Puppet array"))
            })
            .collect(),
        _ => Err(invalid(
            code,
            "Expected string or array in Puppet attribute",
        )),
    }
}

fn pval_refs(v: &PVal) -> Vec<String> {
    match v {
        PVal::ResRef { title, .. } => vec![title.clone()],
        PVal::List(items) => items.iter().flat_map(pval_refs).collect(),
        _ => Vec::new(),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: converts Puppet podman::container / docker::run / docker::container declarations to WorkloadSpec"
)]
pub(super) fn parse_puppet(
    input: &[u8],
    mut locations: Option<&mut Locations>,
) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let text = std::str::from_utf8(input).map_err(|_err| {
        invalid(
            "invalid_encoding_or_structure",
            "Puppet manifest must be UTF-8",
        )
    })?;
    let mut spans = Vec::new();
    let toks = tokenize_puppet(text, |span| {
        if locations.is_some() {
            spans.push(span);
        }
    })?;
    let mut parser = PParser {
        toks: &toks,
        spans: &spans,
        pos: 0,
        resources: Vec::new(),
        chain_edges: Vec::new(),
    };
    parser.parse_statements(false, 0)?;

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();
    let mut notify_edges: Vec<(String, String)> = Vec::new();

    for res in &parser.resources {
        let kind_norm = res.kind.trim_start_matches("::");
        if !matches!(
            kind_norm,
            "podman::container" | "docker::run" | "docker::container"
        ) {
            continue;
        }
        require(
            services.len() < MAX_SERVICES,
            "services_count",
            "Supply at most 64 Puppet container resources",
        )?;
        let svc_id = res
            .attrs
            .get("name")
            .and_then(pval_str)
            .unwrap_or(res.title.as_str());
        screen.validate_service_id(svc_id)?;
        if let Some(dest) = &mut locations {
            dest.insert(svc_id.to_owned(), res.fields.clone());
        }
        let image =
            res.attrs.get("image").and_then(pval_str).ok_or_else(|| {
                invalid("image_type_or_length", "Puppet container requires image")
            })?;
        screen.validate_image(image)?;

        let entrypoint = match res.attrs.get("entrypoint") {
            Some(v) => {
                let list = pval_str_or_list(v, "invalid_entrypoint")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                Some(list)
            }
            None => None,
        };
        let args = match res.attrs.get("command") {
            Some(v) => {
                let list = pval_str_or_list(v, "arguments_shape")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                list
            }
            None => Vec::new(),
        };
        let mut working_dir = match res
            .attrs
            .get("workdir")
            .or_else(|| res.attrs.get("working_dir"))
        {
            Some(PVal::Str(s)) => {
                require(
                    s.starts_with('/') && s.len() <= 256,
                    "invalid_working_dir",
                    "workdir must be an absolute path",
                )?;
                screen.screen_literal_value(s)?;
                Some(s.clone())
            }
            Some(_) => return Err(invalid("invalid_working_dir", "workdir must be a string")),
            None => None,
        };
        let mut user = match res.attrs.get("user").or_else(|| res.attrs.get("username")) {
            Some(PVal::Str(s)) => Some(parse_user_str(s, screen)?),
            Some(PVal::Int(n)) => Some(parse_user_str(&n.to_string(), screen)?),
            Some(_) => return Err(invalid("invalid_user", "user must be a string or integer")),
            None => None,
        };

        let mut env = BTreeMap::new();
        if let Some(env_val) = res.attrs.get("env") {
            match env_val {
                PVal::Hash(map) => {
                    for (k, v) in map {
                        let s = match v {
                            PVal::Str(s) => s.clone(),
                            PVal::Int(n) => n.to_string(),
                            PVal::Bool(b) => b.to_string(),
                            _ => {
                                return Err(invalid(
                                    "invalid_env_value",
                                    "Puppet env values must be scalar literals",
                                ));
                            }
                        };
                        screen.screen_literal_env(k, &s)?;
                        env.insert(k.clone(), EnvSource::Literal { value: s });
                    }
                }
                PVal::List(items) => {
                    for item in items {
                        let entry = pval_str(item).ok_or_else(|| {
                            invalid(
                                "invalid_env_value",
                                "Puppet env list entries must be strings",
                            )
                        })?;
                        let (k, v) = entry.split_once('=').ok_or_else(|| {
                            invalid("environment_pair", "Supply KEY=VALUE entries in env list")
                        })?;
                        screen.screen_literal_env(k, v)?;
                        env.insert(
                            k.to_owned(),
                            EnvSource::Literal {
                                value: v.to_owned(),
                            },
                        );
                    }
                }
                _ => {
                    return Err(invalid(
                        "environment_map",
                        "Puppet env must be a hash or KEY=VALUE array",
                    ));
                }
            }
        }

        let mut env_files = Vec::new();
        if let Some(ef) = res.attrs.get("env_file") {
            for f in pval_str_or_list(ef, "invalid_env_file")? {
                screen.screen_handle_name(&f)?;
                env_files.push(f);
            }
        }

        let mut svc_secrets = Vec::new();
        if let Some(secs) = res.attrs.get("secrets") {
            for s in pval_str_or_list(secs, "invalid_handle")? {
                screen.screen_handle_name(&s)?;
                secret_handles.insert(s.clone());
                svc_secrets.push(s);
            }
        }

        let mut ports = Vec::new();
        if let Some(pv) = res.attrs.get("ports") {
            for p in pval_str_or_list(pv, "invalid_port")? {
                ports.push(parse_port_short(&p)?);
            }
        }

        let mut mounts = Vec::new();
        if let Some(vv) = res.attrs.get("volumes") {
            for v in pval_str_or_list(vv, "invalid_mount")? {
                screen.screen_literal_value(&v)?;
                let m = parse_volume_short(&v, &named_volumes)?;
                if m.kind == MountKind::Volume
                    && let Some(src) = &m.source
                {
                    named_volumes.insert(src.clone());
                }
                mounts.push(m);
            }
        }
        if let Some(tv) = res.attrs.get("tmpfs") {
            for t in pval_str_or_list(tv, "invalid_mount")? {
                let target = t.split(':').next().unwrap_or(&t);
                require(
                    target.starts_with('/'),
                    "invalid_mount",
                    "Tmpfs target must be an absolute path",
                )?;
                screen.screen_literal_value(target)?;
                mounts.push(MountSpec {
                    kind: MountKind::Tmpfs,
                    source: None,
                    target: target.to_owned(),
                    read_only: false,
                });
            }
        }

        let mut read_only_rootfs = matches!(res.attrs.get("read_only"), Some(PVal::Bool(true)));
        let mut no_new_privileges =
            matches!(res.attrs.get("no_new_privileges"), Some(PVal::Bool(true)));
        let mut cap_drop = Vec::new();
        if let Some(cv) = res.attrs.get("cap_drop") {
            for c in pval_str_or_list(cv, "invalid_capability")? {
                screen.screen_literal_value(&c)?;
                cap_drop.push(c);
            }
        }
        let mut cpus = res.attrs.get("cpus").and_then(|v| match v {
            PVal::Str(s) => Some(s.clone()),
            PVal::Int(n) => Some(n.to_string()),
            _ => None,
        });
        let mut memory = res
            .attrs
            .get("memory")
            .or_else(|| res.attrs.get("memory_limit"))
            .and_then(|v| match v {
                PVal::Str(s) => Some(s.clone()),
                PVal::Int(n) => Some(n.to_string()),
                _ => None,
            });
        // Support `docker::run` `extra_parameters` flags for brownfield Puppet migration!
        if let Some(ep) = res.attrs.get("extra_parameters") {
            for flag in pval_str_or_list(ep, "arguments_shape")? {
                screen.screen_literal_value(&flag)?;
                if flag == "--read-only" {
                    read_only_rootfs = true;
                } else if let Some(cap) = flag.strip_prefix("--cap-drop=") {
                    cap_drop.push(cap.to_owned());
                } else if flag.starts_with("--security-opt=no-new-privileges") {
                    no_new_privileges = true;
                } else if let Some(c) = flag.strip_prefix("--cpus=") {
                    cpus = Some(c.to_owned());
                } else if let Some(m) = flag.strip_prefix("--memory=") {
                    memory = Some(m.to_owned());
                } else if let Some(u) = flag.strip_prefix("--user=") {
                    user = Some(parse_user_str(u, screen)?);
                } else if let Some(w) = flag.strip_prefix("--workdir=") {
                    require(
                        w.starts_with('/'),
                        "invalid_working_dir",
                        "workdir must be absolute",
                    )?;
                    working_dir = Some(w.to_owned());
                }
            }
        }
        if let Some(c) = &cpus {
            screen.screen_literal_value(c)?;
        }
        if let Some(m) = &memory {
            screen.screen_literal_value(m)?;
        }

        let healthcheck = match res.attrs.get("healthcheck") {
            Some(PVal::Hash(map)) => {
                let test_val = map.get("test").ok_or_else(|| {
                    invalid("invalid_healthcheck", "Puppet healthcheck requires test")
                })?;
                let list = pval_str_or_list(test_val, "invalid_healthcheck")?;
                let action = parse_healthcheck_test(&list, screen)?;
                let interval = map.get("interval").and_then(pval_str).map(str::to_owned);
                let timeout = map.get("timeout").and_then(pval_str).map(str::to_owned);
                let retries = map.get("retries").and_then(|v| match v {
                    PVal::Int(n) => u32::try_from(*n).ok(),
                    _ => None,
                });
                let start_period = map
                    .get("start_period")
                    .and_then(pval_str)
                    .map(str::to_owned);
                Some(Healthcheck {
                    action,
                    interval,
                    timeout,
                    retries,
                    start_period,
                })
            }
            Some(PVal::Str(s)) => {
                let words = split_shell_words(s)?;
                for w in &words {
                    screen.screen_literal_value(w)?;
                }
                Some(Healthcheck {
                    action: ProbeAction::Exec { command: words },
                    interval: None,
                    timeout: None,
                    retries: None,
                    start_period: None,
                })
            }
            Some(_) => {
                return Err(invalid(
                    "invalid_healthcheck",
                    "Puppet healthcheck must be a hash or command string",
                ));
            }
            None => None,
        };

        let restart = match res.attrs.get("restart").and_then(pval_str) {
            Some(s) => RestartPolicy::from_compose(s)?,
            None => RestartPolicy::No,
        };

        let mut depends_on = Vec::new();
        if let Some(PVal::Hash(labels)) = res.attrs.get("labels") {
            for (lk, lv) in labels {
                let vs = pval_str(lv).unwrap_or_default();
                if lk == "io.critx.depends-on" {
                    depends_on.extend(parse_depends_on_label(vs, screen)?);
                } else {
                    screen.screen_literal_value(lk)?;
                    screen.screen_literal_value(vs)?;
                }
            }
        }
        for key in ["require", "subscribe"] {
            if let Some(rv) = res.attrs.get(key) {
                for dep in pval_refs(rv) {
                    if !depends_on.iter().any(|d| d.service == dep) {
                        depends_on.push(DependencySpec {
                            service: dep,
                            condition: DependencyCondition::ServiceStarted,
                        });
                    }
                }
            }
        }
        if let Some(nv) = res.attrs.get("notify") {
            for target in pval_refs(nv) {
                notify_edges.push((svc_id.to_owned(), target));
            }
        }

        depends_on.sort();
        depends_on.dedup();
        require(
            !services.contains_key(svc_id),
            "duplicate_service",
            "Duplicate Puppet container service name",
        )?;
        services.insert(
            svc_id.to_owned(),
            ServiceSpec {
                id: svc_id.to_owned(),
                image: image.to_owned(),
                entrypoint,
                args,
                working_dir,
                user,
                env,
                env_files,
                ports,
                mounts,
                healthcheck,
                liveness: None,
                restart,
                read_only_rootfs,
                no_new_privileges,
                cap_drop,
                replicas: 1,
                limits: ResourceLimits { cpus, memory },
                update: None,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    require(
        !services.is_empty(),
        "services_count",
        "Puppet manifest must declare at least one podman::container, docker::run, or docker::container resource",
    )?;

    for (provider, consumer) in notify_edges.into_iter().chain(parser.chain_edges) {
        if let Some(svc) = services.get_mut(&consumer)
            && !svc.depends_on.iter().any(|d| d.service == provider)
        {
            svc.depends_on.push(DependencySpec {
                service: provider,
                condition: DependencyCondition::ServiceStarted,
            });
            svc.depends_on.sort();
            svc.depends_on.dedup();
        }
    }

    Ok(WorkloadSpec {
        services: services.into_values().collect(),
        named_volumes,
        networks: BTreeSet::new(),
        config_handles: BTreeMap::new(),
        secret_handles,
    })
}

fn puppet_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

fn puppet_list(items: &[String]) -> String {
    let inner = items
        .iter()
        .map(|s| puppet_quote(s))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits canonical Puppet 8 class manifest with podman::container resources"
)]
pub(super) fn emit_puppet(spec: &WorkloadSpec) -> Vec<u8> {
    let ordered = order_services_topologically(&spec.services);
    let mut out = String::from("class workload_stack {\n");
    for (idx, svc) in ordered.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let _ = writeln!(out, "  podman::container {{ {}:", puppet_quote(&svc.id));
        let mut attrs: Vec<(&str, String)> = Vec::new();
        attrs.push(("image", puppet_quote(&svc.image)));
        if let Some(ep) = &svc.entrypoint {
            attrs.push(("entrypoint", puppet_list(ep)));
        }
        if !svc.args.is_empty() {
            attrs.push(("command", puppet_list(&svc.args)));
        }
        if let Some(wd) = &svc.working_dir {
            attrs.push(("workdir", puppet_quote(wd)));
        }
        if let Some(u) = svc.user.as_ref().and_then(format_user_spec) {
            attrs.push(("user", puppet_quote(&u)));
        }
        let lit_env: Vec<(&String, &String)> = svc
            .env
            .iter()
            .filter_map(|(k, v)| match v {
                EnvSource::Literal { value } => Some((k, value)),
                _ => None,
            })
            .collect();
        if !lit_env.is_empty() {
            let pairs = lit_env
                .iter()
                .map(|(k, v)| format!("{} => {}", puppet_quote(k), puppet_quote(v)))
                .collect::<Vec<_>>()
                .join(", ");
            attrs.push(("env", format!("{{ {pairs} }}")));
        }
        if !svc.env_files.is_empty() {
            attrs.push(("env_file", puppet_list(&svc.env_files)));
        }
        if !svc.secret_handles.is_empty() {
            attrs.push(("secrets", puppet_list(&svc.secret_handles)));
        }
        if !svc.ports.is_empty() {
            let ps: Vec<String> = svc.ports.iter().map(format_port_short).collect();
            attrs.push(("ports", puppet_list(&ps)));
        }
        let non_tmpfs: Vec<String> = svc
            .mounts
            .iter()
            .filter(|m| m.kind != MountKind::Tmpfs)
            .map(|m| {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                format!("{src}:{}{ro}", m.target)
            })
            .collect();
        if !non_tmpfs.is_empty() {
            attrs.push(("volumes", puppet_list(&non_tmpfs)));
        }
        let tmpfs: Vec<String> = svc
            .mounts
            .iter()
            .filter(|m| m.kind == MountKind::Tmpfs)
            .map(|m| m.target.clone())
            .collect();
        if !tmpfs.is_empty() {
            attrs.push(("tmpfs", puppet_list(&tmpfs)));
        }
        if svc.read_only_rootfs {
            attrs.push(("read_only", "true".to_owned()));
        }
        if svc.no_new_privileges {
            attrs.push(("no_new_privileges", "true".to_owned()));
        }
        if !svc.cap_drop.is_empty() {
            attrs.push(("cap_drop", puppet_list(&svc.cap_drop)));
        }
        if let Some(cpus) = &svc.limits.cpus {
            attrs.push(("cpus", puppet_quote(cpus)));
        }
        if let Some(mem) = &svc.limits.memory {
            attrs.push(("memory", puppet_quote(mem)));
        }
        if let Some(hc) = &svc.healthcheck {
            let mut hfields = vec![format!(
                "'test' => {}",
                puppet_list(&healthcheck_test_array(hc))
            )];
            if let Some(iv) = &hc.interval {
                hfields.push(format!("'interval' => {}", puppet_quote(iv)));
            }
            if let Some(to) = &hc.timeout {
                hfields.push(format!("'timeout' => {}", puppet_quote(to)));
            }
            if let Some(rt) = hc.retries {
                hfields.push(format!("'retries' => {rt}"));
            }
            if let Some(sp) = &hc.start_period {
                hfields.push(format!("'start_period' => {}", puppet_quote(sp)));
            }
            attrs.push(("healthcheck", format!("{{ {} }}", hfields.join(", "))));
        }
        attrs.push(("restart", puppet_quote(svc.restart.as_compose())));
        let mut lfields = vec![format!("'io.critx.workload' => {}", puppet_quote(&svc.id))];
        if !svc.depends_on.is_empty() {
            lfields.push(format!(
                "'io.critx.depends-on' => {}",
                puppet_quote(&format_depends_on_label(&svc.depends_on))
            ));
        }
        attrs.push(("labels", format!("{{ {} }}", lfields.join(", "))));
        if !svc.depends_on.is_empty() {
            let refs = svc
                .depends_on
                .iter()
                .map(|d| format!("Podman::Container[{}]", puppet_quote(&d.service)))
                .collect::<Vec<_>>()
                .join(", ");
            attrs.push(("require", format!("[{refs}]")));
        }
        let max_len = attrs.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
        for (k, v) in attrs {
            let pad = " ".repeat(max_len.saturating_sub(k.len()));
            let _ = writeln!(out, "    {k}{pad} => {v},");
        }
        out.push_str("  }\n");
    }
    out.push_str("}\n");
    out.into_bytes()
}
