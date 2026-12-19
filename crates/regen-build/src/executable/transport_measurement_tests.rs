// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_core::{
    BindingStorage, BorrowedReader, NeverCancel, SinkError,
    contracts::{
        Bool, BoundDocument, ByteBinding, Diagnostic, Digest, EquivalencePolicy,
        EquivalencePolicyAbsence, EquivalencePolicyDatetime, EquivalencePolicyMultiplicity,
        EquivalencePolicyNan, EquivalencePolicyNegativeZero, EquivalencePolicyNumber,
        EquivalencePolicyObjectOrder, EquivalencePolicyRecordOrder, EquivalencePolicyTrivia,
        EquivalencePolicyUnicode, EvaluationPolicy, EvaluationPolicyIsolation, Id, Implementation,
        InverseMode, Invocation, InvocationContractMajor, InvocationContractMinor,
        InvocationFormat, OperationBinding, OutputDeclaration, ResourceSet, ResourceSetFormat,
        ResourceSetResolution, Version,
    },
};
use std::io::Cursor;

#[derive(Default)]
struct Sink {
    bytes: u64,
}
impl OutputSink for Sink {
    fn begin(&mut self, _: &OutputDeclaration<'_>) -> std::result::Result<StreamHandle, SinkError> {
        Ok(StreamHandle(1))
    }
    fn write(&mut self, _: StreamHandle, bytes: &[u8]) -> std::result::Result<(), SinkError> {
        self.bytes += bytes.len() as u64;
        Ok(())
    }
    fn end(&mut self, _: StreamHandle) -> std::result::Result<(), SinkError> {
        Ok(())
    }
    fn diagnostic(&mut self, _: &Diagnostic<'_>) -> std::result::Result<(), SinkError> {
        Ok(())
    }
}

// A real Session and Decoder, with a finite already-open output. No process,
// source-text assertion, allocator simulator, or invented memory measurement.
fn with_session(f: impl FnOnce(&mut Session<'_, '_>)) {
    let limits = Limits::bounded();
    let binding = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        crate::COMMON_SCHEMA_SHA256,
    )
    .unwrap();
    let config = ArtifactStorage::capture(
        "config",
        "configuration",
        "application/json",
        binding.clone(),
        b"{}",
    )
    .unwrap();
    binding.with_view(|profile| {
        config.with_view(|artifact| {
            let id = Id("decoder-test");
            let version = Version("1.0.0");
            let digest = Digest(crate::COMMON_SCHEMA_SHA256);
            let closure = ByteBinding {
                sha256: &digest,
                bytes: 0,
            };
            let implementation = Implementation {
                adapter_id: &id,
                version: &version,
                package_sha256: &digest,
                descriptor_sha256: &digest,
                runtime_closure: &closure,
            };
            let document = BoundDocument {
                artifact,
                schema: profile,
            };
            let operation = OperationBinding {
                implementation: &implementation,
                operation: &Operation::Transform,
                profile,
                config: &document,
            };
            let equivalence = EquivalencePolicy {
                id: profile,
                object_order: EquivalencePolicyObjectOrder::Significant,
                number: EquivalencePolicyNumber::ExactSpelling,
                negative_zero: EquivalencePolicyNegativeZero::Distinct,
                nan: EquivalencePolicyNan::Unsupported,
                unicode: EquivalencePolicyUnicode,
                absence: EquivalencePolicyAbsence,
                record_order: EquivalencePolicyRecordOrder,
                multiplicity: EquivalencePolicyMultiplicity,
                trivia: EquivalencePolicyTrivia::Significant,
                datetime: EquivalencePolicyDatetime::TypedComponents,
                allowed_losses: &[],
            };
            let disclosure = Bool(false);
            let policy = EvaluationPolicy {
                dimensions: &[],
                equivalence: &equivalence,
                inverse_mode: &InverseMode::PrimaryOutputOnly,
                inverse: None,
                comparator: None,
                extractor: &operation,
                expected_relation: None,
                isolation: EvaluationPolicyIsolation::TrustedInProcess,
                payload_disclosure_required: &disclosure,
            };
            let resources = ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &[],
                closure_sha256: &digest,
            };
            let invocation = Invocation {
                format: InvocationFormat,
                request_id: &id,
                contract_major: InvocationContractMajor,
                contract_minor: InvocationContractMinor,
                operation: &operation,
                inputs: &[],
                resources: &resources,
                expected_outputs: &[],
                evaluation: &policy,
                limits: &limits,
            };
            let reader = BorrowedReader::default();
            let context = InvocationContext {
                invocation: &invocation,
                reader: &reader,
                cancellation: &NeverCancel,
            };
            let schemas = Schemas::new().unwrap();
            let report_schema = crate::assurance::ReportSchema::from_parsed(
                profile, None, &resources, &reader, &limits, &schemas,
            )
            .unwrap();
            let mut sink = Sink::default();
            let mut session = Session {
                context: &context,
                sink: &mut sink,
                schemas,
                limits,
                report_schema,
                nonce: String::new(),
                descriptor: crate::COMMON_SCHEMA_SHA256,
                invocation_frame: None,
                invocation_sha256: String::new(),
                invocation_written: false,
                stage: 2,
                terminal: None,
                inputs: vec![],
                outputs: BTreeMap::new(),
                declarations: vec![
                    crate::DeclarationStorage::new(
                        "result",
                        "primary",
                        "application/octet-stream",
                        binding.clone(),
                        1024,
                    )
                    .unwrap(),
                ],
                started: BTreeSet::new(),
                queue: VecDeque::new(),
                queue_size: 0,
                frames: 0,
                output_bytes: 0,
                report_bytes: 0,
                diagnostics: 0,
                cancel: false,
                cancel_at: None,
                selected: Instant::now(),
                retained_diagnostics: vec![],
                diagnostic_storage: 0,
                streaming: true,
                payload_buffer: vec![],
                data_metadata: Vec::with_capacity(16),
            };
            session.outputs.insert(
                1,
                Output {
                    declaration: 0,
                    handle: StreamHandle(1),
                    offset: 0,
                    credit: 1024,
                    digest: Some(StreamHasher::new()),
                    sha256: None,
                    report: false,
                    report_content: vec![],
                    ended: false,
                },
            );
            f(&mut session);
        });
    });
}

