// SPDX-License-Identifier: Apache-2.0
//! Bounded raw-stdin indexing. No root, adapter, filesystem, PATH discovery or
//! executable hooks are consulted; format selection is explicit.
use regen_core::{BoundedBytes, Error, NeverCancel, Result, contracts::Limits};
use regen_formats::Profile;
use std::io::{Read, Write};

pub fn run(format: &str, input: impl Read, limits: &Limits) -> Result<Vec<u8>> {
    limits.validate()?;
    let profile = match format {
        "json" => Profile::Json,
        "yaml" => Profile::Yaml,
        "toml" => Profile::Toml,
        "jsonl" => Profile::Jsonl,
        "csv" => Profile::Csv,
        "tsv" => Profile::Tsv,
        "commonmark" => Profile::CommonMark,
        "yaml-frontmatter" => Profile::YamlFrontmatter,
        "toml-frontmatter" => Profile::TomlFrontmatter,
        _ => {
            return Err(Error::invalid(
                "source_index",
                "explicit unsupported source format",
            ));
        }
    };
    let maximum = limits
        .stream_bytes
        .min(limits.input_resource_bytes)
        .min(limits.memory_bytes / 16)
        .min(8 * 1024 * 1024);
    let mut bytes = Vec::new();
    input
        .take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::invalid("stdin", e.to_string()))?;
    if bytes.len() as u64 > maximum {
        return Err(Error::limit(format!(
            "source-index stdin: more than {maximum} bytes; index a smaller document"
        )));
    }
    let mut output = BoundedBytes::new(
        limits
            .report_bytes
            .min(limits.memory_bytes / 16)
            .min(16 * 1024 * 1024),
    );
    let header = serde_json::json!({"format":"regen.source-index/1","source_format":format,"sha256":regen_core::sha256(&bytes),"bytes":bytes.len()});
    let mut header =
        serde_json::to_vec(&header).map_err(|e| Error::invalid("source_index", e.to_string()))?;
    header.pop();
    output
        .write_all(&header)
        .and_then(|_| output.write_all(b",\"nodes\":["))
        .map_err(|e| Error::limit(e.to_string()))?;
    let mut first = true;
    let mut count = 0u64;
    regen_formats::source_index(
        profile,
        &bytes,
        "editor-buffer",
        limits,
        &NeverCancel,
        |node| {
            count += 1;
            if count > limits.units.min(100000) {
                return Err(Error::limit(format!(
                    "source-index: at least {count} nodes, allowed {}",
                    limits.units.min(100000)
                )));
            }
            if !first {
                output
                    .write_all(b",")
                    .map_err(|e| Error::limit(e.to_string()))?;
            }
            first = false;
            serde_json::to_writer(&mut output, node).map_err(|e| Error::limit(e.to_string()))
        },
    )?;
    output
        .write_all(b"]}\n")
        .map_err(|e| Error::limit(e.to_string()))?;
    Ok(output.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_index_binds_raw_stdin_and_explicit_format() {
        let source = b"{\"title\":\"value\"}\r\n";
        let output = run("json", source.as_slice(), &Limits::bounded()).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(value["format"], "regen.source-index/1");
        assert_eq!(value["sha256"], regen_core::sha256(source));
        assert_eq!(
            value["nodes"][0]["address"],
            serde_json::json!([{"kind":"value","value":"title"}])
        );
        assert!(run("custom", source.as_slice(), &Limits::bounded()).is_err());
        assert!(run("json", b"{".as_slice(), &Limits::bounded()).is_err());
    }
    #[test]
    fn raw_stdin_is_bounded_before_native_parser() {
        let mut limits = Limits::bounded();
        limits.stream_bytes = 4;
        assert!(run("json", b"{\"a\":1}".as_slice(), &limits).is_err());
    }
}
