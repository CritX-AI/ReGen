// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "reqif")]

use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
    sha256,
};
use regen_formats::{
    Context, Profile, check,
    reqifz::{Reqifz, pack},
};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::PathBuf,
};
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter, write::SimpleFileOptions};

const DOCUMENT: &[u8] = b"<REQ-IF/>";
const ATTACHMENT: &[u8] = b"illustration bytes for the exchange";

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn archive(entries: &[(&str, &[u8])], compression: CompressionMethod) -> TestResult<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(compression);
    for (name, bytes) in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, options)?;
        } else {
            zip.start_file(name, options)?;
            zip.write_all(bytes)?;
        }
    }
    Ok(zip.finish()?.into_inner())
}

fn open<'a>(bytes: &'a [u8], limits: &Limits) -> regen_core::Result<Reqifz<Cursor<&'a [u8]>>> {
    Reqifz::open(Cursor::new(bytes), limits, &NeverCancel)
}

fn refused(bytes: &[u8], code: &str) -> TestResult<regen_core::Error> {
    let Err(error) = open(bytes, &Limits::bounded()) else {
        return Err(format!("expected archive refusal {code}").into());
    };
    assert_eq!(error.code, code, "{error}");
    assert_eq!(error.disposition, Disposition::InvalidInput);
    Ok(error)
}

fn offset(bytes: &[u8], token: &[u8]) -> TestResult<usize> {
    Ok(bytes
        .windows(token.len())
        .position(|window| window == token)
        .ok_or("test fixture token missing")?)
}

fn overwrite(bytes: &mut [u8], pos: usize, value: &[u8]) -> TestResult {
    bytes
        .get_mut(pos..pos + value.len())
        .ok_or("test fixture offset outside archive")?
        .copy_from_slice(value);
    Ok(())
}

#[test]
fn rejects_unsafe_or_colliding_paths_before_opening_members() -> TestResult {
    for name in [
        "../escape",
        "/absolute",
        "part\\file",
        "C:drive",
        "a/./b",
        "a//b",
        "a/../b",
        "nul.txt",
        "name.",
        "control\u{7f}",
    ] {
        let bytes = archive(
            &[("sample.reqif", DOCUMENT), (name, ATTACHMENT)],
            CompressionMethod::Stored,
        )?;
        refused(&bytes, "reqifz_path")?;
    }
    for names in [
        ["A.bin", "a.bin"],
        ["Parent/one", "parent/two"],
        ["a", "a/child"],
        ["file", "file/"],
    ] {
        let [first, second] = names;
        let bytes = archive(
            &[
                ("sample.reqif", DOCUMENT),
                (first, ATTACHMENT),
                (second, ATTACHMENT),
            ],
            CompressionMethod::Stored,
        )?;
        refused(&bytes, "reqifz_path")?;
    }
    // The writer refuses duplicate names itself. Change both headers of the second regular entry
    // to the same spelling as the first, which a name-indexed reader would collapse.
    let mut bytes = archive(
        &[
            ("sample.reqif", DOCUMENT),
            ("one.bin", ATTACHMENT),
            ("two.bin", ATTACHMENT),
        ],
        CompressionMethod::Stored,
    )?;
    for _ in 0..2 {
        let at = offset(&bytes, b"two.bin")?;
        overwrite(&mut bytes, at, b"one.bin")?;
    }
    refused(&bytes, "reqifz_path")?;
    Ok(())
}

#[test]
fn rejects_bad_header_types_flags_and_counts() -> TestResult {
    let original = archive(
        &[("sample.reqif", DOCUMENT), ("data.bin", ATTACHMENT)],
        CompressionMethod::Stored,
    )?;
    let central = offset(&original, b"PK\x01\x02")?;
    let end = offset(&original, b"PK\x05\x06")?;
    for (at, replacement, code) in [
        (central + 8, [1, 0].as_slice(), "reqifz_archive"),
        (central + 10, [12, 0].as_slice(), "reqifz_archive"),
        (central + 40, &0o120_777_u16.to_le_bytes(), "reqifz_path"),
        (central + 40, &0o010_644_u16.to_le_bytes(), "reqifz_path"),
        (end + 8, [1, 0, 1, 0].as_slice(), "reqifz_archive"),
        (30, b"X", "reqifz_path"),
        // A valid document must not hide a different local name on a later attachment.
        (offset(&original, b"data.bin")?, b"note.bin", "reqifz_path"),
    ] {
        let mut bytes = original.clone();
        overwrite(&mut bytes, at, replacement)?;
        refused(&bytes, code)?;
    }
    refused(original.split_at(end).0, "reqifz_archive")?;
    Ok(())
}

