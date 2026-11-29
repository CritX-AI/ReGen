// SPDX-License-Identifier: Apache-2.0
//! Two passes over borrowed wire slices: validate/count first, allocate second.
//! No JSON DOM, escaped-string scratch, size-hint growth or serialized-size factor.
use super::*;
type RawValue = str;
use std::mem::size_of;

fn invalid() -> Error {
    Error::new(
        Disposition::ProviderError,
        "native_result",
        "invalid, duplicate, unknown or missing native result field",
    )
}
fn whitespace(text: &str) -> &str {
    text.trim_start_matches([' ', '\n', '\r', '\t'])
}
fn raw(text: &str) -> Result<&RawValue> {
    let mut rest = whitespace(text);
    let value = next(&mut rest)?;
    if !whitespace(rest).is_empty() {
        return Err(invalid());
    }
    Ok(value)
}
fn scan(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    // The existing closed NativeResult shape has at most four container levels.
    // Check delimiters with fixed stack storage before either typed pass.
    let mut stack = [0u8; 4];
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut atom = false;
    let mut nodes = 0u64;
    let mut node = |depth: usize| -> Result<()> {
        if depth as u64 > limits.depth {
            return Err(Error::limit("native control depth"));
        }
        nodes = nodes
            .checked_add(1)
            .filter(|n| *n <= limits.units)
            .ok_or_else(|| Error::limit("native control value count"))?;
        Ok(())
    };
    for (n, b) in bytes.iter().copied().enumerate() {
        if n % 4096 == 0 {
            cancelled(cancel)?;
        }
        if quoted {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                quoted = false;
                if bytes[n + 1..]
                    .iter()
                    .copied()
                    .find(|b| !matches!(*b, b' ' | b'\n' | b'\r' | b'\t'))
                    != Some(b':')
                {
                    node(depth)?;
                }
            }
            continue;
        }
        match b {
            b'"' => {
                quoted = true;
                atom = false;
            }
            b'[' | b'{' => {
                node(depth)?;
                if depth == stack.len() {
                    return Err(invalid());
                }
                stack[depth] = b;
                depth += 1;
                atom = false;
            }
            b']' | b'}' => {
                if depth == 0
                    || (stack[depth - 1], b) != (b'[', b']')
                        && (stack[depth - 1], b) != (b'{', b'}')
                {
                    return Err(invalid());
                }
                depth -= 1;
                atom = false;
            }
            b',' | b':' | b' ' | b'\n' | b'\r' | b'\t' => atom = false,
            _ => {
                if !atom {
                    node(depth)?;
                    atom = true;
                }
            }
        }
    }
    if quoted || depth != 0 {
        return Err(invalid());
    }
    Ok(())
}
fn next<'a>(text: &mut &'a str) -> Result<&'a RawValue> {
    *text = whitespace(text);
    let source = *text;
    let first = *source.as_bytes().first().ok_or_else(invalid)?;
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut end = source.len();
    for (i, b) in source.bytes().enumerate() {
        if quoted {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                quoted = false;
                if first == b'"' && depth == 0 {
                    end = i + 1;
                    break;
                }
            }
        } else {
            match b {
                b'"' => quoted = true,
                b'[' | b'{' => depth = depth.checked_add(1).ok_or_else(invalid)?,
                b']' | b'}' => {
                    if depth == 0 {
                        end = i;
                        break;
                    }
                    depth -= 1;
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                b',' | b':' | b' ' | b'\n' | b'\r' | b'\t' if depth == 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
    }
    if quoted || depth != 0 || end == 0 {
        return Err(invalid());
    }
    *text = &source[end..];
    Ok(&source[..end])
}
fn inside(value: &RawValue, open: char, close: char) -> Result<&str> {
    value
        .strip_prefix(open)
        .and_then(|s| s.strip_suffix(close))
        .ok_or_else(invalid)
}
fn separator(text: &mut &str) -> Result<bool> {
    *text = whitespace(text);
    if text.is_empty() {
        return Ok(false);
    }
    *text = whitespace(text.strip_prefix(',').ok_or_else(invalid)?);
    if text.is_empty() {
        return Err(invalid());
    }
    Ok(true)
}
fn fields<'a, const N: usize>(
    value: &'a RawValue,
    names: [&str; N],
    optional: &[usize],
) -> Result<[Option<&'a RawValue>; N]> {
    let mut text = whitespace(inside(value, '{', '}')?);
    let mut values = [None; N];
    while !text.is_empty() {
        let key = next(&mut text)?;
        let mut index = None;
        for (n, name) in names.iter().enumerate() {
            if text_equal(key, name)? {
                index = Some(n);
                break;
            }
        }
        let index = index.ok_or_else(invalid)?;
        if values[index].is_some() {
            return Err(invalid());
        }
        text = whitespace(whitespace(text).strip_prefix(':').ok_or_else(invalid)?);
        values[index] = Some(next(&mut text)?);
        if !separator(&mut text)? {
            break;
        }
    }
    if values
        .iter()
        .enumerate()
        .any(|(n, v)| v.is_none() && !optional.contains(&n))
    {
        return Err(invalid());
    }
    Ok(values)
}
fn required(value: Option<&RawValue>) -> Result<&RawValue> {
    value.ok_or_else(invalid)
}

