package <'LOCK-SRS'> 'Lock requirements' {
    requirement <'LOCK-R01'> {
        doc /* The controller shall engage the lock within 200 ms of a lock command. */
        attribute 'status' = "approved";
        attribute 'scope' = "host-tested; target qualification open";
    }
    requirement <'LOCK-R02'> 'Lock state report' {
        doc /* The controller shall report the lock state once per cycle. */
        attribute 'status' = "draft";
        attribute 'priority' = 2;
    }
}
package <'LOCK-VER'> 'Lock verification' {
    verification <'test_lock_engages_within_200_ms'> {
        objective {
            verify 'LOCK-SRS'::'LOCK-R01';
            verify 'LOCK-SRS'::'LOCK-R02';
        }
    }
}
private import ModelingMetadata::*;
#refinement dependency 'LOCK-SRS'::'LOCK-R02' to 'LOCK-SRS'::'LOCK-R01';
