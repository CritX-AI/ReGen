package <'LOCK-SRS'> 'Lock requirements' {
    requirement <'REQ-LOCK-1'> {
        doc /* The controller shall engage the lock within 200 ms of a lock command. */
        attribute acceptance = "A lock command engages the lock within 200 ms.";
        attribute strength = "V2";
    }
    requirement <'REQ-LOCK-2'> {
        doc /* The controller shall report the lock state once per cycle. */
        attribute acceptance = "Each cycle produces one lock state report.";
        attribute strength = "V2";
    }
}
