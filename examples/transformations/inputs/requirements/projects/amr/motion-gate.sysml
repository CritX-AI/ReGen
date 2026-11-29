package <'AMR-SRS'> 'Software requirements' {
    requirement <'AMR-R01'> {
        doc /* Motion shall be inhibited on boot until manually acknowledged at standstill. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R02'> {
        doc /* Requested and measured speeds shall be within 0 to 1000 mm/s; payload shall be within 0 to 150 kg. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R03'> {
        doc /* Motion shall require conservative clearance for the greater of measured and requested speeds. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R04'> {
        doc /* Scanner age above 100 ms or cycle completion above 20 ms shall inhibit motion. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R05'> {
        doc /* Any protective or invalid-input condition shall latch a stop until manual safe reset. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R06'> {
        doc /* Missing release approval, incompatible configuration or overdue maintenance shall inhibit motion and reset. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R07'> {
        doc /* Retirement shall prevent motion and reset for the lifetime of the gate instance. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R08'> {
        doc /* The clearance function shall reject all input outside its declared domain. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
    requirement <'AMR-R09'> {
        doc /* Published illustrative process metrics shall be reproducible from the supplied synthetic event ledger. */
        attribute 'scope' = "host-reference-model";
        attribute 'status' = "implemented; target evidence pending";
    }
}
package <'AMR-EVD'> 'Recorded runs';
package <'AMR-VER'> 'Verification cases' {
    verification <'test_boot_inhibits_motion'> {
        objective {
            verify 'AMR-SRS'::'AMR-R01';
        }
    }
    verification <'test_manual_reset_at_standstill'> {
        objective {
            verify 'AMR-SRS'::'AMR-R01';
        }
    }
    verification <'test_speed_and_payload_boundary'> {
        objective {
            verify 'AMR-SRS'::'AMR-R02';
        }
    }
    verification <'test_calculated_distance'> {
        objective {
            verify 'AMR-SRS'::'AMR-R03';
        }
    }
    verification <'test_distance_boundary'> {
        objective {
            verify 'AMR-SRS'::'AMR-R03';
        }
    }
    verification <'test_actual_speed_dominates_command'> {
        objective {
            verify 'AMR-SRS'::'AMR-R03';
        }
    }
    verification <'test_monotonic_clearance'> {
        objective {
            verify 'AMR-SRS'::'AMR-R03';
        }
    }
    verification <'test_stale_scanner_boundary'> {
        objective {
            verify 'AMR-SRS'::'AMR-R04';
        }
    }
    verification <'test_deadline_miss'> {
        objective {
            verify 'AMR-SRS'::'AMR-R04';
        }
    }
    verification <'test_no_automatic_restart'> {
        objective {
            verify 'AMR-SRS'::'AMR-R05';
        }
    }
    verification <'test_malformed_fail_closed'> {
        objective {
            verify 'AMR-SRS'::'AMR-R05';
        }
    }
    verification <'test_environment_interlocks'> {
        objective {
            verify 'AMR-SRS'::'AMR-R05';
        }
    }
    verification <'test_release_compatibility_and_maintenance'> {
        objective {
            verify 'AMR-SRS'::'AMR-R06';
        }
    }
    verification <'test_retirement_irreversible'> {
        objective {
            verify 'AMR-SRS'::'AMR-R07';
        }
    }
    verification <'test_out_of_domain_formula_rejected'> {
        objective {
            verify 'AMR-SRS'::'AMR-R08';
        }
    }
    verification <'test_public_metrics_reproducible'> {
        objective {
            verify 'AMR-SRS'::'AMR-R09';
        }
    }
    verification <'test_public_metrics_missing_exposure_unknown'> {
        objective {
            verify 'AMR-SRS'::'AMR-R09';
        }
    }
    verification <'test_public_metrics_reject_unimplemented_correction'> {
        objective {
            verify 'AMR-SRS'::'AMR-R09';
        }
    }
}
