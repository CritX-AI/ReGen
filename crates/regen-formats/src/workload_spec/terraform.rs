// SPDX-License-Identifier: Apache-2.0
//! Bounded Terraform / OpenTofu HCL2 (and `.tf.json`) reader and `tofu fmt`-exact
//! `kreuzwerker/docker` emitter.

use super::trace::{Fields, Locations};
use super::{
    DependencyCondition, DependencySpec, EnvSource, Healthcheck, MAX_LIST_ITEMS, MAX_SERVICES,
    MountKind, MountSpec, PortMapping, PortScope, ResourceLimits, RestartPolicy, ServiceSpec,
    UpdatePolicy, WorkloadSpec, format_depends_on_label, format_user_spec, healthcheck_test_array,
    invalid, order_services_topologically, parse_depends_on_label, parse_healthcheck_test,
    parse_json_strict, parse_memory_to_mib, parse_user_str, require, screens,
};
use regen_core::Result;
use serde_json::{Map, Value};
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
    Eq,
    Comma,
    Dot,
}

fn tokenize_hcl(text: &str, mut mark: impl FnMut(Range<usize>)) -> Result<Vec<Tok>> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        require(
            out.len() < MAX_TOKENS,
            "invalid_encoding_or_structure",
            "Terraform HCL exceeds token bound",
        )?;
        let start = i;
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments: `# ...`, `// ...`, `/* ... */`
        if b == b'#' || (b == b'/' && bytes.get(i + 1) == Some(&b'/')) {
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
                "Unterminated block comment in Terraform HCL",
            )?;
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
            b'=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'.' => {
                out.push(Tok::Dot);
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    let ch = bytes[i];
                    if ch == b'"' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    if ch == b'\\' {
                        i += 1;
                        let esc = *bytes.get(i).ok_or_else(|| {
                            invalid("invalid_encoding_or_structure", "Unterminated HCL escape")
                        })?;
                        match esc {
                            b'"' => s.push('"'),
                            b'\\' => s.push('\\'),
                            b'n' => s.push('\n'),
                            b'r' => s.push('\r'),
                            b't' => s.push('\t'),
                            other => s.push(other as char),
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
                    "Unterminated string literal in Terraform HCL",
                )?;
                if s.contains("${") || s.contains("%{") {
                    return Err(invalid(
                        "unrendered_template_forbidden",
                        "HCL interpolation expressions are refused in offline Terraform review",
                    ));
                }
                out.push(Tok::Str(s));
            }
            c if c.is_ascii_digit()
                || (c == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) =>
            {
                let start = i;
                if c == b'-' {
                    i += 1;
                }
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
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
                {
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
                    "invalid_encoding_or_structure",
                    "Unsupported syntax token in offline Terraform HCL subset",
                ));
            }
        }
        mark(start..i);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum HclVal {
    Str(String),
    Int(i64),
    Bool(bool),
    Ref(Vec<String>),
    List(Vec<HclVal>),
    Map(BTreeMap<String, HclVal>),
}

#[derive(Debug, Clone)]
struct HclBlock {
    fields: Fields,
    kind: String,
    labels: Vec<String>,
    attrs: BTreeMap<String, HclVal>,
    blocks: Vec<HclBlock>,
}

struct HclParser<'a> {
    toks: &'a [Tok],
    spans: &'a [Range<usize>],
    pos: usize,
}

impl<'a> HclParser<'a> {
    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn parse_top_blocks(&mut self) -> Result<Vec<HclBlock>> {
        let mut blocks = Vec::new();
        while self.peek().is_some() {
            require(
                blocks.len() < MAX_LIST_ITEMS,
                "services_count",
                "Too many top-level Terraform blocks",
            )?;
            blocks.push(self.parse_block(0)?);
        }
        Ok(blocks)
    }

    fn parse_block(&mut self, depth: usize) -> Result<HclBlock> {
        require(
            depth <= MAX_DEPTH,
            "invalid_encoding_or_structure",
            "Terraform HCL nesting depth exceeded",
        )?;
        let kind = match self.next() {
            Some(Tok::Ident(s)) => s.clone(),
            _ => {
                return Err(invalid(
                    "invalid_encoding_or_structure",
                    "Expected Terraform block type identifier",
                ));
            }
        };
        let mut labels = Vec::new();
        while let Some(t) = self.peek() {
            match t {
                Tok::Str(s) => {
                    labels.push(s.clone());
                    self.pos += 1;
                }
                Tok::Ident(s) => {
                    labels.push(s.clone());
                    self.pos += 1;
                }
                Tok::LBrace => break,
                _ => {
                    return Err(invalid(
                        "invalid_encoding_or_structure",
                        "Unexpected token in Terraform block header",
                    ));
                }
            }
        }
        require(
            matches!(self.next(), Some(Tok::LBrace)),
            "invalid_encoding_or_structure",
            "Expected '{' to open Terraform block",
        )?;
        let mut fields = Fields::default();
        let mut attrs = BTreeMap::new();
        let mut blocks = Vec::new();
        while let Some(t) = self.peek() {
            if matches!(t, Tok::RBrace) {
                self.pos += 1;
                return Ok(HclBlock {
                    fields,
                    kind,
                    labels,
                    attrs,
                    blocks,
                });
            }
            let Tok::Ident(key) = t else {
                return Err(invalid(
                    "invalid_encoding_or_structure",
                    "Expected attribute or nested block inside Terraform block",
                ));
            };
            if matches!(self.toks.get(self.pos + 1), Some(Tok::Eq)) {
                let k = key.clone();
                self.pos += 2;
                let first = self.pos;
                let val = self.parse_value(depth + 1)?;
                fields.tokens(&k, self.spans, first..self.pos);
                require(
                    !attrs.contains_key(&k),
                    "duplicate_key",
                    "Duplicate Terraform attribute key in block",
                )?;
                attrs.insert(k, val);
            } else {
                blocks.push(self.parse_block(depth + 1)?);
            }
        }
        Err(invalid(
            "invalid_encoding_or_structure",
            "Unterminated Terraform block",
        ))
    }

