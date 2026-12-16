// SPDX-License-Identifier: Apache-2.0
//! A native protocol fixture, not an image processor. Outputs are deliberately
//! opaque: the host verifies streamed bytes, not what a codec would decode.
use super::{Fallible, set};
use regen_core::{StreamHasher, sha256};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read, Write},
    path::Path,
};

struct Frame {
    kind: u8,
    metadata: Vec<u8>,
    payload: Vec<u8>,
}

fn receive(input: &mut impl Read) -> Fallible<Frame> {
    let (mut kind, mut metadata_len, mut payload_len) = ([0; 1], [0; 4], [0; 8]);
    input.read_exact(&mut kind)?;
    input.read_exact(&mut metadata_len)?;
    input.read_exact(&mut payload_len)?;
    let metadata_len = usize::try_from(u32::from_be_bytes(metadata_len))?;
    let payload_len = usize::try_from(u64::from_be_bytes(payload_len))?;
    assert!(metadata_len <= 1 << 20 && payload_len <= 1 << 20);
    let mut metadata = vec![0; metadata_len];
    let mut payload = vec![0; payload_len];
    input.read_exact(&mut metadata)?;
    input.read_exact(&mut payload)?;
    let [kind] = kind;
    Ok(Frame {
        kind,
        metadata,
        payload,
    })
}

fn send(out: &mut impl Write, kind: u8, metadata: &[u8], payload: &[u8]) -> io::Result<()> {
    out.write_all(&[kind])?;
    out.write_all(&(metadata.len() as u32).to_be_bytes())?;
    out.write_all(&(payload.len() as u64).to_be_bytes())?;
    out.write_all(metadata)?;
    out.write_all(payload)?;
    out.flush()
}

fn field<'a>(value: &'a Value, path: &str) -> Fallible<&'a Value> {
    value
        .pointer(path)
        .ok_or_else(|| format!("fixture missing field {path}").into())
}

fn text<'a>(value: &'a Value, path: &str) -> Fallible<&'a str> {
    field(value, path)?
        .as_str()
        .ok_or_else(|| format!("fixture field {path} is not text").into())
}

fn number(value: &Value, path: &str) -> Fallible<u64> {
    field(value, path)?
        .as_u64()
        .ok_or_else(|| format!("fixture field {path} is not an integer").into())
}

fn array<'a>(value: &'a Value, path: &str) -> Fallible<&'a [Value]> {
    field(value, path)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("fixture field {path} is not an array").into())
}

