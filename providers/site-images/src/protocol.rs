// SPDX-License-Identifier: Apache-2.0
//! The helper's side of the `regen` executable provider protocol: one process,
//! one invocation, one batch.
//!
//! What the host supplies (all of it in one INVOKE):
//!
//! - `inputs`: the originals, in the recipe's order, one artifact each
//!   (`image/jpeg` or `image/png` with the profiles of
//!   [`crate::descriptor`]);
//! - the configuration artifact: the recipe (`application/json`, the
//!   recipe schema binding);
//! - `expected_outputs`: role `variant` (`primary_optional`, minimum 0,
//!   maximum the number of variant declarations) and role `record`
//!   (`primary_required`, exactly 1);
//! - one output declaration resource per possible variant, with the
//!   identifier `variant/<index>/<width>` for every original index and every
//!   recipe width, and one with the identifier `record`.
//!
//! The host starts the streams for the recipe and resources before the originals.
//! The helper credits one stream at a time and emits the variants of each
//! original before crediting the next one. It emits the record last.
//! A refused original is in the record and in a warning diagnostic; the batch
//! completes unless the recipe says `fail_batch`.
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    sync::mpsc::{Receiver, sync_channel},
};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    engine::{Engine, admit},
    recipe::{OnFailure, Recipe, hex},
    record::{self, OriginalEntry, VariantEntry},
    refusal::{Refusal, SIZE_ADVICE},
};

/// Memory kept back from the negotiated `memory_bytes` for the program,
/// thread stacks, frame buffers and allocator overhead.
pub const RESERVE_BYTES: u64 = 24 * 1024 * 1024;
/// Largest control metadata the helper reads before the limits are known.
const FIRST_CONTROL_BYTES: u64 = 1024 * 1024;

const HELLO: u8 = 1;
const HELLO_ACK: u8 = 2;
const INVOKE: u8 = 3;
const READY: u8 = 4;
const REJECT: u8 = 5;
const STREAM_BEGIN: u8 = 6;
const CREDIT: u8 = 7;
const DATA: u8 = 8;
const STREAM_END: u8 = 9;
const CANCEL: u8 = 10;
const COMPLETE: u8 = 11;

/// An identifier as the host's contracts define it.
#[must_use]
pub(crate) fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

struct Frame {
    kind: u8,
    metadata: Vec<u8>,
    payload: Vec<u8>,
}

/// Read frames on their own thread so that cancellation is seen between
/// steps. A frame larger than the bounds is an error, never an allocation.
fn reader(mut input: impl Read + Send + 'static, bound: u64) -> Receiver<Result<Frame, String>> {
    let (sender, receiver) = sync_channel(1);
    std::thread::spawn(move || {
        loop {
            let mut prefix = [0u8; 13];
            match input.read_exact(&mut prefix) {
                Ok(()) => {}
                Err(error) => {
                    let _ = sender.send(Err(format!("host input ended: {error}")));
                    return;
                }
            }
            let [kind, m0, m1, m2, m3, p0, p1, p2, p3, p4, p5, p6, p7] = prefix;
            let metadata_length = u64::from(u32::from_be_bytes([m0, m1, m2, m3]));
            let payload_length = u64::from_be_bytes([p0, p1, p2, p3, p4, p5, p6, p7]);
            if metadata_length > bound || payload_length > bound {
                let _ = sender.send(Err(format!(
                    "host frame of kind {kind} declares {metadata_length} metadata and {payload_length} payload bytes, more than {bound}{SIZE_ADVICE}"
                )));
                return;
            }
            let mut metadata = vec![0; usize::try_from(metadata_length).unwrap_or(0)];
            let mut payload = vec![0; usize::try_from(payload_length).unwrap_or(0)];
            if let Err(error) = input
                .read_exact(&mut metadata)
                .and_then(|()| input.read_exact(&mut payload))
            {
                let _ = sender.send(Err(format!("host frame cut short: {error}")));
                return;
            }
            if sender
                .send(Ok(Frame {
                    kind,
                    metadata,
                    payload,
                }))
                .is_err()
            {
                return;
            }
        }
    });
    receiver
}