fn wire(kind: u8, metadata_length: u32, payload_length: u64, body: &[u8]) -> Cursor<Vec<u8>> {
    let mut bytes = vec![kind];
    bytes.extend_from_slice(&metadata_length.to_be_bytes());
    bytes.extend_from_slice(&payload_length.to_be_bytes());
    bytes.extend_from_slice(body);
    Cursor::new(bytes)
}
fn data_wire(id: u64, offset: u64, payload: &[u8]) -> Cursor<Vec<u8>> {
    let mut body = id.to_be_bytes().to_vec();
    body.extend_from_slice(&offset.to_be_bytes());
    body.extend_from_slice(payload);
    wire(8, 16, payload.len() as u64, &body)
}
fn read_error(
    decoder: &mut Decoder,
    input: &mut Cursor<Vec<u8>>,
    session: &mut Session<'_, '_>,
) -> Error {
    let mut buffer = [0u8; 8];
    for _ in 0..32 {
        if let Err(error) = decoder.read(input, session, &mut buffer) {
            return error;
        }
    }
    panic!("expected bounded decoder rejection");
}

#[test]
fn prefix_rejection_measures_retained_capacity_without_reading_body() {
    with_session(|session| {
        for (kind, meta, payload, check, disposition) in [
            (
                2,
                u32::MAX,
                0,
                FrameRejectionCheck::MetadataBound,
                Disposition::LimitExceeded,
            ),
            (
                8,
                16,
                session.limits.frame_bytes + 1,
                FrameRejectionCheck::DataFrameLength,
                Disposition::LimitExceeded,
            ),
            (
                0,
                16,
                1,
                FrameRejectionCheck::KindOrTerminal,
                Disposition::ProtocolError,
            ),
            (
                12,
                16,
                1,
                FrameRejectionCheck::KindOrTerminal,
                Disposition::ProtocolError,
            ),
            (
                8,
                15,
                1,
                FrameRejectionCheck::DataShape,
                Disposition::ProtocolError,
            ),
            (
                8,
                16,
                0,
                FrameRejectionCheck::DataShape,
                Disposition::ProtocolError,
            ),
            (
                2,
                16,
                1,
                FrameRejectionCheck::ControlPayload,
                Disposition::ProtocolError,
            ),
        ] {
            let mut decoder = Decoder::new();
            decoder.metadata = Vec::with_capacity(73);
            let capacity = decoder.metadata.capacity() as u64;
            let mut input = wire(kind, meta, payload, b"unread-body");
            assert_eq!(
                read_error(&mut decoder, &mut input, session).disposition,
                disposition
            );
            let observed = decoder.rejection.unwrap();
            assert_eq!(observed.stage, FrameRejectionStage::BeforeMetadataResize);
            assert_eq!(observed.check, check);
            assert_eq!(
                (
                    observed.kind,
                    observed.metadata_length,
                    observed.payload_length
                ),
                (kind, meta as u64, payload)
            );
            assert_eq!(observed.metadata_capacity_before, capacity);
            assert_eq!(observed.metadata_capacity_at_rejection, capacity);
            assert_eq!(
                (
                    observed.metadata_bytes_consumed,
                    observed.payload_bytes_consumed
                ),
                (0, 0)
            );
            assert_eq!(input.position(), 13);
            assert_eq!(
                (
                    observed.stream_id,
                    observed.offset,
                    observed.available_credit
                ),
                (None, None, None)
            );
        }
    });
}