    fn parse_value(&mut self, depth: usize) -> Result<HclVal> {
        require(
            depth <= MAX_DEPTH,
            "invalid_encoding_or_structure",
            "Terraform expression nesting depth exceeded",
        )?;
        match self.next() {
            Some(Tok::Str(s)) => Ok(HclVal::Str(s.clone())),
            Some(Tok::Int(n)) => Ok(HclVal::Int(*n)),
            Some(Tok::Bool(b)) => Ok(HclVal::Bool(*b)),
            Some(Tok::Ident(first)) => {
                let mut path = vec![first.clone()];
                while matches!(self.peek(), Some(Tok::Dot)) {
                    self.pos += 1;
                    match self.next() {
                        Some(Tok::Ident(seg)) => path.push(seg.clone()),
                        _ => {
                            return Err(invalid(
                                "invalid_encoding_or_structure",
                                "Expected identifier after '.' in Terraform reference",
                            ));
                        }
                    }
                }
                Ok(HclVal::Ref(path))
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                while let Some(t) = self.peek() {
                    if matches!(t, Tok::RBracket) {
                        self.pos += 1;
                        return Ok(HclVal::List(items));
                    }
                    require(
                        items.len() < MAX_LIST_ITEMS,
                        "arguments_shape",
                        "Terraform list exceeds maximum item count",
                    )?;
                    items.push(self.parse_value(depth + 1)?);
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.pos += 1;
                    }
                }
                Err(invalid(
                    "invalid_encoding_or_structure",
                    "Unterminated Terraform list",
                ))
            }
            Some(Tok::LBrace) => {
                let mut map = BTreeMap::new();
                while let Some(t) = self.peek() {
                    if matches!(t, Tok::RBrace) {
                        self.pos += 1;
                        return Ok(HclVal::Map(map));
                    }
                    let key = match self.next() {
                        Some(Tok::Ident(k) | Tok::Str(k)) => k.clone(),
                        _ => {
                            return Err(invalid(
                                "invalid_encoding_or_structure",
                                "Expected key in Terraform object literal",
                            ));
                        }
                    };
                    require(
                        matches!(self.next(), Some(Tok::Eq)),
                        "invalid_encoding_or_structure",
                        "Expected '=' in Terraform object literal",
                    )?;
                    let val = self.parse_value(depth + 1)?;
                    require(
                        !map.contains_key(&key),
                        "duplicate_key",
                        "Duplicate key in Terraform object literal",
                    )?;
                    map.insert(key, val);
                    if matches!(self.peek(), Some(Tok::Comma)) {
                        self.pos += 1;
                    }
                }
                Err(invalid(
                    "invalid_encoding_or_structure",
                    "Unterminated Terraform object literal",
                ))
            }
            _ => Err(invalid(
                "invalid_encoding_or_structure",
                "Unexpected token in Terraform attribute value",
            )),
        }
    }
}