struct Incoming<'a> {
    bytes: u64,
    digest: &'a str,
    stream: Option<u64>,
    ended: bool,
}

#[derive(Default)]
struct Inputs<'a> {
    artifacts: BTreeMap<&'a str, Incoming<'a>>,
    streams: BTreeMap<u64, &'a str>,
}

impl<'a> Inputs<'a> {
    fn add(&mut self, artifact: &'a Value) -> Result<&'a str, String> {
        let id = text(artifact, "id")?;
        let incoming = Incoming {
            bytes: number(artifact, "bytes")?,
            digest: text(artifact, "sha256")?,
            stream: None,
            ended: false,
        };
        if self.artifacts.insert(id, incoming).is_some() {
            return Err("duplicate input artifact; assign a distinct ID to each input".into());
        }
        Ok(id)
    }

    fn begin(&mut self, value: &Value) -> Result<(), String> {
        let stream = number(value, "stream_id")?;
        let artifact = value
            .pointer("/content/artifact")
            .ok_or("stream without artifact")?;
        let (id, incoming) = self
            .artifacts
            .get_key_value(text(artifact, "id")?)
            .ok_or("undeclared input stream")?;
        if stream == 0
            || !stream.is_multiple_of(2)
            || incoming.stream.is_some()
            || self.streams.contains_key(&stream)
            || incoming.bytes != number(artifact, "bytes")?
            || incoming.digest != text(artifact, "sha256")?
        {
            return Err("stream does not match an unopened input declaration".into());
        }
        let id = *id;
        self.streams.insert(stream, id);
        self.artifacts.get_mut(id).ok_or("unknown artifact")?.stream = Some(stream);
        Ok(())
    }

    fn end(&mut self, value: &Value, bytes: u64, digest: &str) -> Result<(), String> {
        let stream = number(value, "stream_id")?;
        let id = self
            .streams
            .get(&stream)
            .ok_or("end of an unknown stream")?;
        let incoming = self.artifacts.get_mut(id).ok_or("unknown artifact")?;
        if incoming.ended
            || bytes != incoming.bytes
            || bytes != number(value, "bytes")?
            || digest != incoming.digest
            || digest != text(value, "sha256")?
        {
            return Err(format!(
                "stream {stream} ended with other bytes than were received"
            ));
        }
        incoming.ended = true;
        Ok(())
    }
}

fn data_header(metadata: &[u8]) -> Result<(u64, u64), String> {
    let (stream, offset) = metadata
        .split_at_checked(8)
        .ok_or("DATA metadata is not 16 bytes")?;
    let number = |bytes: &[u8]| {
        bytes
            .try_into()
            .map(u64::from_be_bytes)
            .map_err(|error| format!("DATA metadata is not 16 bytes: {error}"))
    };
    Ok((number(stream)?, number(offset)?))
}

struct Output {
    id: String,
    role: String,
    media_type: String,
    profile: Value,
    kind: String,
    maximum_bytes: u64,
    declaration: Value,
}

impl Output {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let declaration = parse(bytes)?;
        Ok(Self {
            id: text(&declaration, "id")?.to_owned(),
            role: text(&declaration, "role")?.to_owned(),
            media_type: text(&declaration, "media_type")?.to_owned(),
            profile: declaration.get("profile").cloned().unwrap_or(Value::Null),
            kind: text(&declaration, "kind")?.to_owned(),
            maximum_bytes: number(&declaration, "maximum_bytes")?,
            declaration,
        })
    }
}

struct Session<W: Write> {
    out: W,
    frames: Receiver<Result<Frame, String>>,
    request: String,
    limits: Map<String, Value>,
    next_output: u64,
    inventory: Vec<Value>,
    diagnostics: Vec<Value>,
}

fn number(value: &Value, key: &str) -> Result<u64, String> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("host field {key:?} is not an unsigned integer"))
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("host field {key:?} is not text"))
}

fn parse(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|error| format!("host control metadata: {error}"))
}

/// The process stopped for a cancellation it answered.
struct Cancelled;

