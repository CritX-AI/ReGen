package <'SETA-SRS'> 'Software requirements' {
    requirement <'SETA-R01'> {
        doc /* Processing shall remain disabled until a manual reset with an empty queue. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R02'> {
        doc /* Requested and measured rates shall be within 0 to 1000 items per second. A batch shall contain at most 150 items. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R03'> {
        doc /* Processing shall reserve capacity for the greater of the measured and requested rates. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R04'> {
        doc /* An input age above 100 ms or a cycle time above 20 ms shall suspend processing. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R05'> {
        doc /* Invalid input shall suspend processing until a manual reset. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R06'> {
        doc /* Missing release approval, incompatible configuration or overdue maintenance shall inhibit processing and reset. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R07'> {
        doc /* Retirement shall prevent processing and reset for the lifetime of the gate instance. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R08'> {
        doc /* The capacity function shall reject all input outside its declared domain. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'SETA-R09'> {
        doc /* Published illustrative process metrics shall be reproducible from the supplied synthetic event ledger. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
}
package <'SETA-EVD'> 'Recorded runs';
package <'SETA-VER'> 'Verification cases' {
    verification <'test_boot_inhibits_processing'> {
        objective {
            verify 'SETA-SRS'::'SETA-R01';
        }
    }
    verification <'test_manual_reset_empty_queue'> {
        objective {
            verify 'SETA-SRS'::'SETA-R01';
        }
    }
    verification <'test_rate_and_batch_boundary'> {
        objective {
            verify 'SETA-SRS'::'SETA-R02';
        }
    }
    verification <'test_calculated_capacity'> {
        objective {
            verify 'SETA-SRS'::'SETA-R03';
        }
    }
    verification <'test_capacity_boundary'> {
        objective {
            verify 'SETA-SRS'::'SETA-R03';
        }
    }
    verification <'test_measured_rate_dominates_request'> {
        objective {
            verify 'SETA-SRS'::'SETA-R03';
        }
    }
    verification <'test_monotonic_capacity'> {
        objective {
            verify 'SETA-SRS'::'SETA-R03';
        }
    }
    verification <'test_stale_input_boundary'> {
        objective {
            verify 'SETA-SRS'::'SETA-R04';
        }
    }
    verification <'test_deadline_miss'> {
        objective {
            verify 'SETA-SRS'::'SETA-R04';
        }
    }
    verification <'test_no_automatic_restart'> {
        objective {
            verify 'SETA-SRS'::'SETA-R05';
        }
    }
    verification <'test_malformed_fail_closed'> {
        objective {
            verify 'SETA-SRS'::'SETA-R05';
        }
    }
    verification <'test_environment_interlocks'> {
        objective {
            verify 'SETA-SRS'::'SETA-R05';
        }
    }
    verification <'test_release_compatibility_and_maintenance'> {
        objective {
            verify 'SETA-SRS'::'SETA-R06';
        }
    }
    verification <'test_retirement_irreversible'> {
        objective {
            verify 'SETA-SRS'::'SETA-R07';
        }
    }
    verification <'test_out_of_domain_formula_rejected'> {
        objective {
            verify 'SETA-SRS'::'SETA-R08';
        }
    }
    verification <'test_public_metrics_reproducible'> {
        objective {
            verify 'SETA-SRS'::'SETA-R09';
        }
    }
    verification <'test_public_metrics_missing_exposure_unknown'> {
        objective {
            verify 'SETA-SRS'::'SETA-R09';
        }
    }
    verification <'test_public_metrics_reject_unimplemented_correction'> {
        objective {
            verify 'SETA-SRS'::'SETA-R09';
        }
    }
}