#[test]
fn memory_metadata_frame_count_and_trailing_bounds_precede_resize() {
    with_session(|session| {
        session.limits.memory_bytes = 4096;
        let mut decoder = Decoder::new();
        let mut input = wire(2, 17, 0, b"not-read");
        read_error(&mut decoder, &mut input, session);
        assert_eq!(
            decoder.rejection.unwrap().check,
            FrameRejectionCheck::MetadataBound
        );
        assert_eq!(input.position(), 13);
        session.limits.memory_bytes = Limits::bounded().memory_bytes;
        session.frames = session.limits.frames;
        let mut decoder = Decoder::new();
        let mut input = wire(2, 2, 0, b"{}");
        read_error(&mut decoder, &mut input, session);
        assert_eq!(
            decoder.rejection.unwrap().check,
            FrameRejectionCheck::FrameCount
        );
        assert_eq!(decoder.metadata.capacity(), 0);
        assert_eq!(input.position(), 13);
        session.frames = 0;
        session.terminal = Some(Disposition::Completed);
        let mut decoder = Decoder::new();
        let mut input = wire(2, u32::MAX, 0, b"not-read");
        read_error(&mut decoder, &mut input, session);
        assert_eq!(
            decoder.rejection.unwrap().check,
            FrameRejectionCheck::KindOrTerminal
        );
        assert_eq!(
            decoder.rejection.unwrap().stage,
            FrameRejectionStage::BeforeMetadataResize
        );
        assert_eq!(input.position(), 13);
    });
}

#[test]
fn data_gap_repeat_credit_unknown_stream_and_bounds_reject_before_payload() {
    with_session(|session| {
        // Each row reaches the actual Session admission branch through Decoder.
        for (expected, offset, credit, ended, stream_limit, declaration_limit, id, message) in [
            (
                0,
                1,
                8,
                false,
                1024,
                1024,
                1,
                "DATA offset/state/zero-credit violation",
            ),
            (
                2,
                0,
                8,
                false,
                1024,
                1024,
                1,
                "DATA offset/state/zero-credit violation",
            ),
            (
                0,
                0,
                0,
                false,
                1024,
                1024,
                1,
                "DATA offset/state/zero-credit violation",
            ),
            (
                0,
                0,
                8,
                true,
                1024,
                1024,
                1,
                "DATA offset/state/zero-credit violation",
            ),
            (
                u64::MAX - 1,
                u64::MAX - 1,
                8,
                false,
                1024,
                1024,
                1,
                "DATA offset overflow",
            ),
            (0, 0, 8, false, 3, 1024, 1, "output stream bytes"),
            (0, 0, 8, false, 1024, 3, 1, "output stream bytes"),
            (0, 0, 8, false, 1024, 1024, 3, "DATA without begin"),
        ] {
            let out = session.outputs.get_mut(&1).unwrap();
            out.offset = expected;
            out.credit = credit;
            out.ended = ended;
            session.limits.stream_bytes = stream_limit;
            session.declarations[0].maximum_bytes = declaration_limit;
            let mut decoder = Decoder::new();
            let mut input = data_wire(id, offset, b"data");
            let error = read_error(&mut decoder, &mut input, session);
            assert!(error.message.contains(message), "{error:?}");
            let observed = decoder.rejection.unwrap();
            assert_eq!(observed.stage, FrameRejectionStage::BeforeDataPayload);
            assert_eq!(observed.check, FrameRejectionCheck::DataAdmission);
            assert_eq!(
                (observed.stream_id, observed.offset),
                (Some(id), Some(offset))
            );
            assert_eq!(observed.expected_offset, (id == 1).then_some(expected));
            assert_eq!(observed.available_credit, (id == 1).then_some(credit));
            assert_eq!(observed.stream_ended, (id == 1).then_some(ended));
            assert_eq!(
                observed.declaration_maximum_bytes,
                (id == 1).then_some(declaration_limit)
            );
            assert_eq!(observed.checked_end, offset.checked_add(4));
            assert_eq!(
                (
                    observed.metadata_bytes_consumed,
                    observed.payload_bytes_consumed
                ),
                (16, 0)
            );
            assert_eq!(
                observed.metadata_capacity_at_rejection,
                decoder.metadata.capacity() as u64
            );
            assert_eq!(input.position(), 29);
            assert_eq!(session.outputs[&1].offset, expected);
            assert_eq!(session.outputs[&1].credit, credit);
        }
    });
}