enum Stop {
    Cancelled,
    Failed(String),
}
impl From<String> for Stop {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}
impl From<&str> for Stop {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_owned())
    }
}
impl From<Cancelled> for Stop {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl<W: Write> Session<W> {
    fn limit(&self, key: &str) -> u64 {
        self.limits.get(key).and_then(Value::as_u64).unwrap_or(0)
    }

    fn control(&mut self, kind: u8, value: &Value) -> Result<(), String> {
        let metadata = value.to_string().into_bytes();
        let length = u32::try_from(metadata.len())
            .map_err(|error| format!("control metadata too long: {error}"))?;
        let mut prefix = Vec::with_capacity(13);
        prefix.push(kind);
        prefix.extend_from_slice(&length.to_be_bytes());
        prefix.extend_from_slice(&0u64.to_be_bytes());
        self.out
            .write_all(&prefix)
            .and_then(|()| self.out.write_all(&metadata))
            .and_then(|()| self.out.flush())
            .map_err(|error| format!("writing to the host: {error}"))
    }

    fn data(&mut self, stream: u64, offset: u64, payload: &[u8]) -> Result<(), String> {
        let mut prefix = Vec::with_capacity(29);
        prefix.push(DATA);
        prefix.extend_from_slice(&16u32.to_be_bytes());
        prefix.extend_from_slice(
            &u64::try_from(payload.len())
                .unwrap_or(u64::MAX)
                .to_be_bytes(),
        );
        prefix.extend_from_slice(&stream.to_be_bytes());
        prefix.extend_from_slice(&offset.to_be_bytes());
        self.out
            .write_all(&prefix)
            .and_then(|()| self.out.write_all(payload))
            .map_err(|error| format!("writing to the host: {error}"))
    }

    fn next(&mut self) -> Result<Frame, String> {
        self.frames
            .recv()
            .map_err(|error| format!("host input closed: {error}"))?
    }

    /// Answer a cancellation: COMPLETE with disposition cancelled.
    fn cancelled(&mut self) -> Result<Cancelled, String> {
        let request = self.request.clone();
        self.control(
            COMPLETE,
            &json!({"request_id": request, "disposition": "cancelled",
                "outputs": inventory(&request, &[]), "reports": [], "diagnostics": []}),
        )?;
        Ok(Cancelled)
    }

    /// Handle controls that can arrive without any credit for a host stream.
    fn side_frame(
        &mut self,
        inputs: &mut Inputs<'_>,
        frame: &Frame,
    ) -> Result<Option<(u64, u64)>, Stop> {
        match frame.kind {
            STREAM_BEGIN => inputs.begin(&parse(&frame.metadata)?)?,
            // A zero-length input needs no credit and can close while we emit.
            STREAM_END => inputs.end(&parse(&frame.metadata)?, 0, &hex(&Sha256::digest([])))?,
            CREDIT => {
                let value = parse(&frame.metadata)?;
                let stream = number(&value, "stream_id")?;
                let grant = number(&value, "grant_bytes")?;
                if stream.is_multiple_of(2) || stream >= self.next_output {
                    return Err("credit for an unknown output stream".into());
                }
                return Ok(Some((stream, grant)));
            }
            CANCEL => return Err(self.cancelled()?.into()),
            kind => return Err(format!("unexpected host frame of kind {kind}").into()),
        }
        Ok(None)
    }

