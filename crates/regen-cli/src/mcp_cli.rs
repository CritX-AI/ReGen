// SPDX-License-Identifier: Apache-2.0
//! `regen mcp [--root DIR]`: the operations `regen capabilities` lists with a
//! tool, as Model Context Protocol tools on standard input and output. Twelve
//! tools (`regen_capabilities`, `regen_convert`, `regen_rules`, `regen_model`,
//! `regen_measure`, `regen_measure_set`, `regen_trace`, `regen_map`, `regen_requirement_set`, `regen_source_index`, `regen_workload`, `regen_edit`), each returning the
//! record its command gives for the same bytes and parameters, in the view the
//! caller asks for, or the failure document of the command.
//!
//! The server creates no state and no authority. It launches no process, opens
//! no connection and writes no file of the caller's; while a call keeps a complete record it builds it in an
//! unnamed temporary file (Linux) or a private temporary directory removed after the call. It reads its own
//! executable once, because
//! every evaluation record binds the package identity of the executable that
//! ran. Started with `--root`, an absolute directory its operator fixes, it
//! also reads the files under that directory a call names, as the commands
//! read them; no request can name or change the root. The protocol is written
//! here over `serde_json` and the standard library: the feature `mcp` selects
//! no dependency. Metrics are development signals: a result is not
//! qualification, Domain Acceptance or permission to publish.
use super::*;

#[cfg(feature = "mcp")]
#[path = "mcp/schema.rs"]
mod schema;
#[cfg(feature = "mcp")]
#[path = "mcp/server.rs"]
mod server;
#[cfg(feature = "mcp")]
#[path = "mcp/tools.rs"]
mod tools;
#[cfg(feature = "mcp")]
#[path = "mcp/wire.rs"]
mod wire;

/// Serve until standard input ends. Standard output carries protocol messages only.
#[cfg(feature = "mcp")]
pub(super) fn run(args: &Args) -> Result<u8> {
    args.allowed(&["--root"], false)?;
    if args.json {
        return Err(Error::invalid(
            "usage",
            "regen mcp takes --root DIR and nothing else",
        ));
    }
    // The root is the operator's: fixed here, absolute so that it does not depend on where the host started the server.
    let root = args
        .values
        .get("--root")
        .map(|root| {
            if !Path::new(root).is_absolute() {
                return Err(Error::invalid(
                    "usage",
                    "--root requires an absolute directory",
                ));
            }
            HostRoot::authorize(Path::new(root))
        })
        .transpose()?;
    // The evidence level a call states no level for is the environment's as the server starts.
    Ok(serve(io::stdin().lock(), io::stdout(), root))
}

#[cfg(feature = "mcp")]
pub(super) fn serve(
    input: impl io::BufRead,
    output: impl Write + Send + 'static,
    root: Option<HostRoot>,
) -> u8 {
    served::sample_environment();
    server::serve(input, output, root)
}
#[cfg(not(feature = "mcp"))]
pub(super) fn run(_: &Args) -> Result<u8> {
    Err(Error::new(
        Disposition::Unsupported,
        "mcp_unavailable",
        "regen mcp requires the mcp feature of regen-cli, which this build was made without",
    ))
}

#[cfg(all(test, feature = "mcp"))]
mod tests {
    use super::{schema, tools};
    use serde_json::{Value, json};