#[test]
fn zip64_end_records_allow_short_values_but_must_agree() -> TestResult {
    let mut bytes = archive(&[("a.reqif", DOCUMENT)], CompressionMethod::Stored)?;
    let cd = offset(&bytes, b"PK\x01\x02")?;
    let end = offset(&bytes, b"PK\x05\x06")?;
    let mut zip64 = [0; 76];
    overwrite(&mut zip64, 0, b"PK\x06\x06")?;
    overwrite(&mut zip64, 4, &44_u64.to_le_bytes())?;
    overwrite(&mut zip64, 12, &[45, 0, 45, 0])?;
    overwrite(&mut zip64, 24, &1_u64.to_le_bytes())?;
    overwrite(&mut zip64, 32, &1_u64.to_le_bytes())?;
    overwrite(&mut zip64, 40, &((end - cd) as u64).to_le_bytes())?;
    overwrite(&mut zip64, 48, &(cd as u64).to_le_bytes())?;
    overwrite(&mut zip64, 56, b"PK\x06\x07")?;
    overwrite(&mut zip64, 64, &(end as u64).to_le_bytes())?;
    overwrite(&mut zip64, 72, &1_u32.to_le_bytes())?;
    bytes.splice(end..end, zip64);

    let limits = Limits::bounded();
    assert_eq!(
        open(&bytes, &limits)?.read_document(&limits, &NeverCancel)?,
        DOCUMENT
    );
    let mut sentinel = bytes.clone();
    overwrite(&mut sentinel, end + zip64.len() + 8, &[0xff; 12])?;
    assert_eq!(
        open(&sentinel, &limits)?.read_document(&limits, &NeverCancel)?,
        DOCUMENT
    );
    for (at, why) in [
        (end + 4, "bad ZIP64 end record"),
        (end + 40, "ZIP64 and ZIP32 end records disagree"),
        (end + 72, "bad ZIP64 locator"),
    ] {
        let mut malformed = bytes.clone();
        overwrite(&mut malformed, at, &[0])?;
        let error = refused(&malformed, "reqifz_archive")?;
        assert!(error.message.contains(why), "{error}");
    }
    Ok(())
}

// Extend the only local member and move the directory without modifying its entry.
fn extend_local(bytes: &mut Vec<u8>, extra: &[u8], descriptor: &[u8]) -> TestResult {
    let cd = offset(bytes, b"PK\x01\x02")?;
    let end = offset(bytes, b"PK\x05\x06")?;
    let name_len = u16::from_le_bytes(bytes.get(26..28).ok_or("missing name length")?.try_into()?);
    let data = 30 + usize::from(name_len);
    overwrite(bytes, 28, &u16::try_from(extra.len())?.to_le_bytes())?;
    let new_cd = u32::try_from(cd + extra.len() + descriptor.len())?;
    overwrite(bytes, end + 16, &new_cd.to_le_bytes())?;
    bytes.splice(cd..cd, descriptor.iter().copied());
    bytes.splice(data..data, extra.iter().copied());
    Ok(())
}