fn hcl_str(val: &HclVal) -> Option<&str> {
    match val {
        HclVal::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn hcl_string_list(val: &HclVal, code: &'static str) -> Result<Vec<String>> {
    match val {
        HclVal::List(items) => items
            .iter()
            .map(|v| {
                hcl_str(v)
                    .map(str::to_owned)
                    .ok_or_else(|| invalid(code, "Expected list of string literals"))
            })
            .collect(),
        _ => Err(invalid(code, "Expected list of strings")),
    }
}

fn check_no_forbidden_blocks(block: &HclBlock) -> Result<()> {
    if block.kind == "provisioner" {
        return Err(invalid(
            "imperative_provisioner_forbidden",
            "Terraform provisioner blocks (local-exec/remote-exec) are refused",
        ));
    }
    if block.kind == "data" && block.labels.first().map(String::as_str) == Some("external") {
        return Err(invalid(
            "external_data_source_forbidden",
            "Terraform external data sources are refused",
        ));
    }
    for child in &block.blocks {
        check_no_forbidden_blocks(child)?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: maps Terraform docker_container / podman_container block into ServiceSpec"
)]
fn parse_tf_container_block(
    block: &HclBlock,
    resource_label: &str,
    named_volumes: &mut BTreeSet<String>,
) -> Result<(ServiceSpec, Vec<String>)> {
    let screen = screens()?;
    let svc_id = block
        .attrs
        .get("name")
        .and_then(hcl_str)
        .unwrap_or(resource_label);
    screen.validate_service_id(svc_id)?;
    let image = block.attrs.get("image").and_then(hcl_str).ok_or_else(|| {
        invalid(
            "image_type_or_length",
            "Terraform container resource requires image",
        )
    })?;
    screen.validate_image(image)?;

    let entrypoint = match block.attrs.get("entrypoint") {
        Some(v) => {
            let list = hcl_string_list(v, "invalid_entrypoint")?;
            for item in &list {
                screen.screen_literal_value(item)?;
            }
            Some(list)
        }
        None => None,
    };
    let args = match block.attrs.get("command") {
        Some(v) => {
            let list = hcl_string_list(v, "arguments_shape")?;
            for item in &list {
                screen.screen_literal_value(item)?;
            }
            list
        }
        None => Vec::new(),
    };
    let working_dir = match block.attrs.get("working_dir") {
        Some(HclVal::Str(s)) => {
            require(
                s.starts_with('/') && s.len() <= 256,
                "invalid_working_dir",
                "working_dir must be an absolute path",
            )?;
            screen.screen_literal_value(s)?;
            Some(s.clone())
        }
        Some(_) => {
            return Err(invalid(
                "invalid_working_dir",
                "working_dir must be a string",
            ));
        }
        None => None,
    };
    let user = match block.attrs.get("user") {
        Some(HclVal::Str(s)) => Some(parse_user_str(s, screen)?),
        Some(HclVal::Int(n)) => Some(parse_user_str(&n.to_string(), screen)?),
        Some(_) => return Err(invalid("invalid_user", "user must be a string or integer")),
        None => None,
    };

    let mut env = BTreeMap::new();
    if let Some(env_val) = block.attrs.get("env") {
        for entry in hcl_string_list(env_val, "invalid_env_value")? {
            let (k, v) = entry.split_once('=').ok_or_else(|| {
                invalid(
                    "environment_pair",
                    "Terraform env entries must be KEY=VALUE",
                )
            })?;
            screen.screen_literal_env(k, v)?;
            require(
                !env.contains_key(k),
                "duplicate_environment",
                "Use each environment variable name once",
            )?;
            env.insert(
                k.to_owned(),
                EnvSource::Literal {
                    value: v.to_owned(),
                },
            );
        }
    }

    let read_only_rootfs = matches!(block.attrs.get("read_only"), Some(HclVal::Bool(true)));
    let mut no_new_privileges = false;
    if let Some(sec_val) = block.attrs.get("security_opts") {
        for opt in hcl_string_list(sec_val, "invalid_security_opt")? {
            screen.screen_literal_value(&opt)?;
            if opt.starts_with("no-new-privileges") {
                no_new_privileges = true;
            }
        }
    }
    let restart = match block.attrs.get("restart") {
        Some(HclVal::Str(s)) => RestartPolicy::from_compose(s)?,
        Some(_) => return Err(invalid("restart_policy", "restart must be a string")),
        None => RestartPolicy::No,
    };

    let cpus = match block.attrs.get("cpus") {
        Some(HclVal::Str(s)) => {
            screen.screen_literal_value(s)?;
            Some(s.clone())
        }
        Some(HclVal::Int(n)) => Some(n.to_string()),
        _ => None,
    };
    let mut memory = match block.attrs.get("memory") {
        Some(HclVal::Int(n)) if *n > 0 => Some(format!("{n}M")),
        Some(HclVal::Str(s)) => {
            screen.screen_literal_value(s)?;
            Some(s.clone())
        }
        _ => None,
    };

    let mut mounts = Vec::new();
    if let Some(HclVal::Map(tmpfs_map)) = block.attrs.get("tmpfs") {
        for target in tmpfs_map.keys() {
            require(
                target.starts_with('/'),
                "invalid_mount",
                "Tmpfs target must be an absolute path",
            )?;
            screen.screen_literal_value(target)?;
            mounts.push(MountSpec {
                kind: MountKind::Tmpfs,
                source: None,
                target: target.clone(),
                read_only: false,
            });
        }
    }

    let mut ports = Vec::new();
    let mut cap_drop = Vec::new();
    let mut healthcheck = None;
    let mut depends_on = Vec::new();
    let mut env_files = Vec::new();
    let mut svc_secrets = Vec::new();

    for sub in &block.blocks {
        match sub.kind.as_str() {
            "ports" => {
                let target = sub
                    .attrs
                    .get("internal")
                    .and_then(|v| match v {
                        HclVal::Int(n) => u16::try_from(*n).ok().filter(|&p| p > 0),
                        _ => None,
                    })
                    .ok_or_else(|| invalid("invalid_port", "ports block requires internal port"))?;
                let published = sub.attrs.get("external").and_then(|v| match v {
                    HclVal::Int(n) => u16::try_from(*n).ok().filter(|&p| p > 0),
                    _ => None,
                });
                let host_ip = sub.attrs.get("ip").and_then(hcl_str).map(str::to_owned);
                let protocol = sub
                    .attrs
                    .get("protocol")
                    .and_then(hcl_str)
                    .unwrap_or("tcp")
                    .to_ascii_lowercase();
                require(
                    matches!(protocol.as_str(), "tcp" | "udp"),
                    "invalid_port",
                    "Port protocol must be tcp or udp",
                )?;
                ports.push(PortMapping {
                    scope: PortScope::for_ports(published, None),
                    service_port: None,
                    host_ip,
                    published,
                    target,
                    protocol,
                });
            }
            "volumes" => {
                let target = sub
                    .attrs
                    .get("container_path")
                    .and_then(hcl_str)
                    .ok_or_else(|| {
                        invalid("invalid_mount", "volumes block requires container_path")
                    })?;
                require(
                    target.starts_with('/'),
                    "invalid_mount",
                    "container_path must be an absolute path",
                )?;
                screen.screen_literal_value(target)?;
                let read_only = matches!(sub.attrs.get("read_only"), Some(HclVal::Bool(true)));
                let (kind, source) = if let Some(hp) = sub.attrs.get("host_path").and_then(hcl_str)
                {
                    screen.screen_literal_value(hp)?;
                    (MountKind::Bind, Some(hp.to_owned()))
                } else if let Some(vn) = sub.attrs.get("volume_name").and_then(hcl_str) {
                    screen.screen_literal_value(vn)?;
                    named_volumes.insert(vn.to_owned());
                    (MountKind::Volume, Some(vn.to_owned()))
                } else {
                    return Err(invalid(
                        "invalid_mount",
                        "volumes block requires host_path or volume_name",
                    ));
                };
                mounts.push(MountSpec {
                    kind,
                    source,
                    target: target.to_owned(),
                    read_only,
                });
            }
            "mounts" => {
                let kind = match sub.attrs.get("type").and_then(hcl_str).unwrap_or("volume") {
                    "volume" => MountKind::Volume,
                    "bind" => MountKind::Bind,
                    "tmpfs" => MountKind::Tmpfs,
                    _ => {
                        return Err(invalid(
                            "invalid_mount",
                            "mounts type must be volume, bind, or tmpfs",
                        ));
                    }
                };
                let target = sub
                    .attrs
                    .get("target")
                    .and_then(hcl_str)
                    .ok_or_else(|| invalid("invalid_mount", "mounts block requires target"))?;
                require(
                    target.starts_with('/'),
                    "invalid_mount",
                    "Mount target must be an absolute path",
                )?;
                screen.screen_literal_value(target)?;
                let source = sub.attrs.get("source").and_then(hcl_str).map(str::to_owned);
                if let Some(src) = &source {
                    screen.screen_literal_value(src)?;
                    if kind == MountKind::Volume {
                        named_volumes.insert(src.clone());
                    }
                }
                let read_only = matches!(sub.attrs.get("read_only"), Some(HclVal::Bool(true)));
                mounts.push(MountSpec {
                    kind,
                    source,
                    target: target.to_owned(),
                    read_only,
                });
            }
            "capabilities" => {
                if let Some(drop_val) = sub.attrs.get("drop") {
                    for cap in hcl_string_list(drop_val, "invalid_capability")? {
                        screen.screen_literal_value(&cap)?;
                        cap_drop.push(cap);
                    }
                }
            }
            "healthcheck" => {
                let test_val = sub.attrs.get("test").ok_or_else(|| {
                    invalid("invalid_healthcheck", "healthcheck block requires test")
                })?;
                let list = hcl_string_list(test_val, "invalid_healthcheck")?;
                let action = parse_healthcheck_test(&list, screen)?;
                let interval = sub
                    .attrs
                    .get("interval")
                    .and_then(hcl_str)
                    .map(str::to_owned);
                let timeout = sub
                    .attrs
                    .get("timeout")
                    .and_then(hcl_str)
                    .map(str::to_owned);
                let retries = sub.attrs.get("retries").and_then(|v| match v {
                    HclVal::Int(n) => u32::try_from(*n).ok(),
                    _ => None,
                });
                let start_period = sub
                    .attrs
                    .get("start_period")
                    .and_then(hcl_str)
                    .map(str::to_owned);
                healthcheck = Some(Healthcheck {
                    action,
                    interval,
                    timeout,
                    retries,
                    start_period,
                });
            }
            "labels" => {
                let label = sub.attrs.get("label").and_then(hcl_str).unwrap_or_default();
                let value = sub.attrs.get("value").and_then(hcl_str).unwrap_or_default();
                match label {
                    "io.critx.depends-on" => {
                        depends_on.extend(parse_depends_on_label(value, screen)?);
                    }
                    "io.critx.expose" => {
                        for internal in value.split(',') {
                            require(
                                ports.len() < MAX_LIST_ITEMS,
                                "invalid_port",
                                "Too many internal ports",
                            )?;
                            ports.push(super::internal_port(internal)?);
                        }
                    }
                    "io.critx.memory" => {
                        screen.screen_literal_value(value)?;
                        memory = Some(value.to_owned());
                    }
                    "io.critx.env-file" => {
                        screen.screen_handle_name(value)?;
                        env_files.push(value.to_owned());
                    }
                    "io.critx.secret-handle" => {
                        screen.screen_handle_name(value)?;
                        svc_secrets.push(value.to_owned());
                    }
                    _ => {
                        screen.screen_literal_value(label)?;
                        screen.screen_literal_value(value)?;
                    }
                }
            }
            _ => {}
        }
    }

    let mut dep_refs = Vec::new();
    if let Some(HclVal::List(items)) = block.attrs.get("depends_on") {
        for item in items {
            if let HclVal::Ref(segs) = item
                && segs.len() >= 2
                && let Some(target_label) = segs.get(1)
            {
                dep_refs.push(target_label.clone());
            } else if let HclVal::Str(s) = item
                && let Some((_, target_label)) = s.split_once('.')
            {
                dep_refs.push(target_label.to_owned());
            }
        }
    }

    depends_on.sort();
    depends_on.dedup();
    Ok((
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
        dep_refs,
    ))
}

fn parse_tf_k8s_deployment(block: &HclBlock, resource_label: &str) -> Result<ServiceSpec> {
    let screen = screens()?;
    let metadata = block.blocks.iter().find(|b| b.kind == "metadata");
    let svc_id = metadata
        .and_then(|m| m.attrs.get("name"))
        .and_then(hcl_str)
        .unwrap_or(resource_label);
    screen.validate_service_id(svc_id)?;
    let spec = block
        .blocks
        .iter()
        .find(|b| b.kind == "spec")
        .ok_or_else(|| invalid("k8s_spec", "kubernetes_deployment requires spec block"))?;
    let replicas = spec
        .attrs
        .get("replicas")
        .and_then(|v| match v {
            HclVal::Int(n) => u32::try_from(*n).ok().filter(|&r| r >= 1),
            _ => None,
        })
        .unwrap_or(1);
    let pod_spec = spec
        .blocks
        .iter()
        .find(|b| b.kind == "template")
        .and_then(|t| t.blocks.iter().find(|b| b.kind == "spec"))
        .ok_or_else(|| invalid("k8s_spec", "kubernetes_deployment requires template.spec"))?;
    let mut containers = pod_spec.blocks.iter().filter(|b| b.kind == "container");
    let container = containers.next().ok_or_else(|| {
        invalid(
            "k8s_container",
            "kubernetes_deployment requires container block",
        )
    })?;
    require(
        containers.next().is_none()
            && !pod_spec
                .blocks
                .iter()
                .any(|b| matches!(b.kind.as_str(), "init_container" | "ephemeral_container"))
            && !["init_container", "ephemeral_container", "container"]
                .iter()
                .any(|key| pod_spec.attrs.contains_key(*key)),
        "k8s_containers",
        "Supply one container without init or ephemeral containers per Deployment template",
    )?;
    let image = container
        .attrs
        .get("image")
        .and_then(hcl_str)
        .ok_or_else(|| invalid("image_type_or_length", "container requires image"))?;
    screen.validate_image(image)?;
    let entrypoint = match container.attrs.get("command") {
        Some(v) => {
            let list = hcl_string_list(v, "invalid_entrypoint")?;
            for item in &list {
                screen.screen_literal_value(item)?;
            }
            Some(list)
        }
        None => None,
    };
    let args = match container.attrs.get("args") {
        Some(v) => {
            let list = hcl_string_list(v, "arguments_shape")?;
            for item in &list {
                screen.screen_literal_value(item)?;
            }
            list
        }
        None => Vec::new(),
    };
    let mut env = BTreeMap::new();
    for e in container.blocks.iter().filter(|b| b.kind == "env") {
        if let (Some(k), Some(v)) = (
            e.attrs.get("name").and_then(hcl_str),
            e.attrs.get("value").and_then(hcl_str),
        ) {
            screen.screen_literal_env(k, v)?;
            env.insert(
                k.to_owned(),
                EnvSource::Literal {
                    value: v.to_owned(),
                },
            );
        }
    }
    let mut ports = Vec::new();
    for p in container.blocks.iter().filter(|b| b.kind == "port") {
        if let Some(HclVal::Int(n)) = p.attrs.get("container_port")
            && let Ok(port) = u16::try_from(*n)
            && port > 0
        {
            ports.push(PortMapping {
                scope: PortScope::ContainerOnly,
                service_port: None,
                host_ip: None,
                published: None,
                target: port,
                protocol: p
                    .attrs
                    .get("protocol")
                    .and_then(hcl_str)
                    .unwrap_or("tcp")
                    .to_ascii_lowercase(),
            });
        }
    }
    let read_only_rootfs = container
        .blocks
        .iter()
        .find(|b| b.kind == "security_context")
        .is_some_and(|sc| {
            matches!(
                sc.attrs.get("read_only_root_filesystem"),
                Some(HclVal::Bool(true))
            )
        });
    let no_new_privileges = container
        .blocks
        .iter()
        .find(|b| b.kind == "security_context")
        .is_some_and(|sc| {
            matches!(
                sc.attrs.get("allow_privilege_escalation"),
                Some(HclVal::Bool(false))
            )
        });
    let update = if replicas > 1 {
        Some(UpdatePolicy {
            max_surge: 1,
            max_unavailable: 0,
            order: None,
            failure_action: None,
        })
    } else {
        None
    };
    Ok(ServiceSpec {
        id: svc_id.to_owned(),
        image: image.to_owned(),
        entrypoint,
        args,
        working_dir: None,
        user: None,
        env,
        env_files: Vec::new(),
        ports,
        mounts: Vec::new(),
        healthcheck: None,
        liveness: None,
        restart: RestartPolicy::Always,
        read_only_rootfs,
        no_new_privileges,
        cap_drop: Vec::new(),
        replicas,
        limits: ResourceLimits::default(),
        update,
        depends_on: Vec::new(),
        secret_handles: Vec::new(),
    })
}

fn json_to_hcl_val(v: &Value, depth: usize) -> Result<HclVal> {
    require(
        depth <= MAX_DEPTH,
        "invalid_encoding_or_structure",
        "Terraform JSON exceeds depth limit",
    )?;
    match v {
        Value::String(s) => {
            if s.contains("${") || s.contains("%{") {
                return Err(invalid(
                    "unrendered_template_forbidden",
                    "Terraform interpolation expressions are refused",
                ));
            }
            Ok(HclVal::Str(s.clone()))
        }
        Value::Number(n) => n
            .as_i64()
            .map(HclVal::Int)
            .ok_or_else(|| invalid("invalid_encoding_or_structure", "Expected integer")),
        Value::Bool(b) => Ok(HclVal::Bool(*b)),
        Value::Array(arr) => arr
            .iter()
            .map(|item| json_to_hcl_val(item, depth + 1))
            .collect::<Result<Vec<_>>>()
            .map(HclVal::List),
        Value::Object(map) => {
            let mut out = BTreeMap::new();
            for (k, val) in map {
                out.insert(k.clone(), json_to_hcl_val(val, depth + 1)?);
            }
            Ok(HclVal::Map(out))
        }
        Value::Null => Err(invalid(
            "invalid_encoding_or_structure",
            "Null values are unsupported in Terraform JSON container attributes",
        )),
    }
}

fn json_obj_to_hcl_block(
    kind: &str,
    labels: Vec<String>,
    obj: &Map<String, Value>,
) -> Result<HclBlock> {
    let mut attrs = BTreeMap::new();
    let mut blocks = Vec::new();
    let nested_block_keys = [
        "ports",
        "volumes",
        "mounts",
        "capabilities",
        "healthcheck",
        "labels",
        "provisioner",
        "metadata",
        "spec",
        "template",
        "container",
        "init_container",
        "ephemeral_container",
        "port",
        "env",
        "security_context",
    ];
    for (k, v) in obj {
        if k == "provisioner" {
            return Err(invalid(
                "imperative_provisioner_forbidden",
                "Terraform provisioner blocks are refused",
            ));
        }
        let is_block = nested_block_keys.contains(&k.as_str())
            && (v.is_object() || v.as_array().is_some_and(|a| a.iter().all(Value::is_object)));
        if is_block {
            match v {
                Value::Object(m) => blocks.push(json_obj_to_hcl_block(k, Vec::new(), m)?),
                Value::Array(arr) => {
                    for item in arr {
                        if let Some(m) = item.as_object() {
                            blocks.push(json_obj_to_hcl_block(k, Vec::new(), m)?);
                        }
                    }
                }
                _ => {}
            }
        } else {
            attrs.insert(k.clone(), json_to_hcl_val(v, 0)?);
        }
    }
    Ok(HclBlock {
        fields: Fields::default(),
        kind: kind.to_owned(),
        labels,
        attrs,
        blocks,
    })
}

fn parse_terraform_json(input: &[u8]) -> Result<Vec<HclBlock>> {
    let root = parse_json_strict(input)?;
    let obj = root
        .as_object()
        .ok_or_else(|| invalid("terraform_root", "Terraform JSON root must be an object"))?;
    let mut blocks = Vec::new();
    if let Some(data) = obj.get("data").and_then(Value::as_object)
        && data.contains_key("external")
    {
        return Err(invalid(
            "external_data_source_forbidden",
            "Terraform external data sources are refused",
        ));
    }
    if let Some(resources) = obj.get("resource").and_then(Value::as_object) {
        for (rtype, instances) in resources {
            let inst_map = instances.as_object().ok_or_else(|| {
                invalid(
                    "terraform_resource",
                    "Terraform JSON resource must map instance names",
                )
            })?;
            for (rname, body) in inst_map {
                let body_map = body.as_object().ok_or_else(|| {
                    invalid(
                        "terraform_resource",
                        "Terraform JSON resource body must be an object",
                    )
                })?;
                blocks.push(json_obj_to_hcl_block(
                    "resource",
                    vec![rtype.clone(), rname.clone()],
                    body_map,
                )?);
            }
        }
    }
    Ok(blocks)
}

impl HclBlock {
    fn container_fields(&self) -> Fields {
        let mut fields = self.fields.clone();
        for child in &self.blocks {
            for (key, values) in &child.fields.0 {
                fields
                    .0
                    .entry(format!("{}.{}", child.kind, key))
                    .or_default()
                    .extend_from_slice(values);
            }
        }
        fields
    }
}

fn terraform_blocks(input: &[u8], trace: bool) -> Result<Vec<HclBlock>> {
    let text = std::str::from_utf8(input).map_err(|_err| {
        invalid(
            "invalid_encoding_or_structure",
            "Terraform source must be UTF-8",
        )
    })?;
    if text.trim_start().starts_with('{') {
        parse_terraform_json(input)
    } else {
        let mut spans = Vec::new();
        let toks = tokenize_hcl(text, |span| {
            if trace {
                spans.push(span);
            }
        })?;
        let mut parser = HclParser {
            toks: &toks,
            spans: &spans,
            pos: 0,
        };
        parser.parse_top_blocks()
    }
}

pub(super) fn parse_terraform(
    input: &[u8],
    mut locations: Option<&mut Locations>,
) -> Result<WorkloadSpec> {
    let top_blocks = terraform_blocks(input, locations.is_some())?;
    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut label_to_service: BTreeMap<String, String> = BTreeMap::new();
    let mut raw_dep_refs: Vec<(String, Vec<String>)> = Vec::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();

    for block in &top_blocks {
        check_no_forbidden_blocks(block)?;
        if block.kind != "resource" {
            continue;
        }
        let rtype = block.labels.first().map(String::as_str).unwrap_or("");
        let rlabel = block.labels.get(1).map(String::as_str).unwrap_or("");
        match rtype {
            "docker_container" | "podman_container" => {
                require(
                    services.len() < MAX_SERVICES,
                    "services_count",
                    "Supply at most 64 Terraform container resources",
                )?;
                let (svc, deps) = parse_tf_container_block(block, rlabel, &mut named_volumes)?;
                if let Some(dest) = &mut locations {
                    dest.insert(svc.id.clone(), block.container_fields());
                }
                for sh in &svc.secret_handles {
                    secret_handles.insert(sh.clone());
                }
                require(
                    !services.contains_key(&svc.id),
                    "duplicate_service",
                    "Duplicate Terraform container service name",
                )?;
                label_to_service.insert(rlabel.to_owned(), svc.id.clone());
                raw_dep_refs.push((svc.id.clone(), deps));
                services.insert(svc.id.clone(), svc);
            }
            "kubernetes_deployment_v1" | "kubernetes_deployment" => {
                require(
                    services.len() < MAX_SERVICES,
                    "services_count",
                    "Supply at most 64 Terraform container resources",
                )?;
                let svc = parse_tf_k8s_deployment(block, rlabel)?;
                if let Some(dest) = &mut locations
                    && let Some(container) = ["spec", "template", "spec", "container"]
                        .iter()
                        .try_fold(block, |parent, key| {
                            parent.blocks.iter().find(|b| b.kind == *key)
                        })
                {
                    let mut fields = container.container_fields();
                    fields.kubernetes_command();
                    dest.insert(svc.id.clone(), fields);
                }
                require(
                    !services.contains_key(&svc.id),
                    "duplicate_service",
                    "Duplicate Terraform container service name",
                )?;
                label_to_service.insert(rlabel.to_owned(), svc.id.clone());
                services.insert(svc.id.clone(), svc);
            }
            _ => {}
        }
    }

    require(
        !services.is_empty(),
        "services_count",
        "Terraform configuration must declare at least one container resource",
    )?;

    for (svc_id, dep_labels) in raw_dep_refs {
        if let Some(svc) = services.get_mut(&svc_id) {
            for lbl in dep_labels {
                let target_svc = label_to_service.get(&lbl).cloned().unwrap_or(lbl);
                if !svc.depends_on.iter().any(|d| d.service == target_svc) {
                    svc.depends_on.push(DependencySpec {
                        service: target_svc,
                        condition: DependencyCondition::ServiceStarted,
                    });
                }
            }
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

fn hcl_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

fn hcl_list(items: &[String]) -> String {
    let inner = items
        .iter()
        .map(|s| hcl_quote(s))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

fn write_aligned_attrs(out: &mut String, indent: &str, attrs: &[(&str, String)]) {
    let max_len = attrs.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    for (k, v) in attrs {
        let pad = " ".repeat(max_len.saturating_sub(k.len()));
        let _ = writeln!(out, "{indent}{k}{pad} = {v}");
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits tofu fmt-exact HCL2 matching kreuzwerker/docker v4.7.0 schema"
)]
pub(super) fn emit_terraform(spec: &WorkloadSpec) -> Vec<u8> {
    let ordered = order_services_topologically(&spec.services);
    let mut out = String::from(
        "terraform {\n  required_providers {\n    docker = {\n      source  = \"kreuzwerker/docker\"\n      version = \">= 3.0.0\"\n    }\n  }\n}\n",
    );

    for svc in ordered {
        let _ = writeln!(out, "\nresource \"docker_container\" \"{}\" {{", svc.id);
        let mut attrs: Vec<(&str, String)> = Vec::new();
        attrs.push(("name", hcl_quote(&svc.id)));
        attrs.push(("image", hcl_quote(&svc.image)));
        if let Some(ep) = &svc.entrypoint {
            attrs.push(("entrypoint", hcl_list(ep)));
        }
        if !svc.args.is_empty() {
            attrs.push(("command", hcl_list(&svc.args)));
        }
        if let Some(wd) = &svc.working_dir {
            attrs.push(("working_dir", hcl_quote(wd)));
        }
        if let Some(u) = svc.user.as_ref().and_then(format_user_spec) {
            attrs.push(("user", hcl_quote(&u)));
        }
        if svc.read_only_rootfs {
            attrs.push(("read_only", "true".to_owned()));
        }
        attrs.push(("restart", hcl_quote(svc.restart.as_compose())));
        if let Some(cpus) = &svc.limits.cpus {
            attrs.push(("cpus", hcl_quote(cpus)));
        }
        let mut extra_mem_label = None;
        if let Some(mem) = &svc.limits.memory {
            if let Some(mib) = parse_memory_to_mib(mem) {
                attrs.push(("memory", mib.to_string()));
                if format!("{mib}M") != *mem {
                    extra_mem_label = Some(mem.as_str());
                }
            } else {
                extra_mem_label = Some(mem.as_str());
            }
        }
        if svc.no_new_privileges {
            attrs.push(("security_opts", "[\"no-new-privileges:true\"]".to_owned()));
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
            attrs.push(("env", hcl_list(&lit_env)));
        }
        if !svc.depends_on.is_empty() {
            let refs = svc
                .depends_on
                .iter()
                .map(|d| format!("docker_container.{}", d.service))
                .collect::<Vec<_>>()
                .join(", ");
            attrs.push(("depends_on", format!("[{refs}]")));
        }
        write_aligned_attrs(&mut out, "  ", &attrs);

        if !svc.cap_drop.is_empty() {
            out.push_str("\n  capabilities {\n");
            let _ = writeln!(out, "    drop = {}", hcl_list(&svc.cap_drop));
            out.push_str("  }\n");
        }
        for p in svc.ports.iter().filter(|p| p.published.is_some()) {
            out.push_str("\n  ports {\n");
            let mut pattrs = Vec::new();
            if let Some(ip) = &p.host_ip {
                pattrs.push(("ip", hcl_quote(ip)));
            }
            if let Some(ext) = p.published {
                pattrs.push(("external", ext.to_string()));
            }
            pattrs.push(("internal", p.target.to_string()));
            pattrs.push(("protocol", hcl_quote(&p.protocol)));
            write_aligned_attrs(&mut out, "    ", &pattrs);
            out.push_str("  }\n");
        }
        for m in &svc.mounts {
            if m.kind == MountKind::Tmpfs {
                out.push_str("\n  mounts {\n");
                let mattrs = vec![
                    ("target", hcl_quote(&m.target)),
                    ("type", "\"tmpfs\"".to_owned()),
                    ("read_only", m.read_only.to_string()),
                ];
                write_aligned_attrs(&mut out, "    ", &mattrs);
                out.push_str("  }\n");
            } else {
                out.push_str("\n  volumes {\n");
                let mut vattrs = Vec::new();
                let src = m.source.as_deref().unwrap_or("data");
                if m.kind == MountKind::Bind {
                    vattrs.push(("host_path", hcl_quote(src)));
                } else {
                    vattrs.push(("volume_name", hcl_quote(src)));
                }
                vattrs.push(("container_path", hcl_quote(&m.target)));
                vattrs.push(("read_only", m.read_only.to_string()));
                write_aligned_attrs(&mut out, "    ", &vattrs);
                out.push_str("  }\n");
            }
        }
        if let Some(hc) = &svc.healthcheck {
            out.push_str("\n  healthcheck {\n");
            let mut hattrs = Vec::new();
            hattrs.push(("test", hcl_list(&healthcheck_test_array(hc))));
            if let Some(iv) = &hc.interval {
                hattrs.push(("interval", hcl_quote(iv)));
            }
            if let Some(to) = &hc.timeout {
                hattrs.push(("timeout", hcl_quote(to)));
            }
            if let Some(rt) = hc.retries {
                hattrs.push(("retries", rt.to_string()));
            }
            if let Some(sp) = &hc.start_period {
                hattrs.push(("start_period", hcl_quote(sp)));
            }
            write_aligned_attrs(&mut out, "    ", &hattrs);
            out.push_str("  }\n");
        }

        let mut label_pairs: Vec<(&str, String)> = vec![("io.critx.workload", svc.id.clone())];
        if !svc.depends_on.is_empty() {
            label_pairs.push((
                "io.critx.depends-on",
                format_depends_on_label(&svc.depends_on),
            ));
        }
        // A Docker ports block without external requests an ephemeral
        // host port. Carry internal listeners as metadata instead.
        let internal = svc
            .ports
            .iter()
            .filter(|p| p.published.is_none())
            .map(super::format_port_short)
            .collect::<Vec<_>>();
        if !internal.is_empty() {
            label_pairs.push(("io.critx.expose", internal.join(",")));
        }
        if let Some(mem) = extra_mem_label {
            label_pairs.push(("io.critx.memory", mem.to_owned()));
        }
        for ef in &svc.env_files {
            label_pairs.push(("io.critx.env-file", ef.clone()));
        }
        for sec in &svc.secret_handles {
            label_pairs.push(("io.critx.secret-handle", sec.clone()));
        }
        for (lk, lv) in label_pairs {
            out.push_str("\n  labels {\n");
            let lattrs = vec![("label", hcl_quote(lk)), ("value", hcl_quote(&lv))];
            write_aligned_attrs(&mut out, "    ", &lattrs);
            out.push_str("  }\n");
        }
        out.push_str("}\n");
    }

    out.into_bytes()
}
