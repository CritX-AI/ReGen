// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "native")]
use regen_assets::{native::NativeEngine, *};
use regen_core::{Cancellation, contracts::*};
struct Never;
impl Cancellation for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}
fn registration(variable: &str) -> regen_build::executable::Registration {
    let path = std::env::var_os(variable)
        .expect("explicit Main-built ordinary registration is required; no PATH discovery");
    regen_build::executable::Registration::from_json(
        &std::fs::read(path).unwrap(),
        &Limits::bounded(),
    )
    .expect("ordinary closed registration")
}
fn engine(variable: &str) -> NativeEngine {
    let family = match variable {
        "REGEN_ASSETS_ESBUILD_REGISTRATION" => Language::Css,
        "REGEN_ASSETS_SASS_REGISTRATION" => Language::Scss,
        _ => panic!("unbound native test worker"),
    };
    let mut registrations = vec![registration(variable)];
    if matches!(family, Language::Scss | Language::Sass) {
        registrations.push(registration("REGEN_ASSETS_ESBUILD_REGISTRATION"));
    }
    let digest = regen_core::sha256(&serde_json::to_vec(&registrations).unwrap());
    NativeEngine::new(family, registrations, &digest).expect("ordered ordinary runtime identity")
}
fn evaluate(
    engine: &NativeEngine,
    language: Language,
    mode: &str,
    source: &str,
    transform: bool,
    resources: &[NativeResource<'_>],
) -> NativeResult {
    let limits = Limits::bounded();
    let mut session = engine
        .start(&limits, &Never)
        .expect("invocation-owned native closure");
    session
        .evaluate(&NativeRequest {
            format: "regen.asset-native/1",
            language,
            mode,
            path: "entry",
            source,
            transform,
            minify: true,
            maximum_units: 100000,
            resources,
        })
        .unwrap_or_else(|error| {
            let evidence = session
                .evidence(limits.memory_bytes / 8, &Never)
                .expect("retained native failure evidence");
            panic!(
                "{error:?}; native evidence: {}",
                String::from_utf8_lossy(&evidence)
            );
        })
}
#[test]
#[ignore = "Main supplies exact instrumented esbuild runtime registration"]
fn js_regex_template_private_fields_and_unselected_branch_are_real_source_units() {
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let source = "/*! keep */\r\nclass C{#x=1;m(){return this.#x}}; if(false){let hidden=/a+/giu;globalThis.s=`😀${hidden.source}`;}globalThis.x=1+2;";
    let result = evaluate(&engine, Language::Javascript, "script", source, true, &[]);
    assert_eq!(result.disposition, Disposition::Completed);
    assert!(result.output.contains("keep"));
    assert!(
        result
            .events
            .iter()
            .any(|e| e.kind.contains("SIf") && e.universe == Universe::ProgramBranches)
    );
    assert!(result.events.iter().any(|e| e.kind.contains("ERegExp")));
    assert!(result.events.iter().any(|e| e.kind == "js/ScanRegExp"));
    assert!(result.events.iter().any(|e| e.value == "hidden"));
    assert!(!result.output.contains("sourceMappingURL"));
    // Changed values cannot become a semantic pass merely because both parse.
    let changed = evaluate(
        &engine,
        Language::Javascript,
        "script",
        "globalThis.x=4;",
        true,
        &[],
    );
    assert_ne!(result.output, changed.output);
}
#[test]
#[ignore = "Main supplies exact instrumented esbuild runtime registration"]
fn css_unknown_rules_custom_values_and_import_requests_are_not_silently_lost() {
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let source = "@import 'theme.css';/*! keep */@unknown foo{--custom:func(1,2)}a:is(.x,.y){color:rgb(255,0,0);--x:'😀';background:url(icon.svg)}";
    let result = evaluate(&engine, Language::Css, "stylesheet", source, true, &[]);
    assert_eq!(result.disposition, Disposition::Completed);
    assert!(result.imports.iter().any(|r| r.request == "theme.css"));
    assert!(result.imports.iter().any(|r| r.request == "icon.svg"));
    assert!(result.events.iter().any(|e| e.kind.contains("RUnknownAt")));
    assert!(result.output.contains("@unknown"));
    assert!(result.events.iter().any(|e| e.kind.starts_with("css/")));
    assert_eq!(
        evaluate(
            &engine,
            Language::Javascript,
            "module",
            "with(x){}",
            false,
            &[]
        )
        .disposition,
        Disposition::InvalidInput
    );
    assert_eq!(
        evaluate(
            &engine,
            Language::Javascript,
            "script",
            "export default 1",
            false,
            &[]
        )
        .disposition,
        Disposition::InvalidInput
    );
}
#[test]
#[ignore = "Main supplies exact instrumented full Dart VM/Sass registration"]
fn sass_maps_new_if_records_indentation_modules_and_dead_branches_are_observed() {
    let engine = engine("REGEN_ASSETS_SASS_REGISTRATION");
    let aliases = vec!["tokens".into()];
    let resources = [NativeResource {
        path: "_tokens.scss",
        source: "$n:2;",
        syntax: "scss",
        mode: "stylesheet",
        aliases: &aliases,
    }];
    let source = "@use 'tokens';@use 'sass:map';$m:(a:1,b:2);@if false{.hidden{width:99px}}.shown{width:tokens.$n*3px;z-index:map.get($m,a)}";
    let result = evaluate(
        &engine,
        Language::Scss,
        "stylesheet",
        source,
        true,
        &resources,
    );
    assert_eq!(result.disposition, Disposition::Completed);
    assert!(result.output.contains("width:6px"));
    assert!(
        result
            .events
            .iter()
            .any(|e| e.kind.contains("IfRule") && e.universe == Universe::ProgramBranches)
    );
    assert!(
        result
            .events
            .iter()
            .any(|e| e.path.iter().any(|p| p == "$1"))
    );
    assert!(
        result
            .events
            .iter()
            .any(|e| matches!(e.value.as_str(), "99" | "99.0"))
    );
    assert!(
        result
            .events
            .iter()
            .any(|e| e.artifact.as_deref() == Some("_tokens.scss"))
    );
    let indented = evaluate(
        &engine,
        Language::Sass,
        "stylesheet",
        "$n: 2\n.a\n  width: $n * 3px\n",
        true,
        &[],
    );
    assert_eq!(indented.disposition, Disposition::Completed);
    assert!(indented.output.contains("width:6px"));
}
#[test]
#[ignore = "Main supplies exact instrumented full Dart VM/Sass registration"]
fn sass_pure_effect_denial_is_not_grammar_rejection_and_no_ambient_import_fallback_exists() {
    let engine = engine("REGEN_ASSETS_SASS_REGISTRATION");
    let source = "@use 'sass:math';a{x:math.random()}";
    let parsed = evaluate(&engine, Language::Scss, "stylesheet", source, false, &[]);
    assert_eq!(parsed.disposition, Disposition::Completed);
    let denied = evaluate(&engine, Language::Scss, "stylesheet", source, true, &[]);
    assert_eq!(denied.disposition, Disposition::Unsupported);
    assert!(!denied.events.is_empty());
    let absent = evaluate(
        &engine,
        Language::Scss,
        "stylesheet",
        "@use 'unregistered';",
        true,
        &[],
    );
    assert_eq!(absent.disposition, Disposition::DependencyIncomplete);
}
#[test]
#[ignore = "Main supplies exact instrumented esbuild runtime registration"]
fn opaque_css_bytes_and_valid_warning_syntax_are_not_silently_narrowed() {
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let opaque = "@unknown  foo {\r\n  text: \"a  b\"; /* untouched */\r\n}";
    let result = evaluate(
        &engine,
        Language::Css,
        "stylesheet",
        &format!("{opaque}a{{color:red}}"),
        true,
        &[],
    );
    assert_eq!(result.disposition, Disposition::Completed);
    assert!(result.output.contains(opaque));
    assert!(
        result
            .events
            .iter()
            .any(|e| e.kind == "css/opaque-original-source"
                && e.start == Some(0)
                && e.end == Some(opaque.len()))
    );
    let namespace = evaluate(
        &engine,
        Language::Css,
        "stylesheet",
        "@namespace svg \"urn:svg\";svg|a{color:red}",
        true,
        &[],
    );
    assert_eq!(namespace.disposition, Disposition::Completed);
    assert!(namespace.output.contains("@namespace svg \"urn:svg\";"));
    let warning = evaluate(
        &engine,
        Language::Javascript,
        "script",
        "globalThis.x = value === NaN;",
        true,
        &[],
    );
    assert_eq!(warning.disposition, Disposition::Completed);
    assert!(!warning.diagnostics.is_empty());
    assert_eq!(
        evaluate(
            &engine,
            Language::Css,
            "stylesheet",
            "a{color:'unterminated}",
            false,
            &[]
        )
        .disposition,
        Disposition::InvalidInput
    );
    let original = evaluate(
        &engine,
        Language::Javascript,
        "module",
        "if(false){import('hidden')}",
        false,
        &[],
    );
    assert!(
        original
            .imports
            .iter()
            .any(|r| r.request == "hidden" && r.kind == "original-source-dynamic-literal")
    );
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GrammarSeed {
    id: String,
    #[serde(rename = "families")]
    _families: serde::de::IgnoredAny,
    language: Language,
    mode: String,
    source: String,
    expected_disposition: Disposition,
}
#[test]
#[ignore = "Main supplies both exact registered native closures; seeds are not a completeness verdict"]
fn every_authored_grammar_seed_runs_through_the_real_selected_parser() {
    let esbuild = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let sass = engine("REGEN_ASSETS_SASS_REGISTRATION");
    let seeds: Vec<GrammarSeed> =
        serde_json::from_slice(include_bytes!("../conformance/grammar-seeds.json")).unwrap();
    for seed in seeds {
        let engine = if matches!(seed.language, Language::Scss | Language::Sass) {
            &sass
        } else {
            &esbuild
        };
        eprintln!("grammar seed: {}", seed.id);
        let result = evaluate(engine, seed.language, &seed.mode, &seed.source, false, &[]);
        assert_eq!(result.disposition, seed.expected_disposition, "{}", seed.id);
    }
}
#[test]
#[ignore = "Main supplies exact instrumented full Dart VM/Sass registration"]
fn sass_spanless_resource_values_and_failed_prefixes_keep_explicit_owners() {
    let engine = engine("REGEN_ASSETS_SASS_REGISTRATION");
    let resources = [NativeResource {
        path: "_tokens.scss",
        source: "$uniqueResourceValue:927341;",
        syntax: "scss",
        mode: "stylesheet",
        aliases: &[],
    }];
    let result = evaluate(
        &engine,
        Language::Scss,
        "stylesheet",
        "a{color:red}",
        false,
        &resources,
    );
    assert_eq!(result.disposition, Disposition::Completed);
    let values: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.value == "927341" || e.value == "927341.0")
        .collect();
    assert!(!values.is_empty());
    assert!(
        values
            .iter()
            .all(|e| e.artifact.as_deref() == Some("_tokens.scss"))
    );
    let failed = evaluate(
        &engine,
        Language::Scss,
        "stylesheet",
        "a{color:red;width:",
        false,
        &resources,
    );
    assert_eq!(failed.disposition, Disposition::InvalidInput);
    assert!(
        failed
            .events
            .iter()
            .any(|e| e.kind.starts_with("sass/scanner.") && e.artifact.as_deref() == Some("entry"))
    );
    assert!(
        failed
            .events
            .iter()
            .any(|e| e.kind.ends_with("/throw") && e.artifact.as_deref() == Some("entry"))
    );
    assert!(
        failed
            .events
            .iter()
            .any(|e| e.artifact.as_deref() == Some("_tokens.scss")
                && e.universe == Universe::TypedValues)
    );
}
#[test]
#[ignore = "Main supplies exact instrumented esbuild runtime registration"]
fn javascript_native_token_kinds_and_failed_prefix_transitions_are_observed() {
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let result = evaluate(
        &engine,
        Language::Javascript,
        "script",
        "const x=1; globalThis.x = ",
        false,
        &[],
    );
    assert_eq!(result.disposition, Disposition::InvalidInput);
    assert!(
        result
            .events
            .iter()
            .any(|e| e.kind.starts_with("js/token-"))
    );
    assert!(
        result.events.iter().any(|e| e.kind == "js/token-transition"
            && e.path.len() == 3
            && e.path[1] != e.path[2])
    );
    assert!(
        result
            .events
            .iter()
            .all(|e| e.artifact.as_deref() == Some("entry"))
    );
}
#[test]
#[ignore = "Main supplies exact instrumented full Dart VM/Sass registration"]
fn sass_valid_control_data_survives_observation_transport_without_replacement() {
    let sass_engine = engine("REGEN_ASSETS_SASS_REGISTRATION");
    let result = evaluate(
        &sass_engine,
        Language::Scss,
        "stylesheet",
        r#"$x:"\0 "; a{x:$x}"#,
        false,
        &[],
    );
    assert_eq!(result.disposition, Disposition::Completed);
    for event in &result.events {
        assert_eq!(event.path.len(), event.path_encodings.len());
        assert!(matches!(
            event.value_encoding.as_str(),
            "text" | "utf16-code-units-hex"
        ));
    }
    let js = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let escaped = evaluate(
        &js,
        Language::Javascript,
        "script",
        r#"globalThis.x="\u0000\ud800";"#,
        false,
        &[],
    );
    assert_eq!(escaped.disposition, Disposition::Completed);
    assert!(escaped.events.iter().any(|e| e.value == "55296"));
}

#[test]
#[ignore = "Main supplies ordinary registered Sass and esbuild workers and immutable custody"]
fn sass_recursive_css_calls_share_one_observed_union_custody() {
    let registrations = vec![
        registration("REGEN_ASSETS_SASS_REGISTRATION"),
        registration("REGEN_ASSETS_ESBUILD_REGISTRATION"),
    ];
    let address_spaces = [
        registrations[0].address_space_bytes,
        registrations[1].address_space_bytes,
    ];
    let digest = regen_core::sha256(&serde_json::to_vec(&registrations).unwrap());
    let engine = NativeEngine::new(Language::Scss, registrations, &digest).unwrap();
    let limits = Limits::bounded();
    let mut session = engine.start(&limits, &Never).unwrap();
    let result = session
        .evaluate(&NativeRequest {
            format: "regen.asset-native/1",
            language: Language::Scss,
            mode: "stylesheet",
            path: "entry",
            source: "a{color:red}",
            transform: true,
            minify: false,
            maximum_units: limits.units,
            resources: &[],
        })
        .unwrap();
    assert_eq!(result.disposition, Disposition::Completed);
    let evidence: serde_json::Value =
        serde_json::from_slice(&session.evidence(limits.report_bytes, &Never).unwrap()).unwrap();
    assert_eq!(
        evidence["custody"]["registration_sha256"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let members = evidence["custody"]["opened_members"].as_array().unwrap();
    let paths: std::collections::BTreeSet<_> = members
        .iter()
        .map(|m| m["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths.len(), members.len());
    assert_eq!(
        evidence["custody"]["effective_limits"],
        serde_json::to_value(limits).unwrap()
    );
    assert_eq!(
        evidence["custody"]["limitations"],
        regen_build::executable::LOAD_LIMITATION
    );
    let processes = evidence["processes"].as_array().unwrap();
    assert!(processes.iter().any(|p| p["worker"] == 0));
    assert!(processes.iter().any(|p| p["worker"] == 1));
    assert!(processes.iter().all(|p| p["completed"] == true
        && p["root_reaped"] == true
        && p["stdout_eof"] == true
        && p["stderr_eof"] == true));
    for process in processes {
        let worker = process["worker"].as_u64().unwrap() as usize;
        assert_eq!(
            process["address_space_bytes"],
            serde_json::to_value(address_spaces[worker]).unwrap()
        );
        assert_eq!(
            process["native_memory_control"],
            regen_build::executable::NATIVE_MEMORY_CONTROL
        );
    }
    struct Expired;
    impl Cancellation for Expired {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert_eq!(
        session
            .evidence(limits.report_bytes, &Expired)
            .unwrap_err()
            .disposition,
        Disposition::Cancelled
    );
}

#[test]
#[ignore = "Main supplies exact genuine esbuild registration; aggregate admission is not RSS qualification"]
fn invocation_aggregate_exhaustion_keeps_results_and_latches_without_another_launch() {
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let limits = Limits::bounded();
    let mut session = engine.start(&limits, &Never).unwrap();
    let request = NativeRequest {
        format: "regen.asset-native/1",
        language: Language::Javascript,
        mode: "script",
        path: "entry",
        source: "const retained=1;globalThis.retained=retained;",
        transform: false,
        minify: false,
        maximum_units: limits.units,
        resources: &[],
    };
    let mut held = Vec::new();
    let mut failure = None;
    for _ in 0..64 {
        match session.evaluate(&request) {
            Ok(result) => {
                let failed = result.disposition != Disposition::Completed;
                held.push(result);
                if failed {
                    let error = session.failure().expect("typed session failure");
                    failure = Some((error.disposition, error.code, error.offset));
                    break;
                }
            }
            Err(error) => {
                failure = Some((error.disposition, error.code, error.offset));
                break;
            }
        }
    }
    let failure = failure.expect("finite cumulative buffer reservations must exhaust");
    assert_eq!(failure.0, Disposition::LimitExceeded);
    assert_eq!(failure.1, "limit_exceeded");
    assert!(!held.is_empty());
    assert!(
        held[0]
            .events
            .iter()
            .any(|e| e.artifact.as_deref() == Some("entry"))
    );
    let before: serde_json::Value =
        serde_json::from_slice(&session.evidence(limits.report_bytes, &Never).unwrap()).unwrap();
    let error = session.evaluate(&request).unwrap_err();
    assert_eq!((error.disposition, error.code, error.offset), failure);
    let after: serde_json::Value =
        serde_json::from_slice(&session.evidence(limits.report_bytes, &Never).unwrap()).unwrap();
    assert_eq!(
        before, after,
        "failure must not execute another native process or discard held raw evidence"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[ignore = "Main supplies exact ordinary Registration2; identity check performs no native launch"]
fn changing_registered_address_space_requires_rebinding_the_engine_identity() {
    let mut registrations = vec![registration("REGEN_ASSETS_ESBUILD_REGISTRATION")];
    let digest = regen_core::sha256(&serde_json::to_vec(&registrations).unwrap());
    let selected = registrations[0].address_space_bytes.unwrap();
    registrations[0].address_space_bytes = Some(if selected > Limits::bounded().memory_bytes {
        selected - 1
    } else {
        selected + 1
    });
    let error = NativeEngine::new(Language::Css, registrations, &digest)
        .err()
        .expect("changed AS must not reuse the selected ordered-registration identity");
    assert_eq!(error.code, "native_identity");
    assert_eq!(error.disposition, Disposition::InvalidInput);
}

fn control_resource<'a>(
    id: &'a str,
    path: &'a str,
    kind: native::control_css::ResourceKind,
    bytes: &'a [u8],
    sha256: &'a str,
) -> native::control_css::Resource<'a> {
    native::control_css::Resource {
        id,
        path,
        kind,
        media_type: kind.media_type(),
        bytes,
        byte_length: bytes.len() as u64,
        sha256,
    }
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_complete_conditional_import_font_alternatives_and_original_bytes() {
    use native::control_css::{
        self as policy, DependencyDeclaration as D, DependencyKind as K, ResourceKind as R,
    };
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let root = b"@import './theme.css' layer(shell) supports(display: grid) print;\n@media not all{@font-face{font-family:'Control';font-style:italic;font-weight:650;font-stretch:90%;src:url('../fonts/control.woff2') format('woff2'),url('../fonts/control.woff') format('woff')}}a{background:url('../images/control.png')}";
    let theme = b"@supports (display:grid){a{display:grid}}";
    let font2 = b"explicit opaque woff2 bytes";
    let font = b"explicit opaque woff bytes";
    let image = b"explicit opaque raster bytes";
    let hashes = [
        root.as_slice(),
        theme.as_slice(),
        font2.as_slice(),
        font.as_slice(),
        image.as_slice(),
    ]
    .map(regen_core::sha256);
    let resources = [
        control_resource("root", "css/main.css", R::Stylesheet, root, &hashes[0]),
        control_resource("theme", "css/theme.css", R::Stylesheet, theme, &hashes[1]),
        control_resource("font2", "fonts/control.woff2", R::Woff2, font2, &hashes[2]),
        control_resource("font", "fonts/control.woff", R::Woff, font, &hashes[3]),
        control_resource("image", "images/control.png", R::Png, image, &hashes[4]),
    ];
    let declarations = [
        D {
            from: "root",
            request: "./theme.css",
            to: "theme",
            kind: K::Import,
        },
        D {
            from: "root",
            request: "../fonts/control.woff2",
            to: "font2",
            kind: K::Font,
        },
        D {
            from: "root",
            request: "../fonts/control.woff",
            to: "font",
            kind: K::Font,
        },
        D {
            from: "root",
            request: "../images/control.png",
            to: "image",
            kind: K::Url,
        },
    ];
    let mut evidence = policy::AdmissionEvidence::default();
    let admitted = policy::admit(
        &engine,
        &resources,
        &["root"],
        &declarations,
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap();
    let dependencies: Vec<_> = admitted.dependencies().collect();
    assert_eq!(dependencies.len(), 4);
    let import = dependencies.iter().find(|e| e.kind == K::Import).unwrap();
    let rule = import.import_rule.unwrap();
    assert_eq!(
        &root[rule.start..rule.end],
        b"@import './theme.css' layer(shell) supports(display: grid) print;"
    );
    let faces: Vec<_> = admitted.font_faces().collect();
    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].family, "Control");
    assert_eq!(
        (faces[0].style, faces[0].weight, faces[0].stretch),
        (policy::FontStyle::Italic, 650, 90)
    );
    assert!(
        std::str::from_utf8(&root[faces[0].span.start..faces[0].span.end])
            .unwrap()
            .starts_with("@font-face")
    );
    assert_eq!(
        dependencies
            .iter()
            .filter(|e| e.font_face == Some(0))
            .count(),
        2
    );
    // Byte identity does not attest font/image decodability. These fixtures
    // deliberately exercise the parser policy, not browser resource readiness.
    let failed = policy::admit(
        &engine,
        &resources,
        &["root"],
        &declarations[..3],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(failed.disposition, Disposition::DependencyIncomplete);
    assert!(evidence.execution.is_some());
    assert!(evidence.evidence_error.is_none());
    let complete = evidence.native_results[0]
        .events
        .iter()
        .find(|event| event.kind == "control-css/complete")
        .expect("failed admission retains its completed native parse");
    assert_eq!((complete.start, complete.end), (Some(0), Some(root.len())));
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_quoted_url_native_ranges_and_escape_rejection() {
    use native::control_css::{
        self as policy, DependencyDeclaration as D, DependencyKind as K, ResourceKind as R,
    };
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let image = b"opaque image";
    let font = b"opaque font";
    let image_hash = regen_core::sha256(image);
    let font_hash = regen_core::sha256(font);
    for (image_url, font_url, escaped) in [
        (r#" "x\2e png" "#, r#" "x.woff2" "#, true),
        (r#" "x.png" "#, r#" "x\2e woff2" "#, true),
        (r#" "x.png" "#, r#" "x.woff2" "#, false),
    ] {
        let source = format!(
            "@font-face{{font-family:Control;src:url({font_url})}}a{{background:url({image_url})}}"
        );
        let hash = regen_core::sha256(source.as_bytes());
        let resources = [
            control_resource("root", "main.css", R::Stylesheet, source.as_bytes(), &hash),
            control_resource("image", "x.png", R::Png, image, &image_hash),
            control_resource("font", "x.woff2", R::Woff2, font, &font_hash),
        ];
        let declarations = [
            D {
                from: "root",
                request: "x.png",
                to: "image",
                kind: K::Url,
            },
            D {
                from: "root",
                request: "x.woff2",
                to: "font",
                kind: K::Font,
            },
        ];
        let mut evidence = policy::AdmissionEvidence::default();
        let result = policy::admit(
            &engine,
            &resources,
            &["root"],
            &declarations,
            &Limits::bounded(),
            &Never,
            &mut evidence,
        );
        if escaped {
            match result {
                Ok(_) => panic!("escaped quoted URL was admitted: {source}"),
                Err(failure) => assert_eq!(failure.disposition, Disposition::InvalidInput),
            }
        } else {
            let admitted = result.unwrap();
            for edge in admitted.dependencies() {
                let expected = if edge.kind == K::Font {
                    "\"x.woff2\""
                } else {
                    "\"x.png\""
                };
                assert_eq!(&source[edge.span.start..edge.span.end], expected);
            }
        }
    }
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_rejects_inactive_network_recovery_local_and_dynamic_candidates() {
    use native::control_css::{self as policy, ResourceKind as R};
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    for source in [
        "@media not all{a{background:url(https://example.test/x)}}",
        "@supports (display:none){a{background:url(//example.test/x)}}",
        "a{background:url(/escape.png)}",
        "a{background:url(../escape.png)}",
        "a{background:url(%2e%2e/x.png)}",
        "a{background:url(x.png?v=1)}",
        "a{background:url(data:image/png,xx)}",
        "@font-face{font-family:Control;src:local(Control),url(x.woff2)}",
        "@font-face{font-family:Control;src:url(x.woff2),local(Control)}",
        "a{background:url('\\2e\\2e/escape.png')}",
        "@font-face{font-family:12;src:url(x.woff2)}",
        "@font-face{font-family:Control;font-style:'italic';src:url(x.woff2)}",
        "a{background:image-set('x.png' 1x)}",
        "a{background:var(--ambient)}",
        "@unknown rule{background:url(x.png)}",
        "a{color:red",
        "@font-face{font-family:Control;src:url(x.woff2),}",
        "@font-face{font-family:Control;font-weight:100 900;src:url(x.woff2)}",
    ] {
        let digest = regen_core::sha256(source.as_bytes());
        let resources = [control_resource(
            "root",
            "main.css",
            R::Stylesheet,
            source.as_bytes(),
            &digest,
        )];
        let mut evidence = policy::AdmissionEvidence::default();
        let failure = policy::admit(
            &engine,
            &resources,
            &["root"],
            &[],
            &Limits::bounded(),
            &Never,
            &mut evidence,
        )
        .unwrap_err();
        assert_ne!(failure.disposition, Disposition::Completed, "{source}");
    }
    // The selected control policy must not replace ordinary generic parsing.
    let ordinary = evaluate(
        &engine,
        Language::Css,
        "stylesheet",
        "@font-face{font-family:Control;src:local(Control)}a{background:var(--image)}",
        false,
        &[],
    );
    assert_eq!(ordinary.disposition, Disposition::Completed);
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_native_closure_cycles_case_mismatch_unused_declarations_and_limits() {
    use native::control_css::{
        self as policy, DependencyDeclaration as D, DependencyKind as K, ResourceKind as R,
    };
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let a = b"@import 'b.css';";
    let b = b"@import 'a.css';";
    let hashes = [regen_core::sha256(a), regen_core::sha256(b)];
    let resources = [
        control_resource("a", "a.css", R::Stylesheet, a, &hashes[0]),
        control_resource("b", "b.css", R::Stylesheet, b, &hashes[1]),
    ];
    let declarations = [
        D {
            from: "a",
            request: "b.css",
            to: "b",
            kind: K::Import,
        },
        D {
            from: "b",
            request: "a.css",
            to: "a",
            kind: K::Import,
        },
    ];
    let mut evidence = policy::AdmissionEvidence::default();
    assert_eq!(
        policy::admit(
            &engine,
            &resources,
            &["a"],
            &declarations,
            &Limits::bounded(),
            &Never,
            &mut evidence
        )
        .unwrap_err()
        .disposition,
        Disposition::InvalidInput
    );
    let mut tiny = Limits::bounded();
    tiny.units = 1;
    assert_eq!(
        policy::admit(
            &engine,
            &resources,
            &["a"],
            &declarations,
            &tiny,
            &Never,
            &mut evidence
        )
        .unwrap_err()
        .disposition,
        Disposition::LimitExceeded
    );
    let mut tiny_report = Limits::bounded();
    tiny_report.report_bytes = 1;
    let failed = policy::admit(
        &engine,
        &resources,
        &["a"],
        &declarations,
        &tiny_report,
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(failed.disposition, Disposition::LimitExceeded);
    assert!(evidence.execution.is_none());
    assert_eq!(
        evidence.evidence_error.as_ref().unwrap().disposition,
        Disposition::LimitExceeded
    );
    let source = b"@import 'B.css';";
    let digest = regen_core::sha256(source);
    let empty_digest = regen_core::sha256(b"");
    let resources = [
        control_resource("a", "a.css", R::Stylesheet, source, &digest),
        control_resource("b", "b.css", R::Stylesheet, b"", &empty_digest),
    ];
    let declaration = [D {
        from: "a",
        request: "B.css",
        to: "b",
        kind: K::Import,
    }];
    assert_eq!(
        policy::admit(
            &engine,
            &resources,
            &["a"],
            &declaration,
            &Limits::bounded(),
            &Never,
            &mut evidence
        )
        .unwrap_err()
        .disposition,
        Disposition::DependencyIncomplete
    );
    assert!(evidence.execution.is_some());
    assert!(
        evidence.evidence_error.is_none(),
        "a previous failed drain must not survive reuse"
    );
    let resources = [
        control_resource("a", "a.css", R::Stylesheet, b"", &empty_digest),
        control_resource("b", "b.css", R::Stylesheet, b"", &empty_digest),
    ];
    assert_eq!(
        policy::admit(
            &engine,
            &resources,
            &["a"],
            &declaration,
            &Limits::bounded(),
            &Never,
            &mut evidence
        )
        .unwrap_err()
        .disposition,
        Disposition::InvalidInput
    );
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_cancellation_deadline_and_identity_failure_never_launch() {
    use native::control_css::{self as policy, ResourceKind as R};
    struct Stop;
    impl Cancellation for Stop {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let digest = regen_core::sha256(b"a{}");
    let resources = [control_resource(
        "root",
        "main.css",
        R::Stylesheet,
        b"a{}",
        &digest,
    )];
    let mut evidence = policy::AdmissionEvidence::default();
    let cancelled = policy::admit(
        &engine,
        &resources,
        &["root"],
        &[],
        &Limits::bounded(),
        &Stop,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(cancelled.disposition, Disposition::Cancelled);
    assert!(evidence.native_results.is_empty());
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());
    let mut limits = Limits::bounded();
    limits.wall_ms = 0;
    let timed_out = policy::admit(
        &engine,
        &resources,
        &["root"],
        &[],
        &limits,
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(timed_out.disposition, Disposition::Timeout);
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());
    let changed = [control_resource(
        "root",
        "main.css",
        R::Stylesheet,
        b"b{}",
        &digest,
    )];
    let mismatched = policy::admit(
        &engine,
        &changed,
        &["root"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(mismatched.disposition, Disposition::InvalidInput);
    assert!(evidence.native_results.is_empty());
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());
}

#[test]
#[ignore = "Main supplies freshly instrumented esbuild registration"]
fn control_css_failure_custody_preserves_native_prefixes_and_clears_on_reuse() {
    use native::control_css::{self as policy, ResourceKind as R};
    let engine = engine("REGEN_ASSETS_ESBUILD_REGISTRATION");
    let good = b"a{color:red}";
    let bad = b"a{color:red";
    let hashes = [regen_core::sha256(good), regen_core::sha256(bad)];
    let resources = [
        control_resource("good", "good.css", R::Stylesheet, good, &hashes[0]),
        control_resource("bad", "bad.css", R::Stylesheet, bad, &hashes[1]),
    ];
    let mut evidence = policy::AdmissionEvidence::default();
    let error = policy::admit(
        &engine,
        &resources,
        &["good", "bad"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(error.code, "asset_native");
    assert_eq!(error.offset, None);
    assert_eq!(error.phase, DiagnosticPhase::Admission);
    assert_eq!(evidence.native_results.len(), 2);
    assert_eq!(
        evidence.native_results[0].disposition,
        Disposition::Completed
    );
    assert!(
        evidence.native_results[0]
            .events
            .iter()
            .any(|event| event.kind == "control-css/complete")
    );
    assert_eq!(evidence.native_results[1].disposition, error.disposition);
    assert_ne!(error.disposition, Disposition::Completed);
    assert!(evidence.execution.is_some());
    assert!(evidence.evidence_error.is_none());

    // A pre-launch identity failure clears the previous native failure, even
    // when its disposition may be the same. It must not look like native work.
    let changed = [control_resource(
        "good",
        "good.css",
        R::Stylesheet,
        bad,
        &hashes[0],
    )];
    let error = policy::admit(
        &engine,
        &changed,
        &["good"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert_eq!(error.disposition, Disposition::InvalidInput);
    assert_eq!(error.code, "control_css");
    assert_eq!(error.offset, None);
    assert_eq!(error.phase, DiagnosticPhase::Admission);
    assert!(evidence.native_results.is_empty());
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());

    // Success after failure moves observations into the admitted value, never
    // leaving failure evidence or making success evidence stale on the next call.
    policy::admit(
        &engine,
        &resources,
        &["good", "bad"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    let admitted = policy::admit(
        &engine,
        &resources[..1],
        &["good"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap();
    assert_eq!(admitted.native_results().len(), 1);
    assert!(evidence.native_results.is_empty());
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());
    policy::admit(
        &engine,
        &changed,
        &["good"],
        &[],
        &Limits::bounded(),
        &Never,
        &mut evidence,
    )
    .unwrap_err();
    assert!(evidence.native_results.is_empty());
    assert!(evidence.execution.is_none());
    assert!(evidence.evidence_error.is_none());
}