fn key(original: &str, specification: &[u8], descriptor: &str) -> String {
    let mut hash = StreamHasher::default();
    for part in [
        b"regen.site-images.key/1".as_slice(),
        original.as_bytes(),
        specification,
        descriptor.as_bytes(),
    ] {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hash.finish()
}

pub(super) fn run(path: &Path) -> Fallible {
    let descriptor_bytes = std::fs::read(path)?;
    let descriptor: Value = serde_json::from_slice(&descriptor_bytes)?;
    let descriptor_sha256 = sha256(&descriptor_bytes);
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut control = |kind, value: Value| send(&mut out, kind, &serde_json::to_vec(&value)?, &[]);

    let frame = receive(&mut input)?;
    assert_eq!(frame.kind, 1);
    let hello: Value = serde_json::from_slice(&frame.metadata)?;
    let mut limits = field(&hello, "/limits")?
        .as_object()
        .ok_or("missing limits")?
        .clone();
    let accepted = field(&descriptor, "/operations/0/limits")?;
    for (name, value) in &mut limits {
        let local = number(accepted, &format!("/{name}"))?;
        let peer = value.as_u64().ok_or("invalid limit")?;
        assert!(
            peer <= local,
            "host exceeded the common:1 fixture limit for {name}"
        );
        *value = peer.min(local).into();
    }
    let credit_ceiling = limits
        .get("credit_bytes")
        .and_then(Value::as_u64)
        .ok_or("no credit limit")?;
    control(
        2,
        json!({"protocol_major":1,"minor":0,"features":["raw-data/1","duplex-credit/1"],
        "limits":limits,"nonce":field(&hello,"/nonce")?,"descriptor_sha256":descriptor_sha256}),
    )?;
    let frame = receive(&mut input)?;
    assert_eq!(frame.kind, 3);
    let request: Value = serde_json::from_slice(&frame.metadata)?;
    let invocation = field(&request, "/invocation")?;
    assert_eq!(number(invocation, "/contract_major")?, 1);
    assert_eq!(field(invocation, "/limits")?, field(&hello, "/limits")?);
    let rid = field(invocation, "/request_id")?;
    control(4, json!({"request_id":rid}))?;

    let originals = array(invocation, "/inputs")?;
    let config_id = text(invocation, "/operation/config/artifact/id")?;
    let resources = array(invocation, "/resources/resources")?;
    let mut declared_inputs = BTreeSet::from([config_id]);
    for original in originals {
        declared_inputs.insert(text(original, "/id")?);
    }
    for resource in resources {
        declared_inputs.insert(text(resource, "/artifact/id")?);
    }
    let mut expected = 0;
    for role in array(invocation, "/expected_outputs")? {
        expected += number(role, "/maximum")?;
    }
    assert!(declared_inputs.len() as u64 + expected <= number(&hello, "/limits/streams")?);
    let mut open = BTreeMap::<u64, (String, Vec<u8>)>::new();
    let mut received = BTreeMap::new();
    while received.len() < declared_inputs.len() {
        let frame = receive(&mut input)?;
        if frame.kind == 8 {
            let position = u128::from_be_bytes(frame.metadata.as_slice().try_into()?);
            let stream = (position >> 64) as u64;
            let offset = position as u64;
            let (_, bytes) = open.get_mut(&stream).ok_or("unopened input")?;
            assert_eq!(offset, bytes.len() as u64);
            bytes.extend_from_slice(&frame.payload);
            continue;
        }
        let value: Value = serde_json::from_slice(&frame.metadata)?;
        let stream = number(&value, "/stream_id")?;
        match frame.kind {
            6 => {
                let binding = field(&value, "/content/artifact")?;
                open.insert(stream, (text(binding, "/id")?.to_owned(), Vec::new()));
                let bytes = number(binding, "/bytes")?;
                assert!(bytes <= credit_ceiling);
                if bytes != 0 {
                    control(
                        7,
                        json!({"request_id":rid,"stream_id":stream,"grant_bytes":bytes}),
                    )?;
                }
            }
            9 => {
                let (id, bytes) = open.remove(&stream).ok_or("unopened input")?;
                assert_eq!(number(&value, "/bytes")?, bytes.len() as u64);
                assert_eq!(text(&value, "/sha256")?, sha256(&bytes));
                assert!(received.insert(id, bytes).is_none());
            }
            kind => return Err(format!("unexpected host frame {kind}").into()),
        }
    }

    let recipe_bytes = received.get(config_id).ok_or("recipe not received")?;
    let recipe: Value = serde_json::from_slice(recipe_bytes)?;
    assert_eq!(text(&recipe, "/on_failure")?, "refuse_original");
    let names = array(&recipe, "/originals")?;
    let widths = array(&recipe, "/widths")?;
    let specification = serde_json::to_vec(&json!({"format":"regen.site-images.variants/1",
        "widths":widths,"output":field(&recipe,"/output")?}))?;
    let mut declarations = BTreeMap::new();
    for resource in resources {
        if text(resource, "/artifact/role")? == "output-declaration" {
            let id = text(resource, "/artifact/id")?;
            let declaration: Value =
                serde_json::from_slice(received.get(id).ok_or("missing declaration")?)?;
            declarations.insert(text(&declaration, "/id")?.to_owned(), declaration);
        }
    }

    let mut inventory = Vec::new();
    let mut stream = 1u64;
    let mut emit = |id: &str, bytes: &[u8]| -> Fallible<(usize, String)> {
        let declaration = declarations.get(id).ok_or("undeclared output")?;
        let begin = json!({"request_id":rid,"stream_id":stream,
            "content":{"direction":"output","declaration":declaration}});
        send(&mut out, 6, &serde_json::to_vec(&begin)?, &[])?;
        let frame = receive(&mut input)?;
        let credit: Value = serde_json::from_slice(&frame.metadata)?;
        assert_eq!(frame.kind, 7);
        assert_eq!(number(&credit, "/stream_id")?, stream);
        assert!(number(&credit, "/grant_bytes")? >= bytes.len() as u64);
        let position = (u128::from(stream) << 64).to_be_bytes();
        send(&mut out, 8, &position, bytes)?;
        let digest = sha256(bytes);
        let end = json!({"request_id":rid,"stream_id":stream,"bytes":bytes.len(),"sha256":digest});
        send(&mut out, 9, &serde_json::to_vec(&end)?, &[])?;
        inventory.push(json!({"kind":field(declaration,"/kind")?,"artifact":{"id":id,
            "role":field(declaration,"/role")?,"media_type":field(declaration,"/media_type")?,
            "profile":field(declaration,"/profile")?,"bytes":bytes.len(),"sha256":digest,"display_name":null}}));
        stream += 2;
        Ok((bytes.len(), digest))
    };

    let mut rows = Vec::new();
    let mut fault = "";
    assert_eq!(names.len(), originals.len());
    for (index, (name, original)) in names.iter().zip(originals).enumerate() {
        let name = name.as_str().ok_or("invalid original name")?;
        let bytes = received
            .get(text(original, "/id")?)
            .ok_or("missing original")?;
        let source = std::str::from_utf8(bytes)?;
        if source.starts_with("only-alone:") {
            assert_eq!(
                names.len(),
                1,
                "only the changed original should reach the helper"
            );
        }
        if let Some(mode) = source.strip_prefix("tamper:") {
            fault = mode;
        }
        let original_sha = sha256(bytes);
        let mut row = json!({"name":name,"sha256":original_sha,"bytes":bytes.len(),
            "key":key(&original_sha,&specification,&descriptor_sha256),
            "width":null,"height":null,"variants":[],"refusal":null});
        if source == "refuse" {
            set(
                &mut row,
                "refusal",
                json!({"code":"pixels","limit":"fixture_pixels","observed":11,"allowed":10,
                "message":"fixture original exceeds the limit","remedy":"use a smaller fixture original"}),
            )?;
            rows.push(row);
            continue;
        }
        let oriented = if name.ends_with("z.png") { 3u64 } else { 6u64 };
        set(&mut row, "width", oriented.into())?;
        set(&mut row, "height", oriented.into())?;
        let mut variants = Vec::new();
        for declared in widths {
            let declared = declared.as_u64().ok_or("invalid requested width")?;
            let width = declared.min(oriented);
            let id = format!("variant/{index}/{declared}");
            let (len, digest) = emit(&id, format!("{source}:{width}").as_bytes())?;
            variants.push(json!({"name":format!("{name}-{width}w.png"),"artifact":id,
                "width":width,"height":width,"media_type":"image/png","bytes":len,"sha256":digest}));
            if width == oriented {
                break;
            }
        }
        set(&mut row, "variants", variants.into())?;
        rows.push(row);
    }
    let unrelated = "0".repeat(64);
    let recipe_sha = if fault == "wrong-recipe" {
        unrelated.clone()
    } else {
        sha256(recipe_bytes)
    };
    let provider_sha = if fault == "wrong-provider" {
        &unrelated
    } else {
        &descriptor_sha256
    };
    tamper_variants(fault, &unrelated, &mut rows)?;
    let record = json!({"format":"regen.site-images.record/1",
        "recipe":{"name":field(&recipe,"/name")?,"sha256":recipe_sha,"variants_sha256":sha256(&specification)},
        "provider":{"descriptor_sha256":provider_sha,"description":"site-images protocol fixture"},
        "originals":rows});
    let serialized = serde_json::to_string(&record)?;
    let serialized = if fault == "duplicate-key" {
        format!(
            "{{\"format\":\"regen.site-images.record/1\",{}",
            serialized
                .strip_prefix('{')
                .ok_or("record is not an object")?
        )
    } else {
        serialized
    };
    emit("record", serialized.as_bytes())?;
    let complete = json!({"request_id":rid,"disposition":"completed","reports":[],"diagnostics":[],
        "outputs":{"format":"regen.outputs/1","request_id":rid,"entries":inventory,
            "inverse_mode":"primary_output_only","disclosure_state":"unknown","disclosures":[],"source_carrying_codec":false}});
    send(&mut out, 11, &serde_json::to_vec(&complete)?, &[])?;
    Ok(())
}

fn tamper_variants(fault: &str, unrelated: &str, rows: &mut [Value]) -> Fallible {
    if matches!(
        fault,
        "" | "duplicate-key" | "wrong-recipe" | "wrong-provider"
    ) {
        return Ok(());
    }
    let variants = rows
        .first_mut()
        .and_then(|row| row.pointer_mut("/variants"))
        .and_then(Value::as_array_mut)
        .ok_or("missing variant array")?;
    match fault {
        "wrong-sha" => set(
            variants.first_mut().ok_or("missing variant")?,
            "sha256",
            unrelated.into(),
        )?,
        "wrong-length" => set(
            variants.first_mut().ok_or("missing variant")?,
            "bytes",
            0.into(),
        )?,
        "missing-variant" => {
            variants.pop().ok_or("missing variant")?;
        }
        "extra-variant" => {
            let mut extra = variants.first().ok_or("missing variant")?.clone();
            set(&mut extra, "artifact", "variant/0/999".into())?;
            set(&mut extra, "width", 999.into())?;
            set(&mut extra, "name", "photos/z.png-999w.png".into())?;
            variants.push(extra);
        }
        _ => return Err(format!("unknown fixture fault {fault}").into()),
    }
    Ok(())
}