#[test]
fn local_zip64_size_pair_and_streaming_descriptors() -> TestResult {
    let original = archive(&[("a.reqif", DOCUMENT)], CompressionMethod::Deflated)?;
    let cd = offset(&original, b"PK\x01\x02")?;
    let crc = original.get(cd + 16..cd + 20).ok_or("missing CRC")?;
    let packed = u64::from(u32::from_le_bytes(
        original
            .get(cd + 20..cd + 24)
            .ok_or("missing packed size")?
            .try_into()?,
    ));
    let size = DOCUMENT.len() as u64;
    assert_ne!(packed, size); // The two ZIP64 fields must not be interchangeable.
    let limits = Limits::bounded();
    let mut local = original.clone();
    overwrite(&mut local, 4, &45_u16.to_le_bytes())?;
    overwrite(&mut local, 18, &u32::MAX.to_le_bytes())?;
    let extra = [
        &[1, 0, 16, 0][..],
        &size.to_le_bytes(),
        &packed.to_le_bytes(),
    ]
    .concat();
    extend_local(&mut local, &extra, &[])?;
    assert_eq!(
        open(&local, &limits)?.read_document(&limits, &NeverCancel)?,
        DOCUMENT
    );
    overwrite(&mut local, 30 + "a.reqif".len() + 4, &0_u64.to_le_bytes())?;
    let error = refused(&local, "reqifz_archive")?;
    assert!(error.message.contains("local size or CRC"), "{error}");

    for signature in [&[][..], b"PK\x07\x08"] {
        let mut streamed = original.clone();
        overwrite(&mut streamed, 4, &[45, 0, 8, 0])?;
        overwrite(&mut streamed, 14, &[0; 12])?;
        overwrite(&mut streamed, cd + 8, &8_u16.to_le_bytes())?;
        let descriptor = [signature, crc, &packed.to_le_bytes(), &size.to_le_bytes()].concat();
        let extra = [1, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        extend_local(&mut streamed, &extra, &descriptor)?;
        assert_eq!(
            open(&streamed, &limits)?.read_document(&limits, &NeverCancel)?,
            DOCUMENT
        );
        overwrite(&mut streamed, cd + extra.len() + descriptor.len() - 8, &[0])?;
        let error = refused(&streamed, "reqifz_archive")?;
        assert!(error.message.contains("data descriptor"), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_overlapping_extents_and_alternate_paths() -> TestResult {
    let mut bytes = archive(
        &[("a.reqif", DOCUMENT), ("data.bin", ATTACHMENT)],
        CompressionMethod::Stored,
    )?;
    let cd = offset(&bytes, b"PK\x01\x02")?;
    // The first member claims all bytes before the directory, including the second local entry.
    let data = offset(&bytes, DOCUMENT)?;
    let size = u32::try_from(cd - data)?.to_le_bytes();
    for at in [18, 22, cd + 20, cd + 24] {
        overwrite(&mut bytes, at, &size)?;
    }
    let error = refused(&bytes, "reqifz_archive")?;
    assert!(error.message.contains("overlapping ZIP members"), "{error}");

    let mut bytes = archive(&[("a.reqif", DOCUMENT)], CompressionMethod::Stored)?;
    let mut crc = flate2::Crc::new();
    crc.update(b"a.reqif");
    let alternate = [
        &[0x75, 0x70, 12, 0, 1][..],
        &crc.sum().to_le_bytes(),
        b"b.reqif",
    ]
    .concat();
    extend_local(&mut bytes, &alternate, &[])?;
    let error = refused(&bytes, "reqifz_archive")?;
    assert!(
        error.message.contains("alternate ZIP member path"),
        "{error}"
    );
    Ok(())
}

#[test]
fn limits_count_attachments_but_not_documents_or_directories() -> TestResult {
    let mut limits = Limits {
        resources: 2,
        ..Limits::bounded()
    };
    let bytes = archive(
        &[
            ("a.reqif", DOCUMENT),
            ("media/", b""),
            ("media/a.bin", ATTACHMENT),
            ("media/b.bin", ATTACHMENT),
        ],
        CompressionMethod::Stored,
    )?;
    assert_eq!(open(&bytes, &limits)?.attachments().count(), 2);
    limits.resources = 1;
    let Err(error) = open(&bytes, &limits) else {
        return Err("accepted more attachments than allowed".into());
    };
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing attachment refusal")?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        ("resources", 2, 1)
    );
    Ok(())
}

#[test]
fn counts_raw_entries_and_charges_paths_before_admission() -> TestResult {
    let mut limits = Limits {
        artifacts: 2,
        ..Limits::bounded()
    };
    let bytes = archive(
        &[
            ("nested/", b""),
            ("nested/sample.reqif", DOCUMENT),
            ("nested/data.bin", ATTACHMENT),
        ],
        CompressionMethod::Stored,
    )?;
    let Err(error) = open(&bytes, &limits) else {
        return Err("directory did not count toward admission".into());
    };
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing entry refusal")?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        ("artifacts", 3, 2)
    );

    limits = Limits {
        memory_bytes: 288 * 1024,
        ..Limits::bounded()
    };
    let part = "long".repeat(55);
    let names: Vec<_> = (0..24)
        .map(|i| format!("nested/{i}/{part}/{part}.bin"))
        .collect();
    let entries: Vec<_> = std::iter::once(("sample.reqif", DOCUMENT))
        .chain(names.iter().map(|name| (name.as_str(), ATTACHMENT)))
        .collect();
    let bytes = archive(&entries, CompressionMethod::Stored)?;
    let Err(error) = open(&bytes, &limits) else {
        return Err("unbudgeted member-name allocation".into());
    };
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing memory refusal")?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        ("memory_bytes", limits.memory_bytes)
    );
    assert!(refusal.observed > refusal.allowed);
    Ok(())
}

#[test]
fn distinguishes_missing_and_ambiguous_documents() -> TestResult {
    let missing = archive(
        &[("folder.reqif/", b""), ("attachment.png", ATTACHMENT)],
        CompressionMethod::Stored,
    )?;
    refused(&missing, "reqifz_no_document")?;
    let multiple = archive(
        &[("one.reqif", DOCUMENT), ("nested/other.REQIF", DOCUMENT)],
        CompressionMethod::Deflated,
    )?;
    let error = refused(&multiple, "reqifz_multiple_documents")?;
    assert!(error.message.contains("one.reqif") && error.message.contains("nested/other.REQIF"));
    Ok(())
}

#[test]
fn document_expansion_refuses_but_opaque_bytes_do_not_use_the_document_ceiling() -> TestResult {
    let limits = Limits {
        input_resource_bytes: 2048,
        ..Limits::bounded()
    };
    let xml = format!("<REQ-IF><!-- {} --></REQ-IF>", "note ".repeat(900));
    let document_archive = archive(&[("a.reqif", xml.as_bytes())], CompressionMethod::Deflated)?;
    let mut document_archive = open(&document_archive, &limits)?;
    let Err(error) = document_archive.read_document(&limits, &NeverCancel) else {
        return Err("unbounded XML expansion".into());
    };
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    let refusal =
        regen_formats::source::Refusal::of(&error).ok_or("missing XML expansion refusal")?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        ("input_resource_bytes", 2049, 2048)
    );

    let bytes = archive(
        &[("doc.reqif", DOCUMENT), ("notes.txt", xml.as_bytes())],
        CompressionMethod::Deflated,
    )?;
    let mut bytes = open(&bytes, &limits)?;
    assert_eq!(bytes.read_document(&limits, &NeverCancel)?, DOCUMENT);
    let member = bytes.attachments().next().ok_or("missing notes.txt")?.index;
    let mut decoded = String::new();
    bytes.open_member(member)?.read_to_string(&mut decoded)?;
    assert_eq!(decoded, xml);
    Ok(())
}