#[test]
fn aggregate_output_report_and_spool_rejections_leave_payload_unread() {
    for report in [false, true] {
        for spool in [false, true] {
            with_session(|session| {
                session.outputs.get_mut(&1).unwrap().report = report;
                if spool {
                    session.limits.spool_bytes = 3;
                } else if report {
                    session.limits.report_bytes = 3;
                } else {
                    session.limits.output_bytes = 3;
                }
                let mut decoder = Decoder::new();
                let mut input = data_wire(1, 0, b"data");
                assert_eq!(
                    read_error(&mut decoder, &mut input, session).disposition,
                    Disposition::LimitExceeded
                );
                let observed = decoder.rejection.unwrap();
                assert_eq!(observed.stage, FrameRejectionStage::BeforeDataPayload);
                assert_eq!(observed.payload_bytes_consumed, 0);
                assert_eq!(
                    observed.output_bytes_at_rejection,
                    if report { 0 } else { 4 }
                );
                assert_eq!(
                    observed.report_bytes_at_rejection,
                    if report { 4 } else { 0 }
                );
                assert_eq!(input.position(), 29);
            });
        }
    }
}

#[test]
fn accepted_frames_keep_record_absent_and_reuse_measured_metadata_capacity() {
    with_session(|session| {
        let mut decoder = Decoder::new();
        let mut buffer = [0u8; 2];
        for (offset, payload) in [(0, b"ab"), (2, b"cd")] {
            let mut input = data_wire(1, offset, payload);
            decoder.read(&mut input, session, &mut buffer).unwrap();
            assert_eq!(input.position(), 31);
            assert!(decoder.rejection.is_none());
        }
        assert_eq!(session.outputs[&1].offset, 4);
        assert_eq!(session.outputs[&1].credit, 1020);
        let capacity = decoder.metadata.capacity() as u64;
        let mut repeat = data_wire(1, 2, b"xx");
        read_error(&mut decoder, &mut repeat, session);
        let observed = decoder.rejection.unwrap();
        assert_eq!(observed.metadata_capacity_before, capacity);
        assert_eq!(observed.metadata_capacity_at_rejection, capacity);
        assert_eq!(observed.expected_offset, Some(4));
        assert_eq!(observed.payload_bytes_consumed, 0);
        assert_eq!(repeat.position(), 29);
    });
}

#[test]
fn duplicate_control_key_records_actual_metadata_dispatch_not_prefix_rejection() {
    with_session(|session| {
        let metadata = br#"{"request_id":"decoder-test","request_id":"decoder-test"}"#;
        let mut decoder = Decoder::new();
        let mut input = wire(4, metadata.len() as u32, 0, metadata);
        let error = read_error(&mut decoder, &mut input, session);
        assert!(error.message.contains("duplicate/NUL control key"));
        let observed = decoder.rejection.unwrap();
        assert_eq!(observed.stage, FrameRejectionStage::ControlMetadataDispatch);
        assert_eq!(observed.metadata_bytes_consumed, metadata.len() as u64);
        assert_eq!(observed.payload_bytes_consumed, 0);
        assert_eq!(input.position(), 13 + metadata.len() as u64);
        assert!(observed.stream_id.is_none());
    });
}

#[test]
fn accepted_ready_keeps_record_absent_and_partial_prefix_stays_unknown() {
    with_session(|session| {
        session.stage = 1;
        let metadata = br#"{"request_id":"decoder-test"}"#;
        let mut decoder = Decoder::new();
        let mut ready = wire(4, metadata.len() as u32, 0, metadata);
        decoder.read(&mut ready, session, &mut [0u8; 8]).unwrap();
        assert_eq!(session.stage, 2);
        assert!(decoder.rejection.is_none());
        assert_eq!(ready.position(), 13 + metadata.len() as u64);

        let mut partial = Cursor::new(vec![8, 0, 0]);
        decoder.read(&mut partial, session, &mut [0u8; 8]).unwrap();
        assert!(decoder.read(&mut partial, session, &mut [0u8; 8]).is_err());
        assert!(
            decoder.rejection.is_none(),
            "incomplete prefix has no fabricated kind/length record"
        );
    });
}
