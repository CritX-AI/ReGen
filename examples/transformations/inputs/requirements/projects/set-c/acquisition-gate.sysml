package <'RT-SRS'> 'Software requirements' {
    requirement <'RT-SW-001'> {
        doc /* Reject frame age above 2000 microseconds and timestamps in the future. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-002'> {
        doc /* Accept only the current scan identifier and acquisition epoch. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-003'> {
        doc /* Reject repeated or out-of-order sequence values. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-004'> {
        doc /* Require strictly advancing capture timestamps within the acquisition. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-005'> {
        doc /* Accept exact modulo-u32 sequence wrap when time advances. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-006'> {
        doc /* Accept only 256-sample metadata with at most four saturated samples; reject inconsistent counts. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-007'> {
        doc /* Reject failed transport integrity or open interlock status. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-008'> {
        doc /* Latch all frame rejection until a separately authorized new acquisition. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-SW-009'> {
        doc /* Avoid arithmetic overflow and invalid subtraction at timestamp limits. */
        attribute 'scope' = "software";
        attribute 'status' = "proposed";
    }
    requirement <'RT-OS-001'> {
        doc /* Convert valid POSIX timespec values to integer microseconds with explicit floor semantics. */
        attribute 'scope' = "software-adapter";
        attribute 'status' = "proposed";
    }
    requirement <'RT-OS-002'> {
        doc /* Reject invalid timespec fields and null output. */
        attribute 'scope' = "software-adapter";
        attribute 'status' = "proposed";
    }
    requirement <'RT-OS-003'> {
        doc /* Reject conversion overflow without overwriting output. */
        attribute 'scope' = "software-adapter";
        attribute 'status' = "proposed";
    }
    requirement <'RT-OS-004'> {
        doc /* Read a nondecreasing host monotonic clock in the smoke test. */
        attribute 'scope' = "host-smoke-only";
        attribute 'status' = "proposed";
    }
}
package <'RT-EVD'> 'Recorded runs';
package <'RT-VER'> 'Verification cases' {
    verification <'age_boundary'> {
        objective {
            verify 'RT-SRS'::'RT-SW-001';
        }
    }
    verification <'identity_and_epoch'> {
        objective {
            verify 'RT-SRS'::'RT-SW-002';
        }
    }
    verification <'repeated_frame'> {
        objective {
            verify 'RT-SRS'::'RT-SW-003';
        }
    }
    verification <'monotonic_capture'> {
        objective {
            verify 'RT-SRS'::'RT-SW-004';
        }
    }
    verification <'sequence_wrap'> {
        objective {
            verify 'RT-SRS'::'RT-SW-005';
        }
    }
    verification <'frame_shape_and_saturation'> {
        objective {
            verify 'RT-SRS'::'RT-SW-006';
        }
    }
    verification <'transport_and_interlock'> {
        objective {
            verify 'RT-SRS'::'RT-SW-007';
        }
    }
    verification <'failure_is_latched'> {
        objective {
            verify 'RT-SRS'::'RT-SW-008';
        }
    }
    verification <'integer_extremes'> {
        objective {
            verify 'RT-SRS'::'RT-SW-009';
        }
    }
    verification <'clock_units_and_floor'> {
        objective {
            verify 'RT-SRS'::'RT-OS-001';
        }
    }
    verification <'clock_input_validation'> {
        objective {
            verify 'RT-SRS'::'RT-OS-002';
        }
    }
    verification <'clock_overflow_preserves_output'> {
        objective {
            verify 'RT-SRS'::'RT-OS-003';
        }
    }
    verification <'posix_clock_smoke'> {
        objective {
            verify 'RT-SRS'::'RT-OS-004';
        }
    }
}