    fn receive(
        &mut self,
        inputs: &mut Inputs<'_>,
        id: &str,
        retain: bool,
    ) -> Result<Vec<u8>, Stop> {
        let (stream, bytes) = loop {
            let incoming = inputs.artifacts.get(id).ok_or("unknown artifact")?;
            if incoming.ended {
                return Ok(Vec::new());
            }
            if let Some(stream) = incoming.stream {
                break (stream, incoming.bytes);
            }
            let frame = self.next()?;
            self.side_frame(inputs, &frame)?;
        };
        let mut data = Vec::new();
        if retain {
            data.try_reserve_exact(usize::try_from(bytes).unwrap_or(usize::MAX))
                .map_err(|error| {
                    format!("cannot hold {bytes} bytes of input: {error}{SIZE_ADVICE}")
                })?;
        }
        let mut hash = Sha256::new();
        let mut received = 0u64;
        let mut granted = 0u64;
        let credit_bytes = self.limit("credit_bytes").min(self.limit("queue_bytes"));
        loop {
            if received == granted && received < bytes {
                let grant = (bytes - received).min(credit_bytes);
                self.control(
                    CREDIT,
                    &json!({"request_id": self.request, "stream_id": stream, "grant_bytes": grant}),
                )?;
                granted += grant;
            }
            let frame = self.next()?;
            match frame.kind {
                DATA => {
                    let (data_stream, offset) = data_header(&frame.metadata)?;
                    let length = u64::try_from(frame.payload.len()).unwrap_or(u64::MAX);
                    if data_stream != stream || offset != received || length > granted - received {
                        return Err("DATA outside its stream, offset or credit".into());
                    }
                    hash.update(&frame.payload);
                    if retain {
                        data.extend_from_slice(&frame.payload);
                    }
                    received += length;
                }
                STREAM_END => {
                    let value = parse(&frame.metadata)?;
                    if number(&value, "stream_id")? == stream {
                        inputs.end(&value, received, &hex(&hash.finalize()))?;
                        return Ok(data);
                    }
                    inputs.end(&value, 0, &hex(&Sha256::digest([])))?;
                }
                _ => {
                    self.side_frame(inputs, &frame)?;
                }
            }
        }
    }

    /// Stream one output: begin, data within credit, end.
    fn emit(
        &mut self,
        inputs: &mut Inputs<'_>,
        output: &Output,
        bytes: &[u8],
        digest: &str,
    ) -> Result<(), Stop> {
        let stream = self.next_output;
        self.next_output += 2;
        let request = self.request.clone();
        self.control(
            STREAM_BEGIN,
            &json!({"request_id": request, "stream_id": stream,
                "content": {"direction": "output", "declaration": output.declaration}}),
        )?;
        let frame_bytes = self.limit("frame_bytes").max(1);
        let mut offset = 0usize;
        let mut credit = 0u64;
        while offset < bytes.len() {
            if credit == 0 {
                self.out
                    .flush()
                    .map_err(|error| format!("writing to the host: {error}"))?;
                let frame = self.next()?;
                if let Some((id, grant)) = self.side_frame(inputs, &frame)?
                    && id == stream
                {
                    credit = grant;
                }
                continue;
            }
            let remaining = u64::try_from(bytes.len() - offset).unwrap_or(u64::MAX);
            let count = usize::try_from(credit.min(frame_bytes).min(remaining)).unwrap_or(0);
            let chunk = bytes.get(offset..offset + count).unwrap_or_default();
            self.data(stream, u64::try_from(offset).unwrap_or(u64::MAX), chunk)?;
            credit -= u64::try_from(count).unwrap_or(0);
            offset += count;
        }
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        self.control(
            STREAM_END,
            &json!({"request_id": request, "stream_id": stream, "bytes": length, "sha256": digest}),
        )?;
        self.inventory.push(json!({
            "artifact": {"id": output.id, "role": output.role, "media_type": output.media_type,
                "profile": output.profile, "bytes": length, "sha256": digest, "display_name": null},
            "kind": output.kind}));
        Ok(())
    }

    fn diagnostic(
        &mut self,
        refusal: &Refusal,
        subject: &str,
        related: Option<&str>,
        severity: &str,
    ) {
        let limit = usize::try_from(self.limit("diagnostics")).unwrap_or(0);
        if self.diagnostics.len() >= limit {
            return;
        }
        let message = refusal.text(subject);
        self.diagnostics.push(json!({
            "code": format!("site-images/{}", refusal.code), "severity": severity,
            "message": message, "phase": "operation",
            "related_ids": related.map_or_else(Vec::new, |id| vec![id.to_owned()]),
            "spans": [], "units": []}));
    }