#[test]
fn corrupted_attachment_cannot_be_read_or_packed_successfully() -> TestResult {
    let mut bytes = archive(
        &[("sample.reqif", DOCUMENT), ("attachment.bin", ATTACHMENT)],
        CompressionMethod::Stored,
    )?;
    let at = offset(&bytes, ATTACHMENT)?;
    overwrite(&mut bytes, at, b"x")?;
    let mut archive = open(&bytes, &Limits::bounded())?;
    let member = archive
        .attachments()
        .next()
        .ok_or("missing attachment.bin")?
        .index;
    let Err(error) = std::io::copy(&mut archive.open_member(member)?, &mut std::io::sink()) else {
        return Err("corrupt attachment read successfully".into());
    };
    assert!(error.to_string().contains("CRC"), "{error}");
    let Err(error) = pack(
        Vec::new(),
        Some(&mut archive),
        "sample.reqif",
        DOCUMENT,
        &NeverCancel,
    ) else {
        return Err("corrupt attachment packed successfully".into());
    };
    assert_eq!(error.code, "reqifz_archive");
    assert!(error.message.contains("attachment.bin"), "{error}");
    Ok(())
}

#[test]
fn deterministic_pack_preserves_document_location_and_attachment_bytes() -> TestResult {
    let name = "nested/exchange.REQIF";
    let a = archive(
        &[
            ("nested/z.bin", ATTACHMENT),
            (name, b"old"),
            ("nested/a.bin", b"alpha"),
        ],
        CompressionMethod::Deflated,
    )?;
    let b = archive(
        &[
            (name, b"old"),
            ("nested/a.bin", b"alpha"),
            ("nested/z.bin", ATTACHMENT),
        ],
        CompressionMethod::Deflated,
    )?;
    let limits = Limits::bounded();
    let mut a = open(&a, &limits)?;
    let mut b = open(&b, &limits)?;
    let packed = pack(Vec::new(), Some(&mut a), name, DOCUMENT, &NeverCancel)?;
    assert_eq!(
        packed,
        pack(Vec::new(), Some(&mut b), name, DOCUMENT, &NeverCancel)?
    );
    let (packed, bindings) = packed;
    let mut roundtrip = open(&packed, &limits)?;
    assert_eq!(roundtrip.document().name, name);
    assert_eq!(roundtrip.read_document(&limits, &NeverCancel)?, DOCUMENT);
    let mut external = ZipArchive::new(Cursor::new(packed))?;
    let doc_file = external.by_index_data(0)?;
    assert_eq!(doc_file.compression(), CompressionMethod::Deflated);
    assert_eq!(doc_file.last_modified(), Some(DateTime::DEFAULT));
    for (item, expected) in bindings.iter().zip([b"alpha".as_slice(), ATTACHMENT]) {
        let mut file = external.by_name(&item.name)?;
        let mut payload = Vec::new();
        file.read_to_end(&mut payload)?;
        assert_eq!(payload, expected);
        assert_eq!(item.size, payload.len() as u64);
        assert_eq!(item.sha256, sha256(&payload));
    }
    assert_eq!(bindings.len(), 2);
    let (plain, _) =
        pack::<_, Cursor<&[u8]>>(Vec::new(), None, "result.reqif", DOCUMENT, &NeverCancel)?;
    assert_eq!(
        open(&plain, &limits)?.read_document(&limits, &NeverCancel)?,
        DOCUMENT
    );
    Ok(())
}

