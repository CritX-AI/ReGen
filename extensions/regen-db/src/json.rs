// SPDX-License-Identifier: Apache-2.0
//! DB envelope JSON, deliberately not a floating-point/general JSON value model.
use crate::{Budget, Result, invalid, limit};
use std::collections::BTreeMap;

pub enum Json {
    Null,
    Bool(bool),
    Integer(i64),
    Unsigned(u64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}
const VALUE_BYTES: u64 = size_of::<Json>() as u64;

// std's B-tree (pinned toolchain) has 11 key/value slots per node and
// 12 edges in an internal node. Every non-root node has at least five keys.
// BTreeMap exposes no capacity: budget an internal-node layout for each
// possible node, including parent pointer, indices and alignment padding.
fn object_bytes(entries: usize) -> u64 {
    let node = 11 * size_of::<(String, Json)>() + 15 * size_of::<usize>();
    let nodes = if entries <= 10 {
        usize::from(entries != 0)
    } else {
        entries.div_ceil(5)
    };
    (nodes as u64).saturating_mul(node as u64)
}

impl Clone for Json {
    fn clone(&self) -> Self {
        enum Parent<'a> {
            Array {
                remaining: std::slice::Iter<'a, Json>,
                values: Vec<Json>,
            },
            Object {
                remaining: std::collections::btree_map::Iter<'a, String, Json>,
                values: BTreeMap<String, Json>,
                key: &'a str,
            },
        }

        let mut parents = Vec::new();
        let mut current = self;
        'node: loop {
            let mut cloned = match current {
                Self::Null => Self::Null,
                Self::Bool(value) => Self::Bool(*value),
                Self::Integer(value) => Self::Integer(*value),
                Self::Unsigned(value) => Self::Unsigned(*value),
                Self::String(value) => Self::String(value.clone()),
                Self::Array(values) if values.is_empty() => Self::Array(Vec::new()),
                Self::Array(values) => {
                    let mut remaining = values.iter();
                    current = remaining.next().expect("nonempty array");
                    parents.push(Parent::Array {
                        remaining,
                        values: Vec::with_capacity(values.len()),
                    });
                    continue;
                }
                Self::Object(values) if values.is_empty() => Self::Object(BTreeMap::new()),
                Self::Object(values) => {
                    let mut remaining = values.iter();
                    let (key, value) = remaining.next().expect("nonempty object");
                    current = value;
                    parents.push(Parent::Object {
                        remaining,
                        values: BTreeMap::new(),
                        key,
                    });
                    continue;
                }
            };

            loop {
                let Some(parent) = parents.last_mut() else {
                    return cloned;
                };
                let next = match parent {
                    Parent::Array { remaining, values } => {
                        values.push(cloned);
                        remaining.next()
                    }
                    Parent::Object {
                        remaining,
                        values,
                        key,
                    } => {
                        values.insert((*key).to_owned(), cloned);
                        remaining.next().map(|(next_key, value)| {
                            *key = next_key;
                            value
                        })
                    }
                };
                if let Some(next) = next {
                    current = next;
                    continue 'node;
                }
                cloned = match parents.pop().expect("parent exists") {
                    Parent::Array { values, .. } => Self::Array(values),
                    Parent::Object { values, .. } => Self::Object(values),
                };
            }
        }
    }
}