    fn complete(&mut self, disposition: &str) -> Result<(), String> {
        let request = self.request.clone();
        let entries = if disposition == "completed" {
            std::mem::take(&mut self.inventory)
        } else {
            Vec::new()
        };
        let diagnostics = std::mem::take(&mut self.diagnostics);
        self.control(
            COMPLETE,
            &json!({"request_id": request, "disposition": disposition,
                "outputs": inventory(&request, &entries), "reports": [], "diagnostics": diagnostics}),
        )
    }
}

fn inventory(request: &str, entries: &[Value]) -> Value {
    json!({"format": "regen.outputs/1", "request_id": request, "entries": entries,
        "inverse_mode": "primary_output_only", "disclosure_state": "unknown",
        "disclosures": [], "source_carrying_codec": false})
}

/// Serve one invocation on `input` and `output`. `descriptor` is the exact
/// descriptor the host registered; `workers` is the number of variants of one
/// original made at the same time.
///
/// # Errors
/// A message for the helper's standard error when the host's frames break
/// the protocol; the process then exits with a nonzero status.
pub fn serve(
    descriptor: &[u8],
    workers: usize,
    input: impl Read + Send + 'static,
    output: impl Write,
) -> Result<(), String> {
    let frames = reader(input, FIRST_CONTROL_BYTES);
    let mut session = Session {
        out: output,
        frames,
        request: String::new(),
        limits: Map::new(),
        next_output: 1,
        inventory: Vec::new(),
        diagnostics: Vec::new(),
    };
    // Negotiation: the elementwise minimum of the host's and the descriptor's limits.
    let hello = session.next()?;
    if hello.kind != HELLO {
        return Err(format!("expected HELLO, got frame kind {}", hello.kind));
    }
    let hello = parse(&hello.metadata)?;
    let own: Value = serde_json::from_slice(descriptor)
        .map_err(|error| format!("descriptor is not JSON: {error}"))?;
    let own_limits = own
        .pointer("/operations/0/limits")
        .and_then(Value::as_object)
        .ok_or("descriptor has no operation limits")?;
    let mut limits = Map::new();
    for (key, value) in hello
        .get("limits")
        .and_then(Value::as_object)
        .ok_or("HELLO has no limits")?
    {
        let host = value.as_u64().ok_or("HELLO limit is not an integer")?;
        let mine = own_limits.get(key).and_then(Value::as_u64).unwrap_or(host);
        limits.insert(key.clone(), host.min(mine).into());
    }
    session.limits.clone_from(&limits);
    session.control(
        HELLO_ACK,
        &json!({"protocol_major": 1, "minor": 0, "features": ["raw-data/1", "duplex-credit/1"],
            "limits": limits, "nonce": text(&hello, "nonce")?,
            "descriptor_sha256": hex(&Sha256::digest(descriptor))}),
    )?;
    let invoke = session.next()?;
    if invoke.kind != INVOKE {
        return Err(format!("expected INVOKE, got frame kind {}", invoke.kind));
    }
    let invoke = parse(&invoke.metadata)?;
    let invocation = invoke.get("invocation").ok_or("INVOKE has no invocation")?;
    let contract = crate::descriptor::COMMON_CONTRACT_MAJOR;
    if number(&own, "contract_major")? != contract
        || number(invocation, "contract_major")? != contract
        || invocation.get("limits").and_then(Value::as_object) != Some(&session.limits)
    {
        return Err(format!(
            "expected common:{contract} INVOKE with the acknowledged limits"
        ));
    }
    text(invocation, "request_id")?.clone_into(&mut session.request);
    let roles: Vec<&str> = invocation
        .get("expected_outputs")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |outputs| {
            outputs
                .iter()
                .filter_map(|e| e.get("role")?.as_str())
                .collect()
        });
    if !roles.contains(&"record") || !roles.contains(&"variant") {
        let request = session.request.clone();
        session.control(
            REJECT,
            &json!({"request_id": request, "disposition": "unsupported", "diagnostics": [{
                "code": "site-images/outputs", "severity": "error", "phase": "admission",
                "message": "the invocation must expect the output roles \"variant\" and \"record\"",
                "related_ids": [], "spans": [], "units": []}]}),
        )?;
        return Ok(());
    }
    let plan = plan(invocation)?;
    let budget = session.limit("memory_bytes").saturating_sub(RESERVE_BYTES);
    if plan.held > budget {
        let refusal = Refusal::limit(
            "batch_memory",
            plan.held,
            budget,
            "the recipe and output declarations do not fit in the helper's memory",
            "split the recipe into smaller invocations or give the helper more memory",
        );
        session.diagnostic(&refusal, "batch", None, "error");
        session.control(REJECT, &json!({"request_id":session.request, "disposition":"limit_exceeded","diagnostics":session.diagnostics}))?;
        return Ok(());
    }
    let request = session.request.clone();
    session.control(READY, &json!({"request_id": request}))?;
    let descriptor_sha256 = hex(&Sha256::digest(descriptor));
    match run(&mut session, workers, &descriptor_sha256, plan, budget) {
        Ok(()) | Err(Stop::Cancelled) => Ok(()),
        Err(Stop::Failed(message)) => Err(message),
    }
}

