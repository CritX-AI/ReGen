// SPDX-License-Identifier: Apache-2.0
//! Byte-only operations shared by the command line and MCP.
use super::*;
use regen_core::Cancellation;
use regen_formats::{
    Profile, report_map,
    requirement_set::{self, Input, Resources},
};
use serde_json::json;

pub(super) enum Mapping {
    Builtin(report_map::BuiltinFormat, report_map::MapLimits),
    Selectors(Box<report_map::Compiled>),
}

impl Mapping {
    pub(super) fn builtin(name: &str, limits: report_map::MapLimits) -> Result<Self> {
        use report_map::BuiltinFormat;
        let format = BuiltinFormat::named(name).ok_or_else(|| {
            Error::invalid(
                "mapping_source",
                "choose a report format listed by regen map --help",
            )
        })?;
        if !cfg!(feature = "xml")
            && matches!(
                format,
                BuiltinFormat::CTestXml
                    | BuiltinFormat::CppcheckXml
                    | BuiltinFormat::Cobertura
                    | BuiltinFormat::Otr
            )
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "xml_unavailable",
                "enable the xml feature to map this XML report",
            ));
        }
        Ok(Self::Builtin(format, limits))
    }

    pub(super) fn maps_positions(&self) -> bool {
        match self {
            Self::Selectors(mapping) => mapping.maps_positions(),
            Self::Builtin(format, _) => {
                use report_map::BuiltinFormat;
                !matches!(
                    format,
                    BuiltinFormat::CTestXml
                        | BuiltinFormat::TelemetryCsv
                        | BuiltinFormat::InstrumentationJsonl
                )
            }
        }
    }
}

