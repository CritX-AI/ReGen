// SPDX-License-Identifier: Apache-2.0
use regen_core::contracts::{Disposition, Limits};

#[test]
fn explicit_native_manual_capacity_admits_complete_reports_with_finite_bounds() {
    let mut selected = Limits::native_documentation();
    selected.validate().unwrap();
    // Callers may select intermediate capacities rather than only named presets.
    selected.memory_bytes = 536_870_912;
    selected.report_bytes = 33_554_432;
    selected.validate().unwrap();
    let fields: [fn(&mut Limits) -> &mut u64; 2] = [
        |limits| &mut limits.memory_bytes,
        |limits| &mut limits.report_bytes,
    ];
    for field in fields {
        let mut over = Limits::native_documentation();
        *field(&mut over) += 1;
        assert_eq!(
            over.validate().unwrap_err().disposition,
            Disposition::LimitExceeded
        );
        let mut zero = Limits::native_documentation();
        *field(&mut zero) = 0;
        assert_eq!(
            zero.validate().unwrap_err().disposition,
            Disposition::LimitExceeded
        );
    }
}
