package <'REQ-SRS'> 'Software requirements' {
    requirement <'REQ-R01'> {
        doc /* Reject repeated or backward acquisition sequences despite a valid packet CRC. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R02'> {
        doc /* Accept only present, CRC-valid, qualified samples with age at most 100 ms and forward sequence progress. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R03'> {
        doc /* Require three consecutive accepted primary frames before returning to the primary source. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R04'> {
        doc /* Request safe mode at 500 ms continuous hold and latch the request until controlled initialization. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R05'> {
        doc /* Handle counter wrap within documented half-range timing and ordering assumptions. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R06'> {
        doc /* Reject all invalid combinations of presence, CRC and qualification flags. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R07'> {
        doc /* Prevent candidate activation until authenticity, digest, compatibility, evidence, safe-window, dual-authorization and fallback gates succeed. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R08'> {
        doc /* Retain installed version during trial; commit after three healthy windows, or request rollback on health or identity failure. */
        attribute 'scope' = "isolated host demonstrator";
        attribute 'status' = "host-tested; target qualification open";
    }
    requirement <'REQ-R09'> {
        doc /* Demonstrate that a poll before DMA completion can replay a valid old acquisition and that explicit ownership rejects that modeled schedule. */
        attribute 'scope' = "deterministic Python causal toy model, not actual flight driver";
        attribute 'status' = "host-tested; real driver diagnosis open";
    }
}
package <'REQ-EVD'> 'Recorded runs';
package <'REQ-VER'> 'Verification cases' {
    verification <'test_replay_failover_recovery'> {
        objective {
            verify 'REQ-SRS'::'REQ-R01';
            verify 'REQ-SRS'::'REQ-R03';
        }
    }
    verification <'test_boundaries_quality_order'> {
        objective {
            verify 'REQ-SRS'::'REQ-R01';
            verify 'REQ-SRS'::'REQ-R02';
        }
    }
    verification <'test_wrap_and_latched_safe'> {
        objective {
            verify 'REQ-SRS'::'REQ-R04';
            verify 'REQ-SRS'::'REQ-R05';
        }
    }
    verification <'test_exhaustive_invalid_inputs'> {
        objective {
            verify 'REQ-SRS'::'REQ-R06';
        }
    }
    verification <'test_deployment_gates'> {
        objective {
            verify 'REQ-SRS'::'REQ-R07';
            verify 'REQ-SRS'::'REQ-R08';
        }
    }
    verification <'test_failed_trial_rolls_back'> {
        objective {
            verify 'REQ-SRS'::'REQ-R08';
        }
    }
    verification <'test_descriptor_interleaving'> {
        objective {
            verify 'REQ-SRS'::'REQ-R09';
        }
    }
}
