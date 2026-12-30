// SPDX-License-Identifier: Apache-2.0
//! Bounded declarative Chef Infra recipe (`docker_container` / `podman_container`)
//! reader and cleanroom-validated Ruby DSL emitter.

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

const FORBIDDEN_RESOURCES: &[&str] = &[
    "ruby_block",
    "bash",
    "execute",
    "script",
    "csh",
    "ksh",
    "perl",
    "python",
    "powershell_script",
    "batch",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Sym(String),
    Str(String),
    Int(i64),
    Bool(bool),
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Comma,
    FatArrow,
    Newline,
}

fn check_forbidden_ruby_constructs(text: &str) -> Result<()> {
    for raw in text.lines() {
        let code = raw.split('#').next().unwrap_or(raw);
        if code.contains('`')
            || code.contains("%x")
            || code.contains("Kernel.")
            || code.contains("IO.")
            || code.contains("File.")
            || code.contains("Dir.")
            || code.contains("Open3")
            || code.contains("ENV[")
            || code.contains("eval(")
            || code.contains("eval ")
            || code.contains("instance_eval")
            || code.contains("class_eval")
            || code.contains("send(")
            || code.contains("__send__")
            || code.contains("system(")
            || code.contains("system ")
            || code.contains("spawn(")
        {
            return Err(invalid(
                "imperative_ruby_forbidden",
                "Arbitrary Ruby execution constructs are refused in offline Chef review",
            ));
        }
    }
    Ok(())
}

fn tokenize_chef(text: &str, mut mark: impl FnMut(Range<usize>)) -> Result<Vec<Tok>> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        require(
            out.len() < MAX_TOKENS,
            "invalid_encoding_or_structure",
            "Chef recipe exceeds token bound",
        )?;
        let start = i;
        let b = bytes[i];
        if b == b'\n' {
            out.push(Tok::Newline);
            i += 1;
            mark(start..i);
            continue;
        }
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
        if b == b'=' && bytes.get(i + 1) == Some(&b'>') {
            out.push(Tok::FatArrow);
            i += 2;
            mark(start..i);
            continue;
        }
        match b {
            b'[' => {
                out.push(Tok::LBracket);
                i += 1;
            }
            b']' => {
                out.push(Tok::RBracket);
                i += 1;
            }
            b'{' => {
                out.push(Tok::LBrace);
                i += 1;
            }
            b'}' => {
                out.push(Tok::RBrace);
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
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b':' => {
                i += 1;
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let sym = text
                    .get(start..i)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        invalid(
                            "invalid_encoding_or_structure",
                            "Invalid Ruby symbol in Chef recipe",
                        )
                    })?;
                out.push(Tok::Sym(sym.to_owned()));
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
                            invalid("invalid_encoding_or_structure", "Unterminated Ruby escape")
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
                    "Unterminated string literal in Chef recipe",
                )?;
                if quote == b'"' && s.contains("#{") {
                    return Err(invalid(
                        "imperative_ruby_forbidden",
                        "Ruby string interpolation is refused in offline Chef review",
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
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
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
                    "imperative_ruby_forbidden",
                    "Unsupported Ruby syntax in offline declarative Chef recipe",
                ));
            }
        }
        mark(start..i);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum CVal {
    Str(String),
    Sym(String),
    Int(i64),
    Bool(bool),
    List(Vec<CVal>),
    Hash(BTreeMap<String, CVal>),
}

struct CResource {
    kind: String,
    name: String,
    props: Vec<(String, Vec<CVal>)>,
    fields: Fields,
}

struct CParser<'a> {
    toks: &'a [Tok],
    spans: &'a [Range<usize>],
    pos: usize,
}

