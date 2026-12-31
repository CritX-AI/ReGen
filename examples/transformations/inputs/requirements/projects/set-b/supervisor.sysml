package <'SETB-SRS'> 'Software requirements' {
    requirement <'SETB-SW-001'> {
        doc /* Accept healthy authenticated primary and fallback packets from the approved schema and boot epochs. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-002'> {
        doc /* Accept age 30 ms and reject age 31 ms without advancing replay state. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-003'> {
        doc /* Reject duplicate, backward and forward sequence jumps above 16 while accepting a forward jump of 16. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-004'> {
        doc /* Reject failed authentication, unhealthy paths, unexpected schemas and unapproved epochs without initializing replay state. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-005'> {
        doc /* Handle bounded modular time and sequence wrap and reject future capture time. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-006'> {
        doc /* Latch fallback mode on a primary contract failure and latch emergency request on subsequent fallback failure. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-007'> {
        doc /* Latch primary-channel fallback mode on fallback loss; request emergency only if the selected survivor, both paths or supervisor state are unavailable. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
    requirement <'SETB-SW-008'> {
        doc /* Reject unauthenticated fresh-sequence input without advancing primary replay state across 1024 independent histories. */
        attribute 'scope' = "host-component";
        attribute 'status' = "implemented";
    }
}
package <'SETB-SUP'> 'Supplier contracts';
package <'SETB-EVD'> 'Recorded runs';
package <'SETB-VER'> 'Verification cases' {
    verification <'nominal'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-001';
        }
    }
    verification <'freshness_boundary'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-002';
        }
    }
    verification <'replay_and_sequence_window'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-003';
        }
    }
    verification <'contract_rejection'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-004';
        }
    }
    verification <'modular_counters'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-005';
        }
    }
    verification <'failover_and_latch'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-006';
        }
    }
    verification <'fallback_loss_with_good_primary'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-007';
        }
    }
    verification <'repeated_fault_injection'> {
        objective {
            verify 'SETB-SRS'::'SETB-SW-008';
        }
    }
}
