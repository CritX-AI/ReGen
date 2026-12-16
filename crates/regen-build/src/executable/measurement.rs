// SPDX-License-Identifier: Apache-2.0
//! Host-native measurements, not protocol messages or qualification claims.
use regen_core::contracts::Limits;
use serde::Serialize;

/// Closed host-only companion; the existing ProcessObservation wire shape is unchanged.
pub const TRANSPORT_OBSERVATION_SCHEMA_BYTES: &[u8] =
    include_bytes!("transport-observation.schema.json");
pub(crate) const TRANSPORT_OBSERVATION_V2_SCHEMA_BYTES: &[u8] =
    include_bytes!("transport-observation-v2.schema.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameRejectionStage {
    BeforeMetadataResize,
    BeforeDataPayload,
    ControlMetadataDispatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameRejectionCheck {
    KindOrTerminal,
    DataShape,
    DataFrameLength,
    ControlPayload,
    MetadataBound,
    FrameCount,
    ControlMetadata,
    DataAdmission,
}

/// One fixed-size rejection slot. Capacities measure the actual retained decoder
/// Vec, not allocator overhead, RSS, or the child's configured memory ceiling.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct FrameRejection {
    pub stage: FrameRejectionStage,
    pub check: FrameRejectionCheck,
    pub error_code: &'static str,
    pub kind: u8,
    pub metadata_length: u64,
    pub payload_length: u64,
    pub metadata_capacity_before: u64,
    pub metadata_capacity_at_rejection: u64,
    pub metadata_bytes_consumed: u64,
    pub payload_bytes_consumed: u64,
    pub stream_id: Option<u64>,
    pub offset: Option<u64>,
    pub expected_offset: Option<u64>,
    pub available_credit: Option<u64>,
    pub stream_ended: Option<bool>,
    pub checked_end: Option<u64>,
    pub declaration_maximum_bytes: Option<u64>,
    pub output_bytes_at_rejection: u64,
    pub report_bytes_at_rejection: u64,
    pub frames_at_rejection: u64,
}

/// Produced only after an actual launched transport attempt. Prelaunch failures
/// leave this absent. Nullable invocation identity means INVOKE was not fully
/// written; nullable DATA facts were not observed, never measured zero.
#[derive(Debug, Serialize)]
pub struct TransportObservation {
    pub format: &'static str,
    /// Present only for a contract-bounded request ID. An invalid direct caller
    /// cannot cause an unbounded diagnostic copy before invocation admission.
    pub request_id: Option<String>,
    pub registered_manifest_sha256: String,
    pub descriptor_sha256: String,
    pub opened_executable_sha256: String,
    pub invocation_sha256: Option<String>,
    pub effective_limits: Limits,
    pub rejection: Option<FrameRejection>,
}