impl<'a> CParser<'a> {
    fn skip_newlines(&mut self) {
        while matches!(self.toks.get(self.pos), Some(Tok::Newline)) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn property_args(&mut self, prop: &str, fields: &mut Fields) -> Result<Vec<CVal>> {
        let mut args = Vec::new();
        let has_parens = matches!(self.peek(), Some(Tok::LParen));
        if has_parens {
            self.pos += 1;
        }
        while let Some(t) = self.peek() {
            if has_parens && matches!(t, Tok::RParen) {
                self.pos += 1;
                break;
            }
            if !has_parens && matches!(t, Tok::Newline) {
                break;
            }
            args.push(self.parse_val(0, Some((prop, fields)))?);
            if matches!(self.peek(), Some(Tok::Comma)) {
                self.pos += 1;
                if has_parens {
                    self.skip_newlines();
                }
            } else {
                if has_parens {
                    self.skip_newlines();
                    require(
                        matches!(self.next(), Some(Tok::RParen)),
                        "invalid_encoding_or_structure",
                        "Expected ')' closing Chef property arguments",
                    )?;
                }
                break;
            }
        }
        Ok(args)
    }

    fn parse_recipe(&mut self) -> Result<Vec<CResource>> {
        let mut resources = Vec::new();
        loop {
            self.skip_newlines();
            let Some(tok) = self.peek() else {
                break;
            };
            let Tok::Ident(kind) = tok else {
                return Err(invalid(
                    "invalid_encoding_or_structure",
                    "Expected Chef resource declaration",
                ));
            };
            let kind = kind.clone();
            self.pos += 1;
            if FORBIDDEN_RESOURCES.contains(&kind.as_str()) {
                return Err(invalid(
                    "imperative_exec_forbidden",
                    "Imperative Chef resources (ruby_block/execute/bash/script) are refused",
                ));
            }
            let name = match self.next() {
                Some(Tok::Str(s)) => s.clone(),
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Expected string resource name in Chef recipe",
                    ));
                }
            };
            require(
                matches!(self.next(), Some(Tok::Ident(w)) if w == "do"),
                "invalid_encoding_or_structure",
                "Expected 'do' to open Chef resource block",
            )?;
            let mut fields = Fields::default();
            let mut props = Vec::new();
            loop {
                self.skip_newlines();
                match self.peek() {
                    Some(Tok::Ident(w)) if w == "end" => {
                        self.pos += 1;
                        break;
                    }
                    Some(Tok::Ident(prop)) => {
                        let prop = prop.clone();
                        self.pos += 1;
                        let first = self.pos;
                        let args = self.property_args(&prop, &mut fields)?;
                        require(
                            props.len() < MAX_LIST_ITEMS,
                            "arguments_shape",
                            "Too many properties in Chef resource",
                        )?;
                        if !matches!(args.first(), Some(CVal::Hash(_))) {
                            fields.tokens(&prop, self.spans, first..self.pos);
                        }
                        props.push((prop, args));
                    }
                    _ => {
                        return Err(invalid(
                            "invalid_encoding_or_structure",
                            "Expected property or 'end' inside Chef resource block",
                        ));
                    }
                }
            }
            require(
                resources.len() < MAX_SERVICES * 2,
                "services_count",
                "Too many Chef resources",
            )?;
            resources.push(CResource {
                kind,
                name,
                props,
                fields,
            });
        }
        Ok(resources)
    }

    // Keep hash members separate. An environment value can itself spell
    // another member's KEY=VALUE assignment.
    fn parse_hash(
        &mut self,
        depth: usize,
        mut attribute: Option<(&str, &mut Fields)>,
    ) -> Result<CVal> {
        let mut map = BTreeMap::new();
        loop {
            self.skip_newlines();
            if matches!(self.peek(), Some(Tok::RBrace)) {
                self.pos += 1;
                return Ok(CVal::Hash(map));
            }
            let key = match self.next() {
                Some(Tok::Str(s) | Tok::Sym(s) | Tok::Ident(s)) => s.clone(),
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Expected key in Chef hash",
                    ));
                }
            };
            require(
                matches!(self.next(), Some(Tok::FatArrow)),
                "invalid_encoding_or_structure",
                "Expected '=>' in Chef hash",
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
                "Duplicate key in Chef hash",
            )?;
            map.insert(key, val);
            self.skip_newlines();
            if matches!(self.peek(), Some(Tok::Comma)) {
                self.pos += 1;
            }
        }
    }

    fn parse_val(&mut self, depth: usize, attribute: Option<(&str, &mut Fields)>) -> Result<CVal> {
        require(
            depth <= MAX_DEPTH,
            "invalid_encoding_or_structure",
            "Chef value nesting depth exceeded",
        )?;
        match self.next() {
            Some(Tok::Str(s)) => Ok(CVal::Str(s.clone())),
            Some(Tok::Sym(s)) => Ok(CVal::Sym(s.clone())),
            Some(Tok::Int(n)) => Ok(CVal::Int(*n)),
            Some(Tok::Bool(b)) => Ok(CVal::Bool(*b)),
            Some(Tok::LParen) => {
                self.skip_newlines();
                let v = self.parse_val(depth + 1, attribute)?;
                self.skip_newlines();
                require(
                    matches!(self.next(), Some(Tok::RParen)),
                    "invalid_encoding_or_structure",
                    "Expected ')' in Chef expression",
                )?;
                Ok(v)
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                loop {
                    self.skip_newlines();
                    if matches!(self.peek(), Some(Tok::RBracket)) {
                        self.pos += 1;
                        return Ok(CVal::List(items));
                    }
                    require(
                        items.len() < MAX_LIST_ITEMS,
                        "arguments_shape",
                        "Chef array exceeds maximum length",
                    )?;
                    items.push(self.parse_val(depth + 1, None)?);
                    self.skip_newlines();
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.pos += 1;
                    }
                }
            }
            Some(Tok::LBrace) => self.parse_hash(depth, attribute),
            _ => Err(invalid(
                "invalid_encoding_or_structure",
                "Unexpected token in Chef property value",
            )),
        }
    }
}

