//! Native-selected model capacity. Candidate metadata never chooses this policy.
//! Model policies stay narrower than the general native Limits ceiling. ABI
//! linear capacity is distinct from accounted call allocations and native RSS.
use regen_core::{BindingStorage, Error, Result, contracts::Limits};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CapacityProfile {
    #[default]
    #[serde(rename = "regen.model-capacity.bounded/1")]
    BoundedV1,
    #[serde(rename = "regen.model-capacity.large/1")]
    LargeV1,
}
impl CapacityProfile {
    pub const fn id(self) -> &'static str {
        match self {
            Self::BoundedV1 => "regen.model-capacity.bounded/1",
            Self::LargeV1 => "regen.model-capacity.large/1",
        }
    }
    pub fn from_id(id: &str) -> Result<Self> {
        match id {
            "regen.model-capacity.bounded/1" => Ok(Self::BoundedV1),
            "regen.model-capacity.large/1" => Ok(Self::LargeV1),
            _ => Err(Error::invalid(
                "model_capacity",
                "unknown explicitly selected model capacity",
            )),
        }
    }
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::BoundedV1 => include_bytes!("capacity/bounded-v1.json"),
            Self::LargeV1 => include_bytes!("capacity/large-v1.json"),
        }
    }
    pub fn binding(self) -> Result<BindingStorage> {
        BindingStorage::new(self.id(), "1.0.0", regen_core::sha256(self.bytes()))
    }
    pub const fn bundle_bytes(self) -> usize {
        match self {
            Self::BoundedV1 => 8 * 1024 * 1024,
            Self::LargeV1 => 256 * 1024 * 1024,
        }
    }
    pub const fn resource_bytes(self) -> usize {
        match self {
            Self::BoundedV1 => 8 * 1024 * 1024,
            Self::LargeV1 => 128 * 1024 * 1024,
        }
    }
    pub const fn command_bytes(self) -> usize {
        match self {
            Self::BoundedV1 => 1024 * 1024,
            Self::LargeV1 => 72 * 1024 * 1024,
        }
    }
    pub const fn shared_payload_bytes(self) -> usize {
        match self {
            Self::BoundedV1 => 64 * 1024 * 1024,
            Self::LargeV1 => 256 * 1024 * 1024,
        }
    }
    pub const fn observations_bytes(self) -> usize {
        self.shared_payload_bytes()
    }
    /// Outer working/linear ceiling, not a common Limits value or a measured RSS.
    pub const fn memory_bytes(self) -> u64 {
        match self {
            Self::BoundedV1 => 64 * 1024 * 1024,
            Self::LargeV1 => 1024 * 1024 * 1024,
        }
    }
    pub const fn linear_pages(self) -> u32 {
        (self.memory_bytes() / 65536) as u32
    }
    pub const fn owned_bytes(self) -> usize {
        match self {
            Self::BoundedV1 => 24 * 1024 * 1024,
            Self::LargeV1 => 640 * 1024 * 1024,
        }
    }
    pub const fn deadline_ms(self) -> u64 {
        match self {
            Self::BoundedV1 => 5000,
            Self::LargeV1 => 60000,
        }
    }
    /// Domain payload capacity increases; metadata/report stay separately1MiB.
    /// Accounted model-call memory stays at256MiB even when native manuals select more.
    pub fn limits(self) -> Limits {
        let mut limits = Limits::bounded();
        if self == Self::LargeV1 {
            limits.stream_bytes = self.resource_bytes() as u64;
            limits.input_resource_bytes = self.bundle_bytes() as u64;
            limits.output_bytes = self.bundle_bytes() as u64;
            limits.report_bytes = 1024 * 1024;
            limits.wall_ms = self.deadline_ms();
            limits.cpu_ms = self.deadline_ms();
        }
        limits
    }
    pub fn validate_limits(self, limits: &Limits) -> Result<()> {
        limits.validate()?;
        let selected = self.limits();
        if limits.memory_bytes > selected.memory_bytes
            || limits.report_bytes > selected.report_bytes
        {
            return Err(Error::limit("selected model capacity profile"));
        }
        if self == Self::LargeV1
            && (limits.control_bytes > 1024 * 1024
                || limits.report_bytes > 1024 * 1024
                || limits.input_resource_bytes > self.bundle_bytes() as u64
                || limits.output_bytes > self.bundle_bytes() as u64
                || limits.stream_bytes > self.resource_bytes() as u64)
        {
            return Err(Error::limit("selected model capacity profile"));
        }
        Ok(())
    }
}
/// Compile-time selection for a module's fixed ABI allocator/admission policy.
/// The embedding host independently selects and verifies the same profile.
#[cfg(feature = "model-capacity-large")]
pub const COMPILED: CapacityProfile = CapacityProfile::LargeV1;
#[cfg(not(feature = "model-capacity-large"))]
pub const COMPILED: CapacityProfile = CapacityProfile::BoundedV1;

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "J-TEST: fixture setup must succeed before checking the projection"
)]
mod tests {
    use super::*;
    #[test]
    fn explicit_capacity_preserves_common_limits_and_exact_resource_binding() {
        for capacity in [CapacityProfile::BoundedV1, CapacityProfile::LargeV1] {
            let resource: serde_json::Value =
                serde_json::from_slice(capacity.bytes()).expect("owning profile JSON");
            assert_eq!(resource["id"], capacity.id());
            for (field, value) in [
                ("bundle_bytes", capacity.bundle_bytes() as u64),
                ("resource_bytes", capacity.resource_bytes() as u64),
                ("command_bytes", capacity.command_bytes() as u64),
                (
                    "shared_payload_bytes",
                    capacity.shared_payload_bytes() as u64,
                ),
                ("observations_bytes", capacity.observations_bytes() as u64),
                ("host_working_memory_ceiling_bytes", capacity.memory_bytes()),
                ("wasm_maximum_pages", capacity.linear_pages() as u64),
                ("abi_owned_bytes", capacity.owned_bytes() as u64),
                ("deadline_ms", capacity.deadline_ms()),
            ] {
                assert_eq!(resource[field], value);
            }
            assert_eq!(
                capacity.binding().expect("binding").digest(),
                regen_core::sha256(capacity.bytes())
            );
            capacity.limits().validate().expect("frozen common Limits");
            capacity
                .validate_limits(&capacity.limits())
                .expect("selected call limits");
        }
        let mut call = CapacityProfile::LargeV1.limits();
        call.control_bytes += 1;
        assert!(CapacityProfile::LargeV1.validate_limits(&call).is_err());
        call = CapacityProfile::LargeV1.limits();
        call.report_bytes += 1;
        assert!(CapacityProfile::LargeV1.validate_limits(&call).is_err());
        assert!(CapacityProfile::from_id("large-candidate-chosen").is_err());
    }
    #[test]
    fn native_documentation_capacity_cannot_expand_model_call_profiles() {
        for capacity in [CapacityProfile::BoundedV1, CapacityProfile::LargeV1] {
            let mut call = capacity.limits();
            call.memory_bytes = Limits::native_documentation().memory_bytes;
            call.validate().expect("admitted explicit native capacity");
            assert!(
                capacity.validate_limits(&call).is_err(),
                "model accounted memory remains profile-bound"
            );
            call = capacity.limits();
            call.report_bytes += 1;
            call.validate().expect("within native report ceiling");
            assert!(
                capacity.validate_limits(&call).is_err(),
                "model report capacity remains profile-bound"
            );
        }
    }
}