/// Classes of host streams by artifact.
struct Plan<'a> {
    originals: Vec<&'a str>,
    recipe: &'a str,
    resources: Vec<(&'a str, bool)>,
    inputs: Inputs<'a>,
    held: u64,
}

fn plan(invocation: &Value) -> Result<Plan<'_>, String> {
    let mut inputs = Inputs::default();
    let config = invocation
        .pointer("/operation/config/artifact")
        .ok_or("missing configuration artifact")?;
    let recipe = inputs.add(config)?;
    let mut held = number(config, "bytes")?;
    let mut resources = Vec::new();
    for resource in invocation
        .pointer("/resources/resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let artifact = resource
            .get("artifact")
            .ok_or("resource without artifact")?;
        let id = inputs.add(artifact)?;
        let declaration = text(artifact, "role")? == "output-declaration";
        if declaration {
            held = held.saturating_add(number(artifact, "bytes")?);
        }
        resources.push((id, declaration));
    }
    let originals = invocation
        .get("inputs")
        .and_then(Value::as_array)
        .ok_or("missing inputs")?
        .iter()
        .map(|artifact| inputs.add(artifact))
        .collect::<Result<_, _>>()?;
    Ok(Plan {
        originals,
        recipe,
        resources,
        inputs,
        held,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "one pass over the invocation's phases reads best in order"
)]
fn run<W: Write>(
    session: &mut Session<W>,
    workers: usize,
    descriptor_sha256: &str,
    plan: Plan<'_>,
    budget: u64,
) -> Result<(), Stop> {
    let mut inputs = plan.inputs;
    let recipe = match Recipe::from_json(&session.receive(&mut inputs, plan.recipe, true)?) {
        Ok(recipe) if recipe.originals.len() == plan.originals.len() => recipe,
        Ok(recipe) => {
            let refusal = Refusal::recipe(format!(
                "the recipe lists {} originals and the host supplied {}",
                recipe.originals.len(),
                plan.originals.len()
            ));
            session.diagnostic(&refusal, "recipe", None, "error");
            session.complete("invalid_input")?;
            return Ok(());
        }
        Err(refusal) => {
            session.diagnostic(&refusal, "recipe", None, "error");
            session.complete("invalid_input")?;
            return Ok(());
        }
    };
    // The declarations, by identifier.
    let mut outputs: BTreeMap<String, Output> = BTreeMap::new();
    for (id, declaration) in plan.resources {
        let bytes = session.receive(&mut inputs, id, declaration)?;
        if declaration {
            let output = Output::parse(&bytes)?;
            outputs.insert(output.id.clone(), output);
        }
    }
    let mut engine = Engine::new(recipe.spec.clone());
    engine.workers = workers.max(1);
    let mut entries = Vec::with_capacity(recipe.originals.len());
    let budget = budget.saturating_sub(plan.held);
    for (index, (name, artifact)) in recipe.originals.iter().zip(plan.originals).enumerate() {
        let incoming = inputs.artifacts.get(artifact).ok_or("unknown original")?;
        let (bytes, sha256) = (incoming.bytes, incoming.digest);
        let key = record::key(sha256, &recipe.spec, descriptor_sha256);
        let admission = if bytes > engine.limits.original_bytes {
            Err(Refusal::limit(
                "original_bytes",
                bytes,
                engine.limits.original_bytes,
                "the original file is larger than the helper reads",
                "reduce the original's file size or split it out of the recipe",
            ))
        } else {
            admit(bytes, budget)
        };
        let data = session.receive(&mut inputs, artifact, admission.is_ok())?;
        while let Ok(frame) = session.frames.try_recv() {
            session.side_frame(&mut inputs, &frame?)?;
        }
        let slot_id = |width: u32| {
            let slot = recipe
                .spec
                .widths
                .iter()
                .copied()
                .find(|w| *w >= width)
                .unwrap_or(width);
            record::variant_output_id(index, slot)
        };
        let outcome = admission.and_then(|()| {
            engine.make_declared(&data, budget, &|width| {
                let id = slot_id(width);
                outputs.get(&id).map(|o| o.maximum_bytes).ok_or_else(|| Refusal::input(
                    "undeclared_output", format!("the host declared no output {id}"), "declare one output per original and recipe width, named variant/<index>/<width>",
                ))
            })
        });
        drop(data);
        let outcome = match outcome {
            Ok(made) => {
                let mut variants = Vec::with_capacity(made.variants.len());
                for variant in made.variants {
                    let id = slot_id(variant.width);
                    let output = outputs.get(&id).ok_or("missing declared variant output")?;
                    session.emit(&mut inputs, output, &variant.data, &variant.sha256)?;
                    variants.push(VariantEntry {
                        name: recipe.variant_name(name, variant.width),
                        artifact: id,
                        width: variant.width,
                        height: variant.height,
                        media_type: variant.media_type,
                        bytes: u64::try_from(variant.data.len()).unwrap_or(u64::MAX),
                        sha256: variant.sha256,
                    });
                }
                Ok((made.width, made.height, variants))
            }
            Err(refusal) => {
                if recipe.on_failure == OnFailure::FailBatch {
                    session.diagnostic(&refusal, name, Some(artifact), "error");
                    session.complete(refusal.kind.disposition())?;
                    return Ok(());
                }
                session.diagnostic(&refusal, name, Some(artifact), "warning");
                Err(refusal)
            }
        };
        entries.push(OriginalEntry {
            name: name.clone(),
            sha256: sha256.to_owned(),
            bytes,
            key,
            outcome,
        });
    }
    let output = outputs
        .get(record::RECORD_OUTPUT_ID)
        .ok_or("the host declared no output named record")?;
    let record = match record::record(&recipe, descriptor_sha256, &entries, output.maximum_bytes) {
        Ok(bytes) => bytes,
        Err(refusal) => {
            session.diagnostic(&refusal, "record", None, "error");
            session.complete(refusal.kind.disposition())?;
            return Ok(());
        }
    };
    session.emit(&mut inputs, output, &record, &hex(&Sha256::digest(&record)))?;
    session.complete("completed")?;
    Ok(())
}

