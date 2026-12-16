// SPDX-License-Identifier: Apache-2.0
//! What `regen_measure_set` returns for a set the command installed.
use serde_json::Value;
use std::path::Path;

/// The bytes `regen_measure_set` returns for the set installed at `file`: `regen.mcp-measure-set/1` with the set
/// and, for each member with a record, its installed `members/ID.metrics.json`.
pub(crate) fn measured_set(file: &Path) -> std::io::Result<Vec<u8>> {
    let set = std::fs::read(file)?;
    let listed: Value = serde_json::from_slice(&set)?;
    let mut reply = br#"{"format":"regen.mcp-measure-set/1","metrics_set":"#.to_vec();
    reply.extend_from_slice(&set);
    reply.extend_from_slice(br#","members":["#);
    let members = file.parent().unwrap_or(file).join("members");
    for (at, id) in listed
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|member| member.get("record_sha256").is_some_and(Value::is_string))
        .filter_map(|member| member.get("id").and_then(Value::as_str))
        .enumerate()
    {
        if at > 0 {
            reply.push(b',');
        }
        reply.extend_from_slice(br#"{"id":"#);
        reply.extend_from_slice(&serde_json::to_vec(id)?);
        reply.extend_from_slice(br#","metrics":"#);
        reply.extend_from_slice(&std::fs::read(members.join(format!("{id}.metrics.json")))?);
        reply.push(b'}');
    }
    reply.extend_from_slice(b"]}");
    Ok(reply)
}