pub(super) fn map(
    mapping: Mapping,
    source: &[u8],
    files: &BTreeMap<String, Vec<u8>>,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let report = match mapping {
        Mapping::Selectors(compiled) => compiled.apply(source, files, cancel)?,
        Mapping::Builtin(format, limits) => {
            report_map::map_builtin(format, source, files, &limits, cancel)?
        }
    };
    let bytes = serde_json::to_vec(&report)
        .map_err(|e| Error::invalid("internal_result", e.to_string()))?;
    if cancel.is_cancelled() {
        return Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "map cancelled",
        ));
    }
    Ok(bytes)
}
pub(super) fn import(
    format: &str,
    source: Input<'_>,
    resources: &Resources<'_>,
    emit: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let profile = match format {
        "markdown" => Profile::CommonMark,
        "reqif" | "rst-needs" | "sysml" | "sysml-json" => format_cli::profile(format)?,
        _ => {
            return Err(Error::invalid(
                "requirement_import",
                "use markdown, reqif, rst-needs, sysml or sysml-json",
            ));
        }
    };
    let imported = requirement_set::import(profile, source, resources, limits, cancel)?;
    match emit {"set"=>imported.set.canonical_bytes(),"report"=>serde_json::to_vec(&json!({"format":"regen.requirement-import/1","set":imported.set,"undeclared":imported.undeclared,"skipped":imported.skipped})).map_err(|e|Error::invalid("internal_result",e.to_string())),_=>Err(Error::invalid("usage","--emit needs set or report"))}
}
pub(super) fn run(args: &Args, limits: &Limits) -> Result<Vec<u8>> {
    let is_map = args.command == "map";
    args.allowed(
        if is_map {
            &[
                "--root",
                "--input",
                "--mapping",
                "--format",
                "--output-format",
                "--mapping-bytes",
                "--report-bytes",
                "--output-bytes",
                "--steps",
                "--rows",
                "--work",
            ]
        } else {
            &[
                "--root",
                "--input",
                "--format",
                "--mapping",
                "--needs-config",
                "--property",
                "--emit",
            ]
        },
        is_map,
    )?;
    let root = HostRoot::authorize(Path::new(
        args.values.get("--root").map_or(".", String::as_str),
    ))?;
    let mut map_limits = report_map::MapLimits::default();
    for (flag, field) in [
        ("--mapping-bytes", &mut map_limits.mapping_bytes),
        ("--report-bytes", &mut map_limits.report_bytes),
        ("--output-bytes", &mut map_limits.output_bytes),
        ("--rows", &mut map_limits.rows),
        ("--steps", &mut map_limits.steps),
        ("--work", &mut map_limits.work),
    ] {
        if let Some(s) = args.values.get(flag) {
            *field = s.parse().map_err(|_parse_err| {
                Error::invalid("usage", format!("{flag} needs an unsigned integer"))
            })?;
        }
    }
    let capture = |key: &str, max| root.capture(key, max);
    let map_capture = |key: &str, max: usize, limit| {
        capture(key, max as u64).map_err(|e| {
            if e.disposition == Disposition::LimitExceeded {
                Error::mapping_limit(limit)
            } else {
                e
            }
        })
    };
    let key = args.get("--input")?;
    if is_map {
        let interrupt = format_cli::interrupt::command()?;
        let output = args.values.get("--output-format").map(String::as_str);
        let mapping = if let Some(name) = args.values.get("--format") {
            if args.values.contains_key("--mapping") {
                return Err(Error::invalid(
                    "usage",
                    "choose either --mapping or --format for regen map",
                ));
            }
            if !matches!(
                output,
                None | Some("regen.mapped-report/1" | report_map::COVERAGE_REPORT_FORMAT)
            ) {
                return Err(Error::invalid(
                    "usage",
                    "--output-format must be regen.mapped-report/1 or critx.coverage-report/1",
                ));
            }
            Mapping::builtin(name, map_limits)?
        } else {
            if output.is_some() {
                return Err(Error::invalid(
                    "usage",
                    "--output-format requires --format lcov|cobertura|llvm-cov",
                ));
            }
            let bytes = map_capture(
                args.get("--mapping")?,
                map_limits.mapping_bytes,
                regen_core::MapLimit::MappingBytes,
            )?;
            Mapping::Selectors(Box::new(report_map::compile(
                &bytes,
                &map_limits,
                &interrupt,
            )?))
        };
        let source = map_capture(
            key,
            map_limits.report_bytes,
            regen_core::MapLimit::ReportBytes,
        )?;
        let mut files = BTreeMap::new();
        let mut remaining = map_limits.report_bytes;
        for (uri, path) in args.sources.iter().filter(|_| mapping.maps_positions()) {
            let bytes = map_capture(path, remaining, regen_core::MapLimit::ReportBytes).map_err(
                |mut error| {
                    error.message = format!("--source {uri}={path}: {}", error.message);
                    error
                },
            )?;
            remaining -= bytes.len();
            files.insert(uri.clone(), bytes);
        }
        if let Mapping::Builtin(format, _) = &mapping
            && output == Some(report_map::COVERAGE_REPORT_FORMAT)
        {
            let value =
                report_map::coverage_report(*format, &source, &files, &map_limits, &interrupt)?;
            return serde_json::to_vec(&value)
                .map_err(|e| Error::invalid("internal_result", e.to_string()));
        }
        return map(mapping, &source, &files, &interrupt);
    }
    let source = capture(key, limits.input_resource_bytes)?;
    let resource = |flag: &str| {
        args.values
            .get(flag)
            .map(|k| Ok((k.as_str(), capture(k, limits.input_resource_bytes)?)))
            .transpose()
    };
    let mapping = resource("--mapping")?;
    let config = resource("--needs-config")?;
    let property = resource("--property")?;
    fn borrowed<'a>(v: &'a Option<(&'a str, Vec<u8>)>) -> Option<Input<'a>> {
        v.as_ref().map(|(k, b)| (*k, b.as_slice()))
    }
    let property = borrowed(&property);
    let resources = Resources {
        mapping: borrowed(&mapping),
        needs_configuration: borrowed(&config),
        properties: property.as_slice(),
    };
    import(
        args.get("--format")?,
        (key, &source),
        &resources,
        args.values.get("--emit").map_or("report", String::as_str),
        limits,
        &NeverCancel,
    )
}