impl std::fmt::Debug for Json {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        enum Task<'a> {
            Value(&'a Json, usize),
            Key(&'a String),
            Text(&'static str),
            Indent(usize),
        }

        fn indent(formatter: &mut std::fmt::Formatter<'_>, depth: usize) -> std::fmt::Result {
            for _ in 0..depth {
                formatter.write_str("    ")?;
            }
            Ok(())
        }

        let pretty = formatter.alternate();
        let mut tasks = vec![Task::Value(self, 0)];
        while let Some(task) = tasks.pop() {
            match task {
                Task::Text(text) => formatter.write_str(text)?,
                Task::Indent(depth) => indent(formatter, depth)?,
                Task::Key(key) => std::fmt::Debug::fmt(key, formatter)?,
                Task::Value(Self::Null, _) => formatter.write_str("Null")?,
                Task::Value(Self::Bool(value), depth) => {
                    if pretty {
                        formatter.write_str("Bool(\n")?;
                        indent(formatter, depth + 1)?;
                        std::fmt::Debug::fmt(value, formatter)?;
                        formatter.write_str(",\n")?;
                        indent(formatter, depth)?;
                        formatter.write_str(")")?;
                    } else {
                        write!(formatter, "Bool({value:?})")?;
                    }
                }
                Task::Value(Self::Integer(value), depth) => {
                    if pretty {
                        formatter.write_str("Integer(\n")?;
                        indent(formatter, depth + 1)?;
                        std::fmt::Debug::fmt(value, formatter)?;
                        formatter.write_str(",\n")?;
                        indent(formatter, depth)?;
                        formatter.write_str(")")?;
                    } else {
                        write!(formatter, "Integer({value:?})")?;
                    }
                }
                Task::Value(Self::Unsigned(value), depth) => {
                    if pretty {
                        formatter.write_str("Unsigned(\n")?;
                        indent(formatter, depth + 1)?;
                        std::fmt::Debug::fmt(value, formatter)?;
                        formatter.write_str(",\n")?;
                        indent(formatter, depth)?;
                        formatter.write_str(")")?;
                    } else {
                        write!(formatter, "Unsigned({value:?})")?;
                    }
                }
                Task::Value(Self::String(value), depth) => {
                    formatter.write_str("String(")?;
                    if pretty {
                        formatter.write_str("\n")?;
                        indent(formatter, depth + 1)?;
                    }
                    std::fmt::Debug::fmt(value, formatter)?;
                    if pretty {
                        formatter.write_str(",\n")?;
                        indent(formatter, depth)?;
                    }
                    formatter.write_str(")")?;
                }
                Task::Value(Self::Array(values), depth) if pretty => {
                    formatter.write_str("Array(\n")?;
                    indent(formatter, depth + 1)?;
                    if values.is_empty() {
                        formatter.write_str("[],\n")?;
                        indent(formatter, depth)?;
                        formatter.write_str(")")?;
                    } else {
                        formatter.write_str("[\n")?;
                        tasks.push(Task::Text(")"));
                        tasks.push(Task::Indent(depth));
                        tasks.push(Task::Text("],\n"));
                        tasks.push(Task::Indent(depth + 1));
                        for value in values.iter().rev() {
                            tasks.push(Task::Text(",\n"));
                            tasks.push(Task::Value(value, depth + 2));
                            tasks.push(Task::Indent(depth + 2));
                        }
                    }
                }
                Task::Value(Self::Object(values), depth) if pretty => {
                    formatter.write_str("Object(\n")?;
                    indent(formatter, depth + 1)?;
                    if values.is_empty() {
                        formatter.write_str("{},\n")?;
                        indent(formatter, depth)?;
                        formatter.write_str(")")?;
                    } else {
                        formatter.write_str("{\n")?;
                        tasks.push(Task::Text(")"));
                        tasks.push(Task::Indent(depth));
                        tasks.push(Task::Text("},\n"));
                        tasks.push(Task::Indent(depth + 1));
                        for (key, value) in values.iter().rev() {
                            tasks.push(Task::Text(",\n"));
                            tasks.push(Task::Value(value, depth + 2));
                            tasks.push(Task::Text(": "));
                            tasks.push(Task::Key(key));
                            tasks.push(Task::Indent(depth + 2));
                        }
                    }
                }
                Task::Value(Self::Array(values), _) => {
                    formatter.write_str("Array([")?;
                    tasks.push(Task::Text("])"));
                    for (index, value) in values.iter().enumerate().rev() {
                        tasks.push(Task::Value(value, 0));
                        if index != 0 {
                            tasks.push(Task::Text(", "));
                        }
                    }
                }
                Task::Value(Self::Object(values), _) => {
                    formatter.write_str("Object({")?;
                    tasks.push(Task::Text("})"));
                    for (index, (key, value)) in values.iter().enumerate().rev() {
                        tasks.push(Task::Value(value, 0));
                        tasks.push(Task::Text(": "));
                        tasks.push(Task::Key(key));
                        if index != 0 {
                            tasks.push(Task::Text(", "));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl PartialEq for Json {
    fn eq(&self, other: &Self) -> bool {
        enum Parent<'a> {
            Array(std::iter::Zip<std::slice::Iter<'a, Json>, std::slice::Iter<'a, Json>>),
            Object(
                std::collections::btree_map::Iter<'a, String, Json>,
                std::collections::btree_map::Iter<'a, String, Json>,
            ),
        }

        let mut parents = Vec::new();
        let mut left = self;
        let mut right = other;
        'node: loop {
            let parent = match (left, right) {
                (Self::Null, Self::Null) => None,
                (Self::Bool(left), Self::Bool(right)) if left == right => None,
                (Self::Integer(left), Self::Integer(right)) if left == right => None,
                (Self::Unsigned(left), Self::Unsigned(right)) if left == right => None,
                (Self::String(left), Self::String(right)) if left == right => None,
                (Self::Array(left), Self::Array(right)) if left.len() == right.len() => {
                    (!left.is_empty()).then(|| Parent::Array(left.iter().zip(right)))
                }
                (Self::Object(left), Self::Object(right)) if left.len() == right.len() => {
                    (!left.is_empty()).then(|| Parent::Object(left.iter(), right.iter()))
                }
                _ => return false,
            };
            if let Some(parent) = parent {
                parents.push(parent);
            }
            while let Some(parent) = parents.last_mut() {
                let next = match parent {
                    Parent::Array(values) => values.next(),
                    Parent::Object(left, right) => match (left.next(), right.next()) {
                        (Some((left_key, left)), Some((right_key, right)))
                            if left_key == right_key =>
                        {
                            Some((left, right))
                        }
                        (None, None) => None,
                        _ => return false,
                    },
                };
                if let Some((next_left, next_right)) = next {
                    left = next_left;
                    right = next_right;
                    continue 'node;
                }
                parents.pop();
            }
            return true;
        }
    }
}

impl Eq for Json {}

fn nonempty_container(value: &Json) -> bool {
    match value {
        Json::Array(values) => !values.is_empty(),
        Json::Object(values) => !values.is_empty(),
        _ => false,
    }
}

fn remove_one_leaf(root: &mut Json) -> bool {
    let mut current = root;
    let mut at_root = true;
    loop {
        match current {
            Json::Array(values) => {
                let descend = values.last().is_some_and(nonempty_container);
                if descend {
                    current = values.last_mut().expect("last value exists");
                    at_root = false;
                } else if values.pop().is_some() {
                    return false;
                } else {
                    return at_root;
                }
            }
            Json::Object(values) => {
                let descend = values
                    .last_key_value()
                    .is_some_and(|(_, value)| nonempty_container(value));
                if descend {
                    current = values
                        .iter_mut()
                        .next_back()
                        .map(|(_, value)| value)
                        .expect("last value exists");
                    at_root = false;
                } else if values.pop_last().is_some() {
                    return false;
                } else {
                    return at_root;
                }
            }
            _ => return true,
        }
    }
}

enum OwnedChildren {
    Array(std::vec::IntoIter<Json>),
    Object(std::collections::btree_map::IntoIter<String, Json>),
}

impl OwnedChildren {
    fn take(value: &mut Json) -> Option<Self> {
        match value {
            Json::Array(values) => Some(Self::Array(std::mem::take(values).into_iter())),
            Json::Object(values) => Some(Self::Object(std::mem::take(values).into_iter())),
            _ => None,
        }
    }

    fn next(&mut self) -> Option<Json> {
        match self {
            Self::Array(values) => values.next(),
            Self::Object(values) => values.next().map(|(_, value)| value),
        }
    }
}

fn tear_down(root: &mut Json, mut visit: impl FnMut()) {
    visit();
    if !nonempty_container(root) {
        return;
    }

    let mut parents = Vec::new();
    if parents.try_reserve(1).is_err() {
        while !remove_one_leaf(root) {}
        return;
    }
    parents.push(OwnedChildren::take(root).expect("nonempty container"));

    while !parents.is_empty() {
        let next = parents.last_mut().and_then(OwnedChildren::next);
        let Some(mut child) = next else {
            parents.pop();
            continue;
        };
        visit();
        if nonempty_container(&child) {
            if parents.try_reserve(1).is_err() {
                while !remove_one_leaf(&mut child) {}
                continue;
            }
            parents.push(OwnedChildren::take(&mut child).expect("nonempty container"));
        }
    }
}

impl Drop for Json {
    fn drop(&mut self) {
        tear_down(self, || {});
    }
}

impl Json {
    pub fn object(entries: impl IntoIterator<Item = (impl Into<String>, Json)>) -> Self {
        Self::Object(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }
    pub fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }
    pub fn get(&self, key: &str) -> Result<&Self> {
        self.as_object()?
            .get(key)
            .ok_or_else(|| invalid("canonicalization_mismatch", format!("missing field {key}")))
    }
    pub fn as_object(&self) -> Result<&BTreeMap<String, Self>> {
        if let Self::Object(v) = self {
            Ok(v)
        } else {
            Err(invalid("canonicalization_mismatch", "expected object"))
        }
    }
    pub fn as_array(&self) -> Result<&[Self]> {
        if let Self::Array(v) = self {
            Ok(v)
        } else {
            Err(invalid("canonicalization_mismatch", "expected array"))
        }
    }
    pub fn as_str(&self) -> Result<&str> {
        if let Self::String(v) = self {
            Ok(v)
        } else {
            Err(invalid("canonicalization_mismatch", "expected string"))
        }
    }
    pub fn as_i64(&self) -> Result<i64> {
        if let Self::Integer(v) = self {
            Ok(*v)
        } else {
            Err(invalid(
                "canonicalization_mismatch",
                "expected integer metadata",
            ))
        }
    }
    pub fn as_u64(&self) -> Result<u64> {
        match self {
            Self::Integer(v) => u64::try_from(*v)
                .map_err(|_| invalid("canonicalization_mismatch", "negative unsigned metadata")),
            Self::Unsigned(v) => Ok(*v),
            _ => Err(invalid(
                "canonicalization_mismatch",
                "expected unsigned metadata",
            )),
        }
    }
    pub fn as_bool(&self) -> Result<bool> {
        if let Self::Bool(v) = self {
            Ok(*v)
        } else {
            Err(invalid("canonicalization_mismatch", "expected boolean"))
        }
    }
    pub fn fields(&self, names: &[&str]) -> Result<()> {
        let map = self.as_object()?;
        if map.len() != names.len() || names.iter().any(|n| !map.contains_key(*n)) {
            return Err(invalid(
                "canonicalization_mismatch",
                "unexpected or missing envelope field",
            ));
        }
        Ok(())
    }
    /// Root value and live buffer capacities; B-tree storage is a conservative layout bound.
    pub fn memory_bytes(&self) -> u64 {
        self.walk().fold(VALUE_BYTES, |total, (key, value)| {
            total
                .saturating_add(key.map_or(0, |k| k.capacity() as u64))
                .saturating_add(match value {
                    Self::String(s) => s.capacity() as u64,
                    Self::Array(a) => (a.capacity() as u64).saturating_mul(VALUE_BYTES),
                    Self::Object(map) => object_bytes(map.len()),
                    _ => 0,
                })
        })
    }
    /// [`Json::memory_bytes`] by lengths instead of capacities: the same value costs the
    /// same however it was built, so every path that retains it is charged alike.
    #[must_use]
    pub fn accounted_bytes(&self) -> u64 {
        self.walk().fold(VALUE_BYTES, |total, (key, value)| {
            total
                .saturating_add(key.map_or(0, |k| k.len() as u64))
                .saturating_add(match value {
                    Self::String(s) => s.len() as u64,
                    Self::Array(a) => (a.len() as u64).saturating_mul(VALUE_BYTES),
                    Self::Object(map) => object_bytes(map.len()),
                    _ => 0,
                })
        })
    }
    pub fn node_count(&self) -> u64 {
        self.walk().count() as u64
    }
    fn walk(&self) -> impl Iterator<Item = (Option<&String>, &Json)> {
        let mut root = Some(self);
        let mut parents = Vec::new();
        std::iter::from_fn(move || {
            let next = if let Some(root) = root.take() {
                (None, root)
            } else {
                loop {
                    if let Some(child) = Children::next(parents.last_mut()?) {
                        break child;
                    }
                    parents.pop();
                }
            };
            if let Some(children) = Children::of(next.1) {
                parents.push(children);
            }
            Some(next)
        })
    }
    pub fn canonical_bounded(&self, budget: &Budget<'_>, maximum: u64) -> Result<Vec<u8>> {
        self.canonical_bounded_with_depth(budget, maximum, budget.limits.depth)
    }
    pub(crate) fn canonical_row_bounded(
        &self,
        budget: &Budget<'_>,
        maximum: u64,
    ) -> Result<Vec<u8>> {
        self.canonical_bounded_with_depth(budget, maximum, row_depth(budget)?)
    }
    fn canonical_bounded_with_depth(
        &self,
        budget: &Budget<'_>,
        maximum: u64,
        maximum_depth: u64,
    ) -> Result<Vec<u8>> {
        let frame_bytes = frame_bytes::<Children<'_>>(maximum_depth)?;
        let available = budget
            .working_bytes()?
            .checked_sub(self.memory_bytes())
            .and_then(|bytes| bytes.checked_sub(frame_bytes))
            .ok_or_else(limit)?;
        self.canonical_with_depth(maximum.min(available), Some(maximum_depth))
    }
    pub fn canonical(&self, maximum: u64) -> Result<Vec<u8>> {
        self.canonical_with_depth(maximum, None)
    }
    /// Whether [`Json::canonical`] fits `maximum` bytes, refused as it refuses, without writing the encoding.
    ///
    /// # Errors
    /// The limit error of [`Json::canonical`].
    pub fn canonical_fits(&self, maximum: u64) -> Result<()> {
        let mut counted = Counted(0);
        self.encode(&mut counted, maximum, None)?;
        put(&mut counted, b"\n", maximum)
    }
    fn canonical_with_depth(&self, maximum: u64, maximum_depth: Option<u64>) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.encode(&mut out, maximum, maximum_depth)?;
        put(&mut out, b"\n", maximum)?;
        Ok(out)
    }
    fn encode(&self, out: &mut impl Target, max: u64, maximum_depth: Option<u64>) -> Result<()> {
        let mut parents = if let Some(maximum) = maximum_depth {
            frame_stack(maximum)?
        } else {
            Vec::new()
        };
        let frame_capacity = maximum_depth.map(frame_capacity).transpose()?;
        let mut current = self;
        loop {
            if let Some(mut children) = Children::of(current) {
                let (open, close) = children.delimiters();
                put(out, open, max)?;
                if let Some(child) = children.next() {
                    if frame_capacity.is_some_and(|maximum| parents.len() == maximum) {
                        return Err(limit());
                    }
                    if frame_capacity.is_none() {
                        parents.try_reserve(1).map_err(|_| limit())?;
                    }
                    parents.push(children);
                    current = encode_key(out, child, max)?;
                    continue;
                }
                put(out, close, max)?;
            } else {
                current.encode_scalar(out, max)?;
            }
            loop {
                let Some(children) = parents.last_mut() else {
                    return Ok(());
                };
                if let Some(child) = children.next() {
                    put(out, b",", max)?;
                    current = encode_key(out, child, max)?;
                    break;
                }
                put(out, children.delimiters().1, max)?;
                parents.pop();
            }
        }
    }
    fn encode_scalar(&self, out: &mut impl Target, max: u64) -> Result<()> {
        match self {
            Self::Null => put(out, b"null", max),
            Self::Bool(v) => put(out, if *v { b"true" } else { b"false" }, max),
            Self::Integer(v) => {
                let mut digits = [0u8; 20];
                let mut at = digits.len();
                let mut n = v.unsigned_abs();
                loop {
                    at -= 1;
                    digits[at] = b'0' + (n % 10) as u8;
                    n /= 10;
                    if n == 0 {
                        break;
                    }
                }
                if *v < 0 {
                    put(out, b"-", max)?;
                }
                put(out, &digits[at..], max)
            }
            Self::Unsigned(v) => {
                let mut digits = [0u8; 20];
                let mut at = digits.len();
                let mut n = *v;
                loop {
                    at -= 1;
                    digits[at] = b'0' + (n % 10) as u8;
                    n /= 10;
                    if n == 0 {
                        break;
                    }
                }
                put(out, &digits[at..], max)
            }
            Self::String(v) => quote(out, v, max),
            Self::Array(_) | Self::Object(_) => unreachable!("containers have their own encoder"),
        }
    }
}

enum Children<'a> {
    Array(std::slice::Iter<'a, Json>),
    Object(std::collections::btree_map::Iter<'a, String, Json>),
}
impl<'a> Children<'a> {
    fn of(value: &'a Json) -> Option<Self> {
        match value {
            Json::Array(a) => Some(Self::Array(a.iter())),
            Json::Object(o) => Some(Self::Object(o.iter())),
            _ => None,
        }
    }
    fn next(&mut self) -> Option<(Option<&'a String>, &'a Json)> {
        match self {
            Self::Array(a) => a.next().map(|v| (None, v)),
            Self::Object(o) => o.next().map(|(k, v)| (Some(k), v)),
        }
    }
    fn delimiters(&self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Array(_) => (b"[", b"]"),
            Self::Object(_) => (b"{", b"}"),
        }
    }
}
fn frame_capacity(maximum_depth: u64) -> Result<usize> {
    usize::try_from(maximum_depth).map_err(|_| limit())
}

pub(crate) fn frame_bytes<T>(maximum_depth: u64) -> Result<u64> {
    maximum_depth
        .checked_mul(std::mem::size_of::<T>() as u64)
        .ok_or_else(limit)
}

pub(crate) fn frame_stack<T>(maximum_depth: u64) -> Result<Vec<T>> {
    let mut stack = Vec::new();
    stack
        .try_reserve_exact(frame_capacity(maximum_depth)?)
        .map_err(|_| limit())?;
    Ok(stack)
}

fn encode_key<'a>(
    out: &mut impl Target,
    (key, value): (Option<&String>, &'a Json),
    max: u64,
) -> Result<&'a Json> {
    if let Some(key) = key {
        quote(out, key, max)?;
        put(out, b":", max)?;
    }
    Ok(value)
}
trait Target {
    fn append(&mut self, bytes: &[u8], maximum: u64) -> Result<()>;
}
impl Target for Vec<u8> {
    fn append(&mut self, bytes: &[u8], max: u64) -> Result<()> {
        let n = self.len().checked_add(bytes.len()).ok_or_else(limit)?;
        if n as u64 > max {
            return Err(limit());
        }
        if n > self.capacity() {
            let target = n
                .max(self.capacity().saturating_mul(2))
                .min(usize::try_from(max).map_err(|_| limit())?);
            self.try_reserve_exact(target - self.len())
                .map_err(|_| limit())?;
        }
        self.extend_from_slice(bytes);
        Ok(())
    }
}
/// Counts the bytes an encoding would take.
struct Counted(u64);
impl Target for Counted {
    fn append(&mut self, bytes: &[u8], max: u64) -> Result<()> {
        let n = self.0.checked_add(bytes.len() as u64).ok_or_else(limit)?;
        if n > max {
            return Err(limit());
        }
        self.0 = n;
        Ok(())
    }
}
struct Matching<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Target for Matching<'_> {
    fn append(&mut self, bytes: &[u8], _: u64) -> Result<()> {
        let end = self.at.checked_add(bytes.len()).ok_or_else(limit)?;
        if self.bytes.get(self.at..end) != Some(bytes) {
            return Err(invalid(
                "canonicalization_mismatch",
                "noncanonical JSON spelling",
            ));
        }
        self.at = end;
        Ok(())
    }
}
fn put(out: &mut impl Target, bytes: &[u8], max: u64) -> Result<()> {
    out.append(bytes, max)
}
fn quote(out: &mut impl Target, text: &str, max: u64) -> Result<()> {
    const HEX: &[u8] = b"0123456789abcdef";
    put(out, b"\"", max)?;
    // Every escaped character is ASCII, so the text between two of them is copied as one run of bytes.
    let bytes = text.as_bytes();
    let mut run = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let control;
        let escaped: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            0..=0x1f => {
                let n = usize::from(b);
                let digit = |d: usize| HEX.get(d).copied().unwrap_or(b'0');
                control = [b'\\', b'u', b'0', b'0', digit(n >> 4), digit(n & 15)];
                &control
            }
            _ => continue,
        };
        if run < i {
            put(out, bytes.get(run..i).unwrap_or_default(), max)?;
        }
        put(out, escaped, max)?;
        run = i + 1;
    }
    if run < bytes.len() {
        put(out, bytes.get(run..).unwrap_or_default(), max)?;
    }
    put(out, b"\"", max)
}

/// Parses only integer-metadata envelope JSON. Native PG json text is validated
/// independently as JSON syntax, with lexical duplicates and numbers preserved.
pub fn parse(bytes: &[u8], budget: &Budget<'_>, canonical: bool) -> Result<Json> {
    parse_with_depth(bytes, budget, canonical, budget.limits.depth)
}
/// Row wrappers are syntax, not JSONB semantic tree levels. An object child
/// contributes node/value-array/entry-object layers; row/cell/scalar overhead
/// contributes at most four more. Native cell validation still enforces the
/// unchanged selected semantic depth before exposing any row.
pub(crate) fn parse_row(bytes: &[u8], budget: &Budget<'_>, canonical: bool) -> Result<Json> {
    parse_with_depth(bytes, budget, canonical, row_depth(budget)?)
}
/// One cell of a row, with the row's depth allowance.
#[cfg(any(feature = "sql-sqlite", feature = "sql-pg"))]
pub(crate) fn parse_cell(bytes: &[u8], budget: &Budget<'_>, canonical: bool) -> Result<Json> {
    parse_with_depth(bytes, budget, canonical, row_depth(budget)?)
}
pub(crate) fn row_depth(budget: &Budget<'_>) -> Result<u64> {
    budget
        .limits
        .depth
        .checked_mul(3)
        .and_then(|depth| depth.checked_add(4))
        .ok_or_else(limit)
}
fn parse_with_depth(
    bytes: &[u8],
    budget: &Budget<'_>,
    canonical: bool,
    maximum_depth: u64,
) -> Result<Json> {
    parse_observed_depth(bytes, budget, canonical, maximum_depth, |_, _, _| Ok(()))
}
#[cfg(feature = "source-extraction")]
pub(crate) fn observe_structure(
    bytes: &[u8],
    budget: &Budget<'_>,
    row: bool,
    observer: impl FnMut(usize, usize, &'static str) -> Result<()>,
) -> Result<Json> {
    let depth = if row {
        row_depth(budget)?
    } else {
        budget.limits.depth
    };
    // Inventory retains the admitted original spelling. Row wrapper depth is
    // not a canonicality policy; the separately selected validator owns that.
    parse_observed_depth(bytes, budget, false, depth, observer)
}
fn parse_observed_depth<F: FnMut(usize, usize, &'static str) -> Result<()>>(
    bytes: &[u8],
    budget: &Budget<'_>,
    canonical: bool,
    maximum_depth: u64,
    observer: F,
) -> Result<Json> {
    budget.check()?;
    if bytes.len() as u64
        > budget
            .limits
            .schema_bytes
            .max(budget.limits.encoded_row_bytes)
    {
        return Err(limit());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| invalid("canonicalization_mismatch", "invalid UTF-8"))?;
    let mut p = Parser {
        bytes: text.as_bytes(),
        at: 0,
        budget,
        allocated: 0,
        frame_charged: 0,
        maximum_depth,
        observer,
    };
    let value = p.value()?;
    p.space();
    if p.at != bytes.len() {
        return Err(invalid("canonicalization_mismatch", "trailing JSON bytes"));
    }
    if canonical {
        p.release_frames()?;
        p.charge(frame_bytes::<Children<'_>>(maximum_depth)?)?;
        let mut matching = Matching { bytes, at: 0 };
        value.encode(&mut matching, bytes.len() as u64, Some(maximum_depth))?;
        put(&mut matching, b"\n", bytes.len() as u64)?;
        if matching.at != bytes.len() {
            return Err(invalid(
                "canonicalization_mismatch",
                "noncanonical trailing bytes",
            ));
        }
    }
    Ok(value)
}
struct Parser<'a, 'b, F> {
    bytes: &'a [u8],
    at: usize,
    budget: &'b Budget<'b>,
    allocated: u64,
    frame_charged: u64,
    maximum_depth: u64,
    observer: F,
}

struct Container {
    value: Json,
    key: String,
}

impl Container {
    fn end(&self) -> u8 {
        if matches!(self.value, Json::Array(_)) {
            b']'
        } else {
            b'}'
        }
    }
}

impl<F: FnMut(usize, usize, &'static str) -> Result<()>> Parser<'_, '_, F> {
    fn charge(&mut self, n: u64) -> Result<()> {
        self.allocated = self.allocated.checked_add(n).ok_or_else(limit)?;
        if self
            .allocated
            .checked_add(self.bytes.len() as u64)
            .is_none_or(|n| n > self.budget.working_bytes().unwrap_or(0))
        {
            return Err(limit());
        }
        Ok(())
    }
    fn release_frames(&mut self) -> Result<()> {
        self.allocated = self
            .allocated
            .checked_sub(self.frame_charged)
            .ok_or_else(limit)?;
        self.frame_charged = 0;
        Ok(())
    }

    fn reserve_parent(
        &mut self,
        parents: &mut Vec<(usize, Container)>,
        maximum: usize,
    ) -> Result<()> {
        if parents.len() < parents.capacity() {
            return Ok(());
        }
        let capacity = if parents.capacity() == 0 {
            1
        } else {
            parents.capacity().checked_mul(2).ok_or_else(limit)?
        }
        .min(maximum);
        let bytes = (capacity as u64)
            .checked_mul(std::mem::size_of::<(usize, Container)>() as u64)
            .ok_or_else(limit)?;
        self.charge(bytes)?;
        self.frame_charged = self.frame_charged.checked_add(bytes).ok_or_else(limit)?;
        parents
            .try_reserve_exact(capacity - parents.len())
            .map_err(|_| limit())
    }

    fn space(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        {
            self.at += 1;
        }
    }
    fn take(&mut self, b: u8) -> Result<()> {
        self.space();
        if self.bytes.get(self.at) != Some(&b) {
            return Err(invalid("canonicalization_mismatch", "invalid JSON token"));
        }
        self.at += 1;
        Ok(())
    }
    fn value(&mut self) -> Result<Json> {
        // Tagged JSONB may use three syntax levels per semantic level.
        let frame_capacity = usize::try_from(self.maximum_depth).map_err(|_| limit())?;
        let mut parents = Vec::new();
        self.charge(VALUE_BYTES)?;
        loop {
            self.budget.check()?;
            self.space();
            let mut start = self.at;
            let mut value = match self.bytes.get(self.at) {
                Some(b'[' | b'{') => {
                    let mut parent = Container {
                        value: if self.bytes[self.at] == b'[' {
                            Json::Array(Vec::new())
                        } else {
                            Json::Object(BTreeMap::new())
                        },
                        key: String::new(),
                    };
                    self.at += 1;
                    self.space();
                    if self.bytes.get(self.at) == Some(&parent.end()) {
                        self.at += 1;
                        parent.value
                    } else {
                        self.next_member(&mut parent)?;
                        if parents.len() == frame_capacity {
                            self.budget.check()?;
                            return Err(limit());
                        }
                        self.reserve_parent(&mut parents, frame_capacity)?;
                        parents.push((start, parent));
                        continue;
                    }
                }
                _ => self.scalar()?,
            };
            loop {
                let kind = match &value {
                    Json::Null => "null",
                    Json::Bool(_) => "bool",
                    Json::Integer(_) | Json::Unsigned(_) => "integer",
                    Json::String(_) => "string",
                    Json::Array(_) => "array",
                    Json::Object(_) => "object",
                };
                (self.observer)(start, self.at, kind)?;

                let Some((_, parent)) = parents.last_mut() else {
                    return Ok(value);
                };
                match &mut parent.value {
                    Json::Array(items) => {
                        items.push(value);
                    }
                    Json::Object(items) => {
                        items.insert(std::mem::take(&mut parent.key), value);
                    }
                    _ => unreachable!("open containers are arrays or objects"),
                }
                self.space();
                if self.bytes.get(self.at) == Some(&parent.end()) {
                    self.at += 1;
                    let (parent_start, parent) = parents.pop().ok_or_else(limit)?;
                    start = parent_start;
                    value = parent.value;
                } else {
                    self.take(b',')?;
                    self.next_member(parent)?;
                    break;
                }
            }
        }
    }

    fn next_member(&mut self, parent: &mut Container) -> Result<()> {
        if let Json::Object(items) = &parent.value {
            self.space();
            let start = self.at;
            parent.key = self.string()?;
            (self.observer)(start, self.at, "key")?;
            if items.contains_key(&parent.key) {
                return Err(invalid("duplicate_identity", "duplicate JSON key"));
            }
            self.charge(object_bytes(items.len() + 1) - object_bytes(items.len()))?;
            self.take(b':')?;
        } else if let Json::Array(items) = &mut parent.value {
            if items.len() == items.capacity() {
                let old = items.capacity() as u64;
                let additional = items.len().max(1);
                let new = items.len().checked_add(additional).ok_or_else(limit)?;
                // A moving reallocation holds both buffers until the copy finishes.
                self.charge((new as u64).checked_mul(VALUE_BYTES).ok_or_else(limit)?)?;
                items.try_reserve_exact(additional).map_err(|_| limit())?;
                self.allocated = self
                    .allocated
                    .checked_sub(old.checked_mul(VALUE_BYTES).ok_or_else(limit)?)
                    .ok_or_else(limit)?;
            }
        }
        Ok(())
    }

    fn scalar(&mut self) -> Result<Json> {
        match self.bytes.get(self.at).copied() {
            Some(b'n') => {
                self.literal(b"null")?;
                Ok(Json::Null)
            }
            Some(b't') => {
                self.literal(b"true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Ok(Json::Bool(false))
            }
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b'-' | b'0'..=b'9') => {
                let start = self.at;
                if self.bytes[self.at] == b'-' {
                    self.at += 1;
                }
                while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
                    self.at += 1;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.at])
                    .map_err(|_| invalid("canonicalization_mismatch", "integer"))?;
                if !minimal_integer(s) {
                    return Err(invalid(
                        "canonicalization_mismatch",
                        "nonminimal integer metadata",
                    ));
                }
                if let Ok(value) = s.parse::<i64>() {
                    Ok(Json::Integer(value))
                } else if !s.starts_with('-') {
                    Ok(Json::Unsigned(s.parse::<u64>().map_err(|_| limit())?))
                } else {
                    Err(limit())
                }
            }
            _ => Err(invalid("canonicalization_mismatch", "invalid JSON token")),
        }
    }
    fn literal(&mut self, s: &[u8]) -> Result<()> {
        if self.bytes.get(self.at..self.at + s.len()) != Some(s) {
            return Err(invalid("canonicalization_mismatch", "invalid JSON literal"));
        }
        self.at += s.len();
        Ok(())
    }
    fn string(&mut self) -> Result<String> {
        let start = self.at;
        self.take(b'"')?;
        let mut escaped = false;
        let mut has_escape = false;
        loop {
            let c = *self
                .bytes
                .get(self.at)
                .ok_or_else(|| invalid("canonicalization_mismatch", "unterminated string"))?;
            self.at += 1;
            if escaped {
                escaped = false;
                continue;
            }
            if c == b'\\' {
                escaped = true;
                has_escape = true;
            } else if c == b'"' {
                break;
            } else if c < 32 {
                return Err(invalid("canonicalization_mismatch", "unescaped control"));
            }
            if (self.at - start) as u64 > self.budget.limits.encoded_row_bytes {
                return Err(limit());
            }
        }
        let raw = &self.bytes[start..self.at];
        // Unescaped UTF-8 copies exactly once; escaped strings reserve the
        // decoder's conservative scratch/result upper bound before allocation.
        let reservation = if has_escape {
            3 * raw.len() as u64
        } else {
            (raw.len() - 2) as u64
        };
        self.charge(reservation)?;
        let value: String = if has_escape {
            serde_json::from_slice(raw).map_err(|_| {
                invalid("canonicalization_mismatch", "invalid Unicode string/escape")
            })?
        } else {
            let content = std::str::from_utf8(&raw[1..raw.len() - 1])
                .map_err(|_| invalid("canonicalization_mismatch", "invalid UTF-8 string"))?;
            let mut value = String::new();
            value
                .try_reserve_exact(content.len())
                .map_err(|_| limit())?;
            value.push_str(content);
            value
        };
        // The decoder's scratch is gone. Keep only the returned String capacity charged.
        self.allocated = self.allocated.checked_sub(reservation).ok_or_else(limit)?;
        self.charge(value.capacity() as u64)?;
        if value.len() as u64 > self.budget.limits.encoded_row_bytes {
            return Err(limit());
        }
        Ok(value)
    }
}
pub fn minimal_integer(s: &str) -> bool {
    s == "0" || {
        let digits = s.strip_prefix('-').unwrap_or(s);
        !digits.is_empty()
            && digits.as_bytes()[0] != b'0'
            && digits.bytes().all(|b| b.is_ascii_digit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use regen_core::{Cancellation, NeverCancel, contracts::Disposition};

    #[test]
    fn parser_reports_keys_in_source_order_and_values_on_completion() {
        let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
        let mut events = Vec::new();
        let input = b" {\"z\": [null, {}], \"a\":true } ";
        parse_observed_depth(input, &budget, false, 2, |start, end, kind| {
            events.push((start, end, kind));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            events,
            [
                (2, 5, "key"),
                (8, 12, "null"),
                (14, 16, "object"),
                (7, 17, "array"),
                (19, 22, "key"),
                (23, 27, "bool"),
                (1, 29, "object"),
            ]
        );

        events.clear();
        let result = parse_observed_depth(input, &budget, false, 1, |start, end, kind| {
            events.push((start, end, kind));
            Ok(())
        });
        assert_eq!(
            result.err().unwrap().disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(events, [(2, 5, "key")]);
    }

    #[test]
    fn shallow_and_malformed_inputs_do_not_pay_for_unused_frames() {
        let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
        let reserved = budget.working_bytes().unwrap() - 4096;
        let tight = budget.with_reserved(reserved).unwrap();
        assert!(parse(b"[]", &tight, false).is_ok());
        let error = parse(b"?", &tight, false).unwrap_err();
        assert_eq!(error.disposition, Disposition::InvalidInput);
        assert_eq!(error.code, "canonicalization_mismatch");
    }

    #[test]
    fn cancellation_precedes_the_depth_limit() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CancelOnFourthCheck(AtomicUsize);
        impl Cancellation for CancelOnFourthCheck {
            fn is_cancelled(&self) -> bool {
                self.0.fetch_add(1, Ordering::SeqCst) >= 3
            }
        }

        let cancellation = CancelOnFourthCheck(AtomicUsize::new(0));
        let budget = Budget::new(Limits::default(), &cancellation).unwrap();
        let error =
            parse_observed_depth(b"[[null]]", &budget, false, 1, |_, _, _| Ok(())).unwrap_err();
        assert_eq!(error.disposition, Disposition::Cancelled);
    }

    #[test]
    fn teardown_visits_a_deep_spine_with_a_wide_tail_once() {
        let mut value = Json::Array(vec![Json::Null; 4096]);
        for _ in 0..196 {
            value = Json::Array(vec![value]);
        }
        let nodes = value.node_count();
        let mut visited = 0;
        tear_down(&mut value, || visited += 1);
        assert_eq!(visited, nodes);
        assert!(matches!(&value, Json::Array(values) if values.is_empty()));
    }

    #[test]
    fn debug_preserves_derived_spelling() {
        let value = Json::object([("a", Json::Array(vec![Json::Bool(true)]))]);
        assert_eq!(
            format!("{value:?}"),
            r#"Object({"a": Array([Bool(true)])})"#
        );
        assert_eq!(
            format!("{value:#?}"),
            concat!(
                "Object(\n",
                "    {\n",
                "        \"a\": Array(\n",
                "            [\n",
                "                Bool(\n",
                "                    true,\n",
                "                ),\n",
                "            ],\n",
                "        ),\n",
                "    },\n",
                ")"
            )
        );
    }

    #[test]
    fn retained_storage_distinguishes_inline_values_array_capacity_and_sparse_objects() {
        assert_eq!(Json::Null.memory_bytes(), VALUE_BYTES);
        assert_eq!(
            Json::Array(Vec::with_capacity(12)).memory_bytes(),
            13 * VALUE_BYTES
        );
        let key = String::with_capacity(20);
        let value = Json::Object(BTreeMap::from([(
            key,
            Json::String(String::with_capacity(30)),
        )]));
        assert_eq!(value.memory_bytes(), VALUE_BYTES + object_bytes(1) + 50);
    }

    #[test]
    fn array_growth_charges_both_buffers_until_reallocation_finishes() {
        let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
        let text = format!("[{}0]", "0,".repeat(64));
        // The 65th element grows 64 slots to 128; this peak exceeds the 4 KiB budget floor.
        let peak = text.len() as u64 + size_of::<(usize, Container)>() as u64 + 193 * VALUE_BYTES;
        let reserved = budget.working_bytes().unwrap() - peak;
        assert!(
            parse(
                text.as_bytes(),
                &budget.with_reserved(reserved).unwrap(),
                false
            )
            .is_ok()
        );
        assert_eq!(
            parse(
                text.as_bytes(),
                &budget.with_reserved(reserved + 1).unwrap(),
                false
            )
            .unwrap_err()
            .disposition,
            Disposition::LimitExceeded
        );
    }

    #[test]
    fn parser_charges_peak_frames_with_tree_storage() {
        std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(|| {
                let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
                let frame_size = std::mem::size_of::<(usize, Container)>() as u64;
                let frame_charge = |depth: usize| {
                    let mut capacity = 0;
                    let mut charged = 0;
                    while capacity < depth {
                        capacity = if capacity == 0 {
                            1
                        } else {
                            (capacity * 2).min(depth)
                        };
                        charged += capacity as u64 * frame_size;
                    }
                    charged
                };
                let text = format!(r#"{{"k":["{}"]}}"#, "x".repeat(2048));
                let charged = text.len() as u64
                    + frame_charge(2)
                    + 2 * VALUE_BYTES
                    + object_bytes(1)
                    + 1
                    + 2048;
                let reserved = budget.working_bytes().unwrap() - charged;
                assert!(
                    parse(
                        text.as_bytes(),
                        &budget.with_reserved(reserved).unwrap(),
                        false
                    )
                    .is_ok()
                );
                let error = parse(
                    text.as_bytes(),
                    &budget.with_reserved(reserved + 1).unwrap(),
                    false,
                )
                .unwrap_err();
                assert_eq!(error.disposition, Disposition::LimitExceeded);

                let depth = budget.limits.depth as usize;
                let nested = format!("{}null{}", "[".repeat(depth), "]".repeat(depth));
                let charged =
                    nested.len() as u64 + frame_charge(depth) + (depth as u64 + 1) * VALUE_BYTES;
                let reserved = budget.working_bytes().unwrap() - charged;
                assert!(
                    parse(
                        nested.as_bytes(),
                        &budget.with_reserved(reserved).unwrap(),
                        false
                    )
                    .is_ok()
                );
                let error = parse(
                    nested.as_bytes(),
                    &budget.with_reserved(reserved + 1).unwrap(),
                    false,
                )
                .unwrap_err();
                assert_eq!(error.disposition, Disposition::LimitExceeded);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