// Decode and validate JSON strings without materializing them in the count pass.
// This includes escaped object keys and paired Unicode escapes.
fn chars(value: &RawValue, mut emit: impl FnMut(char) -> Result<()>) -> Result<()> {
    let mut source = inside(value, '"', '"')?.chars();
    while let Some(c) = source.next() {
        if c < '\u{20}' || c == '"' {
            return Err(invalid());
        }
        let c = if c != '\\' {
            c
        } else {
            match source.next().ok_or_else(invalid)? {
                '"' => '"',
                '\\' => '\\',
                '/' => '/',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => {
                    let mut hex = || -> Result<u32> {
                        let mut n = 0;
                        for _ in 0..4 {
                            n = n * 16
                                + source
                                    .next()
                                    .and_then(|c| c.to_digit(16))
                                    .ok_or_else(invalid)?;
                        }
                        Ok(n)
                    };
                    let first = hex()?;
                    let scalar = if (0xd800..=0xdbff).contains(&first) {
                        if source.next() != Some('\\') || source.next() != Some('u') {
                            return Err(invalid());
                        }
                        let mut low = 0;
                        for _ in 0..4 {
                            low = low * 16
                                + source
                                    .next()
                                    .and_then(|c| c.to_digit(16))
                                    .ok_or_else(invalid)?;
                        }
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return Err(invalid());
                        }
                        0x10000 + ((first - 0xd800) << 10) + (low - 0xdc00)
                    } else {
                        first
                    };
                    char::from_u32(scalar).ok_or_else(invalid)?
                }
                _ => return Err(invalid()),
            }
        };
        emit(c)?;
    }
    Ok(())
}
fn text_equal(value: &RawValue, expected: &str) -> Result<bool> {
    let mut expected = expected.chars();
    let mut equal = true;
    chars(value, |c| {
        equal &= expected.next() == Some(c);
        Ok(())
    })?;
    Ok(equal && expected.next().is_none())
}
fn scalar<T: Copy>(value: &RawValue, variants: &[(&str, T)]) -> Result<T> {
    for (name, item) in variants {
        if text_equal(value, name)? {
            return Ok(*item);
        }
    }
    Err(invalid())
}
fn language(value: &RawValue) -> Result<Language> {
    scalar(
        value,
        &[
            ("copy", Language::Copy),
            ("css", Language::Css),
            ("javascript", Language::Javascript),
            ("scss", Language::Scss),
            ("sass", Language::Sass),
        ],
    )
}
fn number(value: &RawValue) -> Result<usize> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    value.parse().map_err(|_| invalid())
}
fn offset(value: &RawValue) -> Result<Option<usize>> {
    if value == "null" {
        Ok(None)
    } else {
        number(value).map(Some)
    }
}
struct Pass<'a> {
    build: bool,
    bytes: u64,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
}
impl Pass<'_> {
    fn add(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(bytes as u64)
            .filter(|n| *n <= self.limits.memory_bytes)
            .ok_or_else(|| Error::limit("native typed retained allocation"))?;
        Ok(())
    }
    fn string(&mut self, value: &RawValue) -> Result<String> {
        let mut length = 0usize;
        chars(value, |c| {
            length = length
                .checked_add(c.len_utf8())
                .ok_or_else(|| Error::limit("native string length"))?;
            Ok(())
        })?;
        self.add(length)?;
        let mut result = String::new();
        if self.build {
            result
                .try_reserve_exact(length)
                .map_err(|_| Error::limit("native string allocation"))?;
            chars(value, |c| {
                result.push(c);
                Ok(())
            })?;
        }
        Ok(result)
    }
    fn optional_string(&mut self, value: Option<&RawValue>) -> Result<Option<String>> {
        match value {
            None => Ok(None),
            Some("null") => Ok(None),
            Some(v) => self.string(v).map(Some),
        }
    }
    fn array<T>(
        &mut self,
        value: &RawValue,
        maximum: u64,
        mut parse: impl FnMut(&mut Self, &RawValue) -> Result<T>,
    ) -> Result<Vec<T>> {
        let source = inside(value, '[', ']')?;
        let mut text = whitespace(source);
        let mut count = 0usize;
        while !text.is_empty() {
            cancelled(self.cancel)?;
            next(&mut text)?;
            count = count
                .checked_add(1)
                .filter(|n| *n as u64 <= maximum)
                .ok_or_else(|| Error::limit("native typed array population"))?;
            if !separator(&mut text)? {
                break;
            }
        }
        self.add(
            count
                .checked_mul(size_of::<T>())
                .ok_or_else(|| Error::limit("native typed array bytes"))?,
        )?;
        let mut result = Vec::new();
        if self.build {
            result
                .try_reserve_exact(count)
                .map_err(|_| Error::limit("native typed array allocation"))?;
        }
        text = whitespace(source);
        while !text.is_empty() {
            cancelled(self.cancel)?;
            let value = parse(self, next(&mut text)?)?;
            if self.build {
                result.push(value);
            }
            if !separator(&mut text)? {
                break;
            }
        }
        Ok(result)
    }
    fn event(&mut self, value: &RawValue) -> Result<Event> {
        let f = fields(
            value,
            [
                "universe",
                "kind",
                "start",
                "end",
                "path",
                "value",
                "value_encoding",
                "path_encodings",
                "artifact",
            ],
            &[8],
        )?;
        Ok(Event {
            universe: scalar(
                required(f[0])?,
                &[
                    ("source_bytes", Universe::SourceBytes),
                    ("lexical_trivia", Universe::LexicalTrivia),
                    ("syntax", Universe::Syntax),
                    ("typed_values", Universe::TypedValues),
                    ("domain_obligations", Universe::DomainObligations),
                    ("program_branches", Universe::ProgramBranches),
                ],
            )?,
            kind: self.string(required(f[1])?)?,
            start: offset(required(f[2])?)?,
            end: offset(required(f[3])?)?,
            path: self.array(required(f[4])?, self.limits.units, Self::string)?,
            value: self.string(required(f[5])?)?,
            value_encoding: self.string(required(f[6])?)?,
            path_encodings: self.array(required(f[7])?, self.limits.units, Self::string)?,
            artifact: self.optional_string(f[8])?,
        })
    }
    fn import(&mut self, value: &RawValue) -> Result<Import> {
        let f = fields(
            value,
            [
                "request",
                "request_encoding",
                "kind",
                "start",
                "end",
                "target",
                "artifact",
                "language",
            ],
            &[5, 6, 7],
        )?;
        Ok(Import {
            request: self.string(required(f[0])?)?,
            request_encoding: self.string(required(f[1])?)?,
            kind: self.string(required(f[2])?)?,
            start: offset(required(f[3])?)?,
            end: offset(required(f[4])?)?,
            target: self.optional_string(f[5])?,
            artifact: self.optional_string(f[6])?,
            language: match f[7] {
                None | Some("null") => None,
                Some(v) => Some(language(v)?),
            },
        })
    }
    fn fragment(&mut self, value: &RawValue) -> Result<DependencyFragment> {
        let f = fields(
            value,
            [
                "css",
                "css_encoding",
                "artifact",
                "start",
                "end",
                "import_rule",
            ],
            &[],
        )?;
        Ok(DependencyFragment {
            css: self.string(required(f[0])?)?,
            css_encoding: self.string(required(f[1])?)?,
            artifact: self.string(required(f[2])?)?,
            start: number(required(f[3])?)?,
            end: number(required(f[4])?)?,
            import_rule: match required(f[5])? {
                "true" => true,
                "false" => false,
                _ => return Err(invalid()),
            },
        })
    }
    fn result(&mut self, value: &RawValue) -> Result<NativeResult> {
        let f = fields(
            value,
            [
                "format",
                "disposition",
                "output",
                "output_encoding",
                "events",
                "imports",
                "diagnostics",
                "dependency_fragments",
            ],
            &[],
        )?;
        self.add(size_of::<NativeResult>())?;
        // Reserve a single later decoded-output workspace as well. UTF8 hex is
        // at most half its wire string; UTF16 hex at most 3 bytes per code unit.
        // The full encoded JSON string length is therefore a safe byte bound.
        if !text_equal(required(f[3])?, "text")? {
            self.add(required(f[2])?.len())?;
        }
        Ok(NativeResult {
            format: self.string(required(f[0])?)?,
            disposition: scalar(
                required(f[1])?,
                &[
                    ("completed", Disposition::Completed),
                    ("unsupported", Disposition::Unsupported),
                    ("invalid_input", Disposition::InvalidInput),
                    ("dependency_incomplete", Disposition::DependencyIncomplete),
                    ("limit_exceeded", Disposition::LimitExceeded),
                    ("cancelled", Disposition::Cancelled),
                    ("timeout", Disposition::Timeout),
                    ("protocol_error", Disposition::ProtocolError),
                    ("provider_error", Disposition::ProviderError),
                ],
            )?,
            output: self.string(required(f[2])?)?,
            output_encoding: self.string(required(f[3])?)?,
            events: self.array(required(f[4])?, self.limits.units, Self::event)?,
            imports: self.array(required(f[5])?, self.limits.units, Self::import)?,
            diagnostics: self.array(required(f[6])?, self.limits.diagnostics, Self::string)?,
            dependency_fragments: self.array(required(f[7])?, self.limits.units, Self::fragment)?,
        })
    }
}
pub(super) fn decode(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    budget: &Retention,
) -> Result<NativeResult> {
    cancelled(cancel)?;
    if bytes.len() as u64
        > limits
            .stream_bytes
            .min(limits.input_resource_bytes)
            .min(limits.memory_bytes)
    {
        return Err(Error::limit("native control input bytes"));
    }
    scan(bytes, limits, cancel)?;
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let value = raw(text)?;
    let mut count = Pass {
        build: false,
        bytes: 0,
        limits,
        cancel,
    };
    count.result(value)?;
    budget.admit(count.bytes)?;
    let mut build = Pass {
        build: true,
        bytes: 0,
        limits,
        cancel,
    };
    build.result(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Never;
    impl Cancellation for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    fn sample() -> NativeResult {
        NativeResult {
            format: "regen.asset-native-result/1".into(),
            disposition: Disposition::Completed,
            output: "\"😀\n".into(),
            output_encoding: "text".into(),
            events: vec![Event {
                universe: Universe::TypedValues,
                kind: "native".into(),
                start: None,
                end: None,
                path: vec!["escaped\n😀".into()],
                value: "\0".into(),
                value_encoding: "text".into(),
                path_encodings: vec!["text".into()],
                artifact: Some("entry".into()),
            }],
            imports: vec![],
            diagnostics: vec![],
            dependency_fragments: vec![],
        }
    }
    #[test]
    fn typed_count_admits_before_materializing_and_is_cumulative() {
        let limits = Limits::bounded();
        let bytes = serde_json::to_vec(&sample()).unwrap();
        let value = raw(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let mut pass = Pass {
            build: false,
            bytes: 0,
            limits: &limits,
            cancel: &Never,
        };
        pass.result(value).unwrap();
        let budget = Retention::new(pass.bytes);
        let result = decode(&bytes, &limits, &Never, &budget).unwrap();
        assert_eq!(serde_json::to_vec(&result).unwrap(), bytes);
        assert_eq!(budget.remaining(), 0);
        let error = decode(&bytes, &limits, &Never, &budget).unwrap_err();
        assert_eq!(error.disposition, Disposition::LimitExceeded);
        assert_eq!(error.code, "limit_exceeded");
        let small = Retention::new(pass.bytes - 1);
        assert_eq!(
            decode(&bytes, &limits, &Never, &small)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(small.remaining(), pass.bytes - 1);
    }
    #[test]
    fn escaped_duplicate_keys_and_non_scalar_strings_reject() {
        let limits = Limits::bounded();
        let bytes = serde_json::to_string(&sample()).unwrap();
        let duplicate =
            bytes.replacen("{", "{\"\\u0066ormat\":\"regen.asset-native-result/1\",", 1);
        assert_eq!(
            decode(
                duplicate.as_bytes(),
                &limits,
                &Never,
                &Retention::new(limits.memory_bytes)
            )
            .unwrap_err()
            .code,
            "native_result"
        );
        let malformed = bytes.replace("escaped\\n😀", "\\ud800");
        assert!(
            decode(
                malformed.as_bytes(),
                &limits,
                &Never,
                &Retention::new(limits.memory_bytes)
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod control_count_tests {
    use super::*;
    struct Never;
    impl Cancellation for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    fn nodes(value: &serde_json::Value) -> u64 {
        1 + match value {
            serde_json::Value::Array(a) => a.iter().map(nodes).sum::<u64>(),
            serde_json::Value::Object(o) => o.values().map(nodes).sum::<u64>(),
            _ => 0,
        }
    }
    #[test]
    fn inherited_json_value_count_and_depth_are_checked_without_a_dom() {
        let bytes=br#"{"format":"regen.asset-native-result/1","disposition":"completed","output":"","output_encoding":"text","events":[],"imports":[],"diagnostics":["escaped \"quote\""],"dependency_fragments":[]}"#;
        let value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let count = nodes(&value);
        let mut limits = Limits::bounded();
        limits.units = count;
        assert!(decode(bytes, &limits, &Never, &Retention::new(limits.memory_bytes)).is_ok());
        limits.units = count - 1;
        assert_eq!(
            decode(bytes, &limits, &Never, &Retention::new(limits.memory_bytes))
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        limits.units = count;
        limits.depth = 1;
        assert_eq!(
            decode(bytes, &limits, &Never, &Retention::new(limits.memory_bytes))
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
    }
}