    #[test]
    fn a_contract_outside_the_closed_subset_does_not_load() {
        assert!(schema::loads(
            &json!({"type":"object","additionalProperties":false,"required":["a"],"properties":{"a":{"type":"string","pattern":"^[a-z]{1,4}$"}}})
        ));
        assert!(schema::loads(
            &json!({"type":"object","additionalProperties":false,"properties":{"a":{"$ref":"#/$defs/part","description":"named once"}},"$defs":{"part":{"type":"object","additionalProperties":false}},"examples":[{}]})
        ));
        for refused in [
            json!({"type":"object"}),
            json!({"type":"object","additionalProperties":true}),
            json!({"type":"number"}),
            json!({"type":"string","format":"uri"}),
            json!({"type":"string","pattern":"a|b"}),
            json!({"type":"object","additionalProperties":false,"required":["a"]}),
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"oneOf":[]}}}),
            // A reference names a definition of the contract, stands alone, and a definition is never open.
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"$ref":"#/$defs/absent"}}}),
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"$ref":"https://example.invalid/a"}}}),
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"$ref":"#/$defs/part","type":"string"}},"$defs":{"part":{"type":"string"}}}),
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"$ref":"#/$defs/part"}},"$defs":{"part":{"type":"object"}}}),
            json!({"type":"object","additionalProperties":false,"properties":{"a":{"type":"object","additionalProperties":false,"$defs":{}}}}),
        ] {
            assert!(!schema::loads(&refused), "{refused}");
        }
    }
    #[test]
    fn arguments_are_held_to_shape_and_bounds() {
        use schema::Violation::{Limit, Shape};
        let contract = json!({"type":"object","additionalProperties":false,"required":["id"],"properties":{"id":{"type":"string","pattern":"^[a-z0-9][a-z0-9-]{0,3}$"},"n":{"type":"integer","minimum":2,"maximum":4},
            "on":{"type":"boolean"},"list":{"type":"array","minItems":1,"maxItems":2,"items":{"enum":["a","b"]}},"text":{"type":"string","minLength":1,"maxLength":3},"part":{"$ref":"#/$defs/part"}},
            "$defs":{"part":{"type":"object","additionalProperties":false,"properties":{"content":{"type":"string","maxLength":2}}}}});
        for accepted in [
            json!({"id":"a"}),
            json!({"id":"a-1","n":2,"on":false,"list":["a","b"],"text":"äöü","part":{"content":"ab"}}),
        ] {
            assert_eq!(schema::conforms(&contract, &accepted), Ok(()), "{accepted}");
        }
        for (refused, why, pointer, keyword) in [
            (json!({}), Shape, "", "required"),
            (
                json!({"id":"a","path":"/etc/passwd"}),
                Shape,
                "",
                "additionalProperties",
            ),
            (json!({"id":"-a"}), Shape, "/id", "pattern"),
            (json!({"id":"abcde"}), Shape, "/id", "pattern"),
            (json!({"id":1}), Shape, "/id", "type"),
            (json!({"id":"a","n":1}), Shape, "/n", "minimum"),
            (
                json!({"id":"a","n":5}),
                Limit {
                    observed: 5,
                    allowed: 4,
                },
                "/n",
                "maximum",
            ),
            (json!({"id":"a","n":2.5}), Shape, "/n", "type"),
            (json!({"id":"a","on":"yes"}), Shape, "/on", "type"),
            (json!({"id":"a","list":[]}), Shape, "/list", "minItems"),
            (
                json!({"id":"a","list":["a","b","a"]}),
                Limit {
                    observed: 3,
                    allowed: 2,
                },
                "/list",
                "maxItems",
            ),
            (json!({"id":"a","list":["a","c"]}), Shape, "/list/1", "enum"),
            (json!({"id":"a","text":""}), Shape, "/text", "minLength"),
            (
                json!({"id":"a","text":"abcd"}),
                Limit {
                    observed: 4,
                    allowed: 3,
                },
                "/text",
                "maxLength",
            ),
            (json!(["id"]), Shape, "", "type"),
            // A fault under a definition is placed where the arguments are, and a member the contract does not name is placed at its parent.
            (
                json!({"id":"a","part":{"content":"abc"}}),
                Limit {
                    observed: 3,
                    allowed: 2,
                },
                "/part/content",
                "maxLength",
            ),
            (
                json!({"id":"a","part":{"PRIVATE":1}}),
                Shape,
                "/part",
                "additionalProperties",
            ),
        ] {
            assert_eq!(
                schema::conforms(&contract, &refused),
                Err(schema::Fault {
                    kind: why,
                    pointer: pointer.to_owned(),
                    keyword
                }),
                "{refused}"
            );
        }
    }
    #[test]
    fn the_conversion_options_name_each_optional_formats_feature() {
        let options = include_str!("../../../skills/regen-convert/references/options.md");
        for &(format, feature) in crate::format_cli::FEATURE_FORMATS {
            let row = options
                .lines()
                .filter_map(|row| row.strip_prefix("| "))
                .filter_map(|row| row.split_once(" | "))
                .find(|(names, _)| {
                    names
                        .split('`')
                        .skip(1)
                        .step_by(2)
                        .any(|name| name == format)
                });
            assert_eq!(
                row.and_then(|(_, rest)| rest.split('`').nth(1)),
                Some(feature),
                "{format}"
            );
        }
    }

    #[test]
    fn the_definitions_fit_their_budget_and_name_what_the_capability_record_names() {
        let (most, description, said) = tools::BUDGET;
        let read = crate::capabilities::read_names();
        for rooted in [false, true] {
            let (list, instructions) = (tools::list(rooted), tools::instructions(rooted));
            let size = serde_json::to_vec(&json!({"tools":list})).unwrap().len();
            assert!(
                size <= most,
                "tools/list holds {size} bytes of at most {most}"
            );
            assert!(
                instructions.chars().count() <= said,
                "the instructions hold {} characters",
                instructions.chars().count()
            );
            // A build that reads every format name the commands know still fits: the budget holds for every feature set.
            let every = tools::said(rooted, &crate::capabilities::format_names())
                .chars()
                .count();
            assert!(
                every <= said,
                "with every format read the instructions hold {every} characters"
            );
            // The instructions name every tool once and the formats of the capability record; no description repeats their rules.
            assert!(read.iter().all(|name| instructions.contains(name)));
            for tool in list.as_array().unwrap() {
                let name = tool["name"].as_str().unwrap();
                assert_eq!(
                    instructions.matches(&format!("{name},")).count(),
                    1,
                    "{name}"
                );
                assert!(
                    tool["title"].is_string()
                        && tool["description"].as_str().unwrap().chars().count() <= description,
                    "{name}"
                );
                assert!(
                    !tool["description"]
                        .as_str()
                        .unwrap()
                        .contains("Domain Acceptance"),
                    "{name}: what a result does not establish is said once, in the instructions"
                );
                // One example a tool, which its own contract accepts.
                let examples = tool["inputSchema"]["examples"].as_array().unwrap();
                assert_eq!(
                    (
                        examples.len(),
                        schema::conforms(&tool["inputSchema"], &examples[0])
                    ),
                    (1, Ok(())),
                    "{name}"
                );
                assert_eq!(
                    tool["inputSchema"]["$defs"]["artifact"]["properties"]
                        .get("file")
                        .is_some(),
                    rooted && tool["inputSchema"].get("$defs").is_some(),
                    "{name}"
                );
                // Every tool is an operation of the capability record that only reads, and returns the formats that record names for it.
                let operations: Vec<_> = crate::capabilities::OPERATIONS
                    .iter()
                    .filter(|operation| operation.mcp == Some(name))
                    .collect();
                assert!(
                    !operations.is_empty()
                        && operations
                            .iter()
                            .all(|operation| matches!(operation.class, "examine" | "produce")),
                    "{name}"
                );
                let formats: Vec<&str> = tool["outputSchema"]["properties"]["format"]["enum"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                assert!(
                    crate::capabilities::records_of(name)
                        .iter()
                        .all(|record| formats.contains(record)),
                    "{name}"
                );
            }
            assert_eq!(
                list.as_array().unwrap().len(),
                crate::capabilities::OPERATIONS
                    .iter()
                    .filter_map(|operation| operation.mcp)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            );
        }
    }
}
