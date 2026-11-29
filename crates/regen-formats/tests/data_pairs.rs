// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "yaml", feature = "toml", feature = "jsonl"))]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Profile, json, jsonl, toml, yaml};

#[test]
fn conversion_refusals_identify_the_original_value() -> Result<(), Box<dyn std::error::Error>> {
    let l = Limits::bounded();
    for (input, code, offset) in [
        ("  [1]", "yaml_toml_root", 2),
        ("a: null", "yaml_toml_null", 3),
        ("a: [0x8000000000000000]", "yaml_toml_integer", 4),
        ("a: 1e999", "yaml_toml_float", 3),
    ] {
        let error = yaml::Document::parse(input.as_bytes(), &l)?
            .to_toml_checked(&l, &NeverCancel)
            .err()
            .ok_or("conversion accepted an unrepresentable value")?;
        assert_eq!((error.code, error.offset), (code, Some(offset)));
    }
    for (input, code) in [
        ("d = 2001-02-03", "toml_yaml_datetime"),
        ("n = -nan", "toml_yaml_nonfinite"),
    ] {
        let error = toml::Document::parse(input.as_bytes(), &l)?
            .to_yaml_checked(&l, &NeverCancel)
            .err()
            .ok_or("conversion accepted an unrepresentable value")?;
        assert_eq!((error.code, error.offset), (code, Some(4)));
    }
    let e = jsonl::from_json_checked(&json::Document::parse(b"  null", &l)?, &l, &NeverCancel)
        .err()
        .ok_or("conversion accepted an unrepresentable value")?;
    assert_eq!((e.code, e.offset), ("json_jsonl_root", Some(2)));
    let wide: Vec<u8> = "\u{feff}k: null"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(
        yaml::Document::parse(&wide, &l)?
            .to_toml_checked(&l, &NeverCancel)
            .err()
            .ok_or("conversion accepted an unrepresentable value")?
            .offset,
        Some(8)
    );
    Ok(())
}

#[test]
fn toml_yaml_roundtrip_observes_values_and_numeric_spelling() -> regen_core::Result<()> {
    let limits = Limits::bounded();
    for (input, holds) in [
        (br#""a.b": [true, 1.5, 2]"#.as_slice(), true),
        (b"v: [0x10, !!float 1]".as_slice(), false),
    ] {
        let forward =
            yaml::Document::parse(input, &limits)?.to_toml_checked(&limits, &NeverCancel)?;
        let back =
            toml::Document::parse(&forward, &limits)?.to_yaml_checked(&limits, &NeverCancel)?;
        assert_eq!(
            regen_formats::measure::laws::values_equal(
                Profile::Yaml,
                input,
                &back,
                &limits,
                &NeverCancel
            )?,
            holds
        );
    }
    for (input, holds) in [
        (br#""a.b" = [true, 1.5, 2]"#.as_slice(), true),
        (b"v = 0x10".as_slice(), false),
    ] {
        let forward =
            toml::Document::parse(input, &limits)?.to_yaml_checked(&limits, &NeverCancel)?;
        let back =
            yaml::Document::parse(&forward, &limits)?.to_toml_checked(&limits, &NeverCancel)?;
        assert_eq!(
            regen_formats::measure::laws::values_equal(
                Profile::Toml,
                input,
                &back,
                &limits,
                &NeverCancel
            )?,
            holds
        );
    }
    Ok(())
}

#[test]
fn yaml_key_limit_counts_quoted_characters_not_utf8_bytes_or_decoded_length()
-> regen_core::Result<()> {
    let limits = Limits::bounded();
    for (prefix, explicit) in [(1020, false), (1021, true)] {
        let key = format!(r"{}\n", "é".repeat(prefix));
        let json = format!(r#"{{"{key}":true}}"#);
        let toml = format!(r#""{key}" = true"#);
        let expected = if explicit {
            format!(r#"{{? "{key}" : true}}"#)
        } else {
            format!(r#"{{"{key}": true}}"#)
        };
        for output in [
            yaml::from_json_checked(
                &json::Document::parse(json.as_bytes(), &limits)?,
                &limits,
                &NeverCancel,
            )?,
            toml::Document::parse(toml.as_bytes(), &limits)?
                .to_yaml_checked(&limits, &NeverCancel)?,
        ] {
            assert_eq!(output, expected.as_bytes());
            assert_eq!(
                yaml::Document::parse(&output, &limits)?.to_json_checked(&limits, &NeverCancel)?,
                json.as_bytes()
            );
        }
    }
    Ok(())
}

#[test]
fn json_values_and_record_boundaries_return_exactly() -> regen_core::Result<()> {
    let l = Limits::bounded();
    let key = "x".repeat(1200);
    for input in [
        "[]".to_owned(),
        format!(r#" [{{"{key}":[null,false,-0,1.20E+10,"\u0085","a\nb"]}},[],[]] "#),
    ] {
        let doc = json::Document::parse(input.as_bytes(), &l)?;
        let expected =
            regen_formats::serialize(Profile::Json, input.as_bytes(), &l, &NeverCancel, false)?;
        let yaml = yaml::from_json_checked(&doc, &l, &NeverCancel)?;
        let records = jsonl::from_json_checked(&doc, &l, &NeverCancel)?;
        assert_eq!(
            yaml::Document::parse(&yaml, &l)?.to_json_checked(&l, &NeverCancel)?,
            expected
        );
        assert_eq!(
            jsonl::Document::parse(&records, &l)?.to_json_checked(&l, &NeverCancel)?,
            expected
        );
        let back =
            jsonl::from_json_checked(&json::Document::parse(&expected, &l)?, &l, &NeverCancel)?;
        assert_eq!(records, back);
        if expected == b"[]" {
            assert_eq!(records.as_slice(), b"");
        }
    }
    Ok(())
}