#[derive(serde::Deserialize)]
struct PinList<'a> {
    #[serde(borrow)]
    files: Vec<Pin<'a>>,
}

#[derive(serde::Deserialize)]
struct Pin<'a> {
    path: &'a str,
    bytes: u64,
    sha256: &'a str,
}
#[test]
#[ignore = "requires materialized upstream fixtures: set REGEN_UPSTREAM_DIR or materialize to .regen-upstream"]
fn reads_the_pinned_upstream_exchanges() -> TestResult {
    let root = std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    );
    let manifests = [
        include_str!("upstream-requirements/reqif/files.json"),
        include_str!("upstream-requirements/reqif-tools/files.json"),
    ];
    let mut examined = 0;
    let limits = Limits::bounded();
    for manifest in manifests {
        let manifest: PinList<'_> = serde_json::from_str(manifest)?;
        for Pin {
            path,
            bytes: expected_bytes,
            sha256: digest,
        } in manifest.files
        {
            if !path.ends_with(".reqifz") {
                continue;
            }
            examined += 1;
            let bytes = fs::read(root.join(path))?;
            assert_eq!(bytes.len() as u64, expected_bytes, "{path}");
            assert_eq!(sha256(&bytes), digest, "{path}");
            if path.contains("TC1700") {
                let error = refused(&bytes, "reqifz_multiple_documents")?;
                assert!(
                    error.message.contains("_0.reqif") && error.message.contains("_1.reqif"),
                    "{error}"
                );
                continue;
            }
            let mut input = open(&bytes, &limits)?;
            let xml = input.read_document(&limits, &NeverCancel)?;
            let checked = check(
                Profile::Reqif,
                &xml,
                &Context::default(),
                &limits,
                &NeverCancel,
            );
            if path.contains("polarion") {
                let Err(error) = checked else {
                    return Err(
                        "packed Polarion document unexpectedly accepted by the XML profile".into(),
                    );
                };
                assert_eq!(error.code, "reqif_identifier", "{error}");
            } else {
                checked?;
            }
            let (document, attachments, digest) = if path.contains("polarion") {
                (
                    "sample1_polarion.reqif",
                    0,
                    "470a1c9e18f99a1d8f2956da4a95a6037c1af6bb37536b25d07e36e495cca1fc",
                )
            } else if path.contains("nested_folder") {
                (
                    "sample/nested1/nested2/sample.reqif",
                    6,
                    "843c144ac069c965eb5b50a8226c11109c95987a170d2815e36f0ab5d320e58a",
                )
            } else {
                (
                    "sample.reqif",
                    2,
                    "843c144ac069c965eb5b50a8226c11109c95987a170d2815e36f0ab5d320e58a",
                )
            };
            assert_eq!(input.document().name, document, "{path}");
            assert_eq!(input.attachments().count(), attachments, "{path}");
            assert_eq!(sha256(&xml), digest, "{path}");
            if attachments != 0 {
                let attachment = document.rsplit_once('/').map_or_else(
                    || "Yin_yang.svg".to_owned(),
                    |(parent, _)| format!("{parent}/Yin_yang.svg"),
                );
                let index = input
                    .attachments()
                    .find(|m| m.name == attachment)
                    .ok_or("missing sibling SVG")?
                    .index;
                let mut svg = Vec::new();
                input.open_member(index)?.read_to_end(&mut svg)?;
                assert_eq!(
                    sha256(&svg),
                    "cc1b37ed66bc81663f1b09ab47355a88a42ba8794e77700b41bbf33663e738b4",
                    "{path}"
                );
            }
        }
    }
    assert_eq!(examined, 5);
    Ok(())
}