fn cval_str(v: &CVal) -> Option<&str> {
    match v {
        CVal::Str(s) | CVal::Sym(s) => Some(s.as_str()),
        _ => None,
    }
}

fn cval_str_or_list(v: &CVal, code: &'static str) -> Result<Vec<String>> {
    match v {
        CVal::Str(s) => split_shell_words(s),
        CVal::List(items) => items
            .iter()
            .map(|i| {
                cval_str(i)
                    .map(str::to_owned)
                    .ok_or_else(|| invalid(code, "Expected string array in Chef property"))
            })
            .collect(),
        _ => Err(invalid(code, "Expected string or array in Chef property")),
    }
}

fn extract_chef_target(target: &str) -> Option<String> {
    let start = target.find('[')? + 1;
    let end = target.rfind(']')?;
    (start < end).then(|| target[start..end].to_owned())
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: parses declarative Chef docker_container / podman_container resources"
)]
pub(super) fn parse_chef(
    input: &[u8],
    mut locations: Option<&mut Locations>,
) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let text = std::str::from_utf8(input)
        .map_err(|_err| invalid("invalid_encoding_or_structure", "Chef recipe must be UTF-8"))?;
    check_forbidden_ruby_constructs(text)?;
    let mut spans = Vec::new();
    let toks = tokenize_chef(text, |span| {
        if locations.is_some() {
            spans.push(span);
        }
    })?;
    let mut parser = CParser {
        toks: &toks,
        spans: &spans,
        pos: 0,
    };
    let resources = parser.parse_recipe()?;

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();
    let mut notify_edges: Vec<(String, String)> = Vec::new();

    for res in &resources {
        if !matches!(res.kind.as_str(), "docker_container" | "podman_container") {
            continue;
        }
        require(
            services.len() < MAX_SERVICES,
            "services_count",
            "Supply at most 64 Chef container resources",
        )?;
        let svc_id = res.name.as_str();
        screen.validate_service_id(svc_id)?;
        if let Some(dest) = &mut locations {
            dest.insert(svc_id.to_owned(), res.fields.clone());
        }

        let mut image: Option<String> = None;
        let mut repo: Option<String> = None;
        let mut tag: Option<String> = None;
        let mut entrypoint = None;
        let mut args = Vec::new();
        let mut working_dir = None;
        let mut user = None;
        let mut env = BTreeMap::new();
        let mut env_files = Vec::new();
        let mut svc_secrets = Vec::new();
        let mut ports = Vec::new();
        let mut mounts = Vec::new();
        let mut read_only_rootfs = false;
        let mut no_new_privileges = false;
        let mut cap_drop = Vec::new();
        let mut limits = ResourceLimits::default();
        let mut healthcheck = None;
        let mut restart = RestartPolicy::No;
        let mut depends_on = Vec::new();

        for (prop, vals) in &res.props {
            let first = vals.first();
            match prop.as_str() {
                "image" => {
                    if let Some(s) = first.and_then(cval_str) {
                        image = Some(s.to_owned());
                    }
                }
                "repo" => {
                    if let Some(s) = first.and_then(cval_str) {
                        repo = Some(s.to_owned());
                    }
                }
                "tag" => {
                    if let Some(s) = first.and_then(cval_str) {
                        tag = Some(s.to_owned());
                    }
                }
                "entrypoint" => {
                    if let Some(v) = first {
                        let list = cval_str_or_list(v, "invalid_entrypoint")?;
                        for item in &list {
                            screen.screen_literal_value(item)?;
                        }
                        entrypoint = Some(list);
                    }
                }
                "command" => {
                    if let Some(v) = first {
                        let list = cval_str_or_list(v, "arguments_shape")?;
                        for item in &list {
                            screen.screen_literal_value(item)?;
                        }
                        args = list;
                    }
                }
                "working_dir" | "workdir" => {
                    if let Some(s) = first.and_then(cval_str) {
                        require(
                            s.starts_with('/') && s.len() <= 256,
                            "invalid_working_dir",
                            "working_dir must be an absolute path",
                        )?;
                        screen.screen_literal_value(s)?;
                        working_dir = Some(s.to_owned());
                    }
                }
                "user" => {
                    if let Some(v) = first {
                        let s = match v {
                            CVal::Str(s) => s.clone(),
                            CVal::Int(n) => n.to_string(),
                            _ => {
                                return Err(invalid("invalid_user", "user must be string or int"));
                            }
                        };
                        user = Some(parse_user_str(&s, screen)?);
                    }
                }
                "env" => {
                    if let Some(v) = first {
                        match v {
                            CVal::Hash(map) => {
                                for (k, val) in map {
                                    let s = match val {
                                        CVal::Str(s) => s.clone(),
                                        CVal::Int(n) => n.to_string(),
                                        CVal::Bool(b) => b.to_string(),
                                        _ => {
                                            return Err(invalid(
                                                "invalid_env_value",
                                                "Chef env values must be scalars",
                                            ));
                                        }
                                    };
                                    screen.screen_literal_env(k, &s)?;
                                    env.insert(k.clone(), EnvSource::Literal { value: s });
                                }
                            }
                            CVal::List(items) => {
                                for item in items {
                                    let entry = cval_str(item).ok_or_else(|| {
                                        invalid(
                                            "invalid_env_value",
                                            "Chef env entries must be strings",
                                        )
                                    })?;
                                    let (k, val) = entry.split_once('=').ok_or_else(|| {
                                        invalid("environment_pair", "Supply KEY=VALUE env entries")
                                    })?;
                                    screen.screen_literal_env(k, val)?;
                                    env.insert(
                                        k.to_owned(),
                                        EnvSource::Literal {
                                            value: val.to_owned(),
                                        },
                                    );
                                }
                            }
                            _ => {
                                return Err(invalid(
                                    "environment_map",
                                    "Chef env must be a KEY=VALUE array or hash",
                                ));
                            }
                        }
                    }
                }
                "env_file" => {
                    if let Some(v) = first {
                        for f in cval_str_or_list(v, "invalid_env_file")? {
                            screen.screen_handle_name(&f)?;
                            env_files.push(f);
                        }
                    }
                }
                "secrets" => {
                    if let Some(v) = first {
                        for s in cval_str_or_list(v, "invalid_handle")? {
                            screen.screen_handle_name(&s)?;
                            secret_handles.insert(s.clone());
                            svc_secrets.push(s);
                        }
                    }
                }
                "port" | "ports" => {
                    if let Some(v) = first {
                        for p in cval_str_or_list(v, "invalid_port")? {
                            ports.push(parse_port_short(&p)?);
                        }
                    }
                }
                "volumes" | "binds" => {
                    if let Some(v) = first {
                        for m in cval_str_or_list(v, "invalid_mount")? {
                            screen.screen_literal_value(&m)?;
                            let parsed = parse_volume_short(&m, &named_volumes)?;
                            if parsed.kind == MountKind::Volume
                                && let Some(src) = &parsed.source
                            {
                                named_volumes.insert(src.clone());
                            }
                            mounts.push(parsed);
                        }
                    }
                }
                "tmpfs" => {
                    if let Some(v) = first {
                        for t in cval_str_or_list(v, "invalid_mount")? {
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
                }
                "read_only" => {
                    read_only_rootfs = matches!(first, Some(CVal::Bool(true)));
                }
                "security_opt" => {
                    if let Some(v) = first {
                        for opt in cval_str_or_list(v, "invalid_security_opt")? {
                            screen.screen_literal_value(&opt)?;
                            if opt.starts_with("no-new-privileges") {
                                no_new_privileges = true;
                            }
                        }
                    }
                }
                "cap_drop" => {
                    if let Some(v) = first {
                        for c in cval_str_or_list(v, "invalid_capability")? {
                            screen.screen_literal_value(&c)?;
                            cap_drop.push(c);
                        }
                    }
                }
                "cpus" => {
                    if let Some(v) = first {
                        let s = match v {
                            CVal::Str(s) => s.clone(),
                            CVal::Int(n) => n.to_string(),
                            _ => {
                                return Err(invalid("invalid_limit", "cpus must be string or int"));
                            }
                        };
                        screen.screen_literal_value(&s)?;
                        limits.cpus = Some(s);
                    }
                }
                "memory" => {
                    if let Some(v) = first {
                        let s = match v {
                            CVal::Str(s) => s.clone(),
                            CVal::Int(n) => n.to_string(),
                            _ => {
                                return Err(invalid(
                                    "invalid_limit",
                                    "memory must be string or int",
                                ));
                            }
                        };
                        screen.screen_literal_value(&s)?;
                        limits.memory = Some(s);
                    }
                }
                "healthcheck" => {
                    if let Some(CVal::Hash(map)) = first {
                        let test_val = map.get("test").ok_or_else(|| {
                            invalid("invalid_healthcheck", "Chef healthcheck requires test")
                        })?;
                        let list = cval_str_or_list(test_val, "invalid_healthcheck")?;
                        let action = parse_healthcheck_test(&list, screen)?;
                        let interval = map.get("interval").and_then(cval_str).map(str::to_owned);
                        let timeout = map.get("timeout").and_then(cval_str).map(str::to_owned);
                        let retries = map.get("retries").and_then(|v| match v {
                            CVal::Int(n) => u32::try_from(*n).ok(),
                            _ => None,
                        });
                        let start_period = map
                            .get("start_period")
                            .and_then(cval_str)
                            .map(str::to_owned);
                        healthcheck = Some(Healthcheck {
                            action,
                            interval,
                            timeout,
                            retries,
                            start_period,
                        });
                    } else if let Some(CVal::Str(s)) = first {
                        let words = split_shell_words(s)?;
                        for w in &words {
                            screen.screen_literal_value(w)?;
                        }
                        healthcheck = Some(Healthcheck {
                            action: ProbeAction::Exec { command: words },
                            interval: None,
                            timeout: None,
                            retries: None,
                            start_period: None,
                        });
                    }
                }
                "restart_policy" => {
                    if let Some(s) = first.and_then(cval_str) {
                        restart = RestartPolicy::from_compose(s)?;
                    }
                }
                "labels" => {
                    if let Some(CVal::Hash(map)) = first {
                        for (lk, lv) in map {
                            let vs = cval_str(lv).unwrap_or_default();
                            if lk == "io.critx.depends-on" {
                                depends_on.extend(parse_depends_on_label(vs, screen)?);
                            } else {
                                screen.screen_literal_value(lk)?;
                                screen.screen_literal_value(vs)?;
                            }
                        }
                    }
                }
                "subscribes" => {
                    if let Some(target) = vals.get(1).and_then(cval_str)
                        && let Some(provider) = extract_chef_target(target)
                        && !depends_on.iter().any(|d| d.service == provider)
                    {
                        depends_on.push(DependencySpec {
                            service: provider,
                            condition: DependencyCondition::ServiceStarted,
                        });
                    }
                }
                "notifies" => {
                    if let Some(target) = vals.get(1).and_then(cval_str)
                        && let Some(consumer) = extract_chef_target(target)
                    {
                        notify_edges.push((svc_id.to_owned(), consumer));
                    }
                }
                "action" => {}
                _ => {}
            }
        }

        let resolved_image = match (image, repo, tag) {
            (Some(img), _, _) => img,
            (None, Some(r), Some(t)) if t.starts_with("sha256:") => format!("{r}@{t}"),
            (None, Some(r), Some(t)) => format!("{r}:{t}"),
            (None, Some(r), None) => r,
            (None, None, _) => {
                return Err(invalid(
                    "image_type_or_length",
                    "Chef container resource requires image or repo+tag",
                ));
            }
        };
        screen.validate_image(&resolved_image)?;

        depends_on.sort();
        depends_on.dedup();
        require(
            !services.contains_key(svc_id),
            "duplicate_service",
            "Duplicate Chef container resource name",
        )?;
        services.insert(
            svc_id.to_owned(),
            ServiceSpec {
                id: svc_id.to_owned(),
                image: resolved_image,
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
                limits,
                update: None,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    require(
        !services.is_empty(),
        "services_count",
        "Chef recipe must declare at least one docker_container or podman_container resource",
    )?;

    for (provider, consumer) in notify_edges {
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

fn ruby_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

fn ruby_list(items: &[String]) -> String {
    let inner = items
        .iter()
        .map(|s| ruby_quote(s))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits canonical declarative Ruby Chef recipe validated by ruby -c and ChefCleanroom"
)]
pub(super) fn emit_chef(spec: &WorkloadSpec) -> Vec<u8> {
    let ordered = order_services_topologically(&spec.services);
    let mut out = String::from("# frozen_string_literal: true\n");
    for svc in ordered {
        let _ = writeln!(out, "\ndocker_container {} do", ruby_quote(&svc.id));
        let _ = writeln!(out, "  image {}", ruby_quote(&svc.image));
        if let Some(ep) = &svc.entrypoint {
            let _ = writeln!(out, "  entrypoint {}", ruby_list(ep));
        }
        if !svc.args.is_empty() {
            let _ = writeln!(out, "  command {}", ruby_list(&svc.args));
        }
        if let Some(wd) = &svc.working_dir {
            let _ = writeln!(out, "  working_dir {}", ruby_quote(wd));
        }
        if let Some(u) = svc.user.as_ref().and_then(format_user_spec) {
            let _ = writeln!(out, "  user {}", ruby_quote(&u));
        }
        let lit_env: Vec<String> = svc
            .env
            .iter()
            .filter_map(|(k, v)| match v {
                EnvSource::Literal { value } => Some(format!("{k}={value}")),
                _ => None,
            })
            .collect();
        if !lit_env.is_empty() {
            let _ = writeln!(out, "  env {}", ruby_list(&lit_env));
        }
        if !svc.env_files.is_empty() {
            let _ = writeln!(out, "  env_file {}", ruby_list(&svc.env_files));
        }
        if !svc.secret_handles.is_empty() {
            let _ = writeln!(out, "  secrets {}", ruby_list(&svc.secret_handles));
        }
        if !svc.ports.is_empty() {
            let ps: Vec<String> = svc.ports.iter().map(format_port_short).collect();
            let _ = writeln!(out, "  port {}", ruby_list(&ps));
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
            let _ = writeln!(out, "  volumes {}", ruby_list(&non_tmpfs));
        }
        let tmpfs: Vec<String> = svc
            .mounts
            .iter()
            .filter(|m| m.kind == MountKind::Tmpfs)
            .map(|m| m.target.clone())
            .collect();
        if !tmpfs.is_empty() {
            let _ = writeln!(out, "  tmpfs {}", ruby_list(&tmpfs));
        }
        if svc.read_only_rootfs {
            out.push_str("  read_only true\n");
        }
        if svc.no_new_privileges {
            out.push_str("  security_opt ['no-new-privileges:true']\n");
        }
        if !svc.cap_drop.is_empty() {
            let _ = writeln!(out, "  cap_drop {}", ruby_list(&svc.cap_drop));
        }
        if let Some(cpus) = &svc.limits.cpus {
            let _ = writeln!(out, "  cpus {}", ruby_quote(cpus));
        }
        if let Some(mem) = &svc.limits.memory {
            let _ = writeln!(out, "  memory {}", ruby_quote(mem));
        }
        if let Some(hc) = &svc.healthcheck {
            let mut hfields = vec![format!(
                "'test' => {}",
                ruby_list(&healthcheck_test_array(hc))
            )];
            if let Some(iv) = &hc.interval {
                hfields.push(format!("'interval' => {}", ruby_quote(iv)));
            }
            if let Some(to) = &hc.timeout {
                hfields.push(format!("'timeout' => {}", ruby_quote(to)));
            }
            if let Some(rt) = hc.retries {
                hfields.push(format!("'retries' => {rt}"));
            }
            if let Some(sp) = &hc.start_period {
                hfields.push(format!("'start_period' => {}", ruby_quote(sp)));
            }
            let _ = writeln!(out, "  healthcheck({{ {} }})", hfields.join(", "));
        }
        let _ = writeln!(
            out,
            "  restart_policy {}",
            ruby_quote(svc.restart.as_compose())
        );
        let mut lfields = vec![format!("'io.critx.workload' => {}", ruby_quote(&svc.id))];
        if !svc.depends_on.is_empty() {
            lfields.push(format!(
                "'io.critx.depends-on' => {}",
                ruby_quote(&format_depends_on_label(&svc.depends_on))
            ));
        }
        let _ = writeln!(out, "  labels({{ {} }})", lfields.join(", "));
        for dep in &svc.depends_on {
            let _ = writeln!(
                out,
                "  subscribes :restart, {}, :delayed",
                ruby_quote(&format!("docker_container[{}]", dep.service))
            );
        }
        out.push_str("  action :run\nend\n");
    }
    out.into_bytes()
}