#[test]
fn invoke_cannot_restore_an_unnegotiated_limit() -> Result<(), Box<dyn std::error::Error>> {
    let descriptor = crate::descriptor::descriptor(&"a".repeat(64));
    let limits = json!({"memory_bytes": 1_u64 << 31, "open_streams": 2});
    let mut input = Vec::new();
    for (kind, value) in [
        (HELLO, json!({"nonce": "batch", "limits": limits})),
        (
            INVOKE,
            json!({"invocation": {"contract_major": 1, "limits": limits}}),
        ),
    ] {
        let metadata = serde_json::to_vec(&value)?;
        input.push(kind);
        input.extend(u32::try_from(metadata.len())?.to_be_bytes());
        input.extend(0_u64.to_be_bytes());
        input.extend(metadata);
    }
    let mut output = Vec::new();
    let Err(message) = serve(&descriptor, 1, std::io::Cursor::new(input), &mut output) else {
        return Err("accepted an invocation above the descriptor's memory limit".into());
    };
    assert!(message.contains("acknowledged limits"));
    let (prefix, metadata) = output.split_at_checked(13).ok_or("missing HELLO_ACK")?;
    assert_eq!(prefix.first(), Some(&HELLO_ACK));
    let ack: Value = serde_json::from_slice(metadata)?;
    assert_eq!(
        ack.get("limits"),
        Some(&json!({"memory_bytes": 1_u64 << 30, "open_streams": 2}))
    );
    Ok(())
}
