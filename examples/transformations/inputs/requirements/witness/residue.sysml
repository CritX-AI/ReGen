package <'RES-SRS'> 'Residue' {
    private import ScalarValues::*;
    action drive;
    requirement <'RES-R01'> 'Latency' {
        doc /* The actuator shall apply the force within 150 ms. */
        attribute budget_ms : ScalarValues::Integer = 4;
    }
    requirement <'RES-R02'> {
        doc /* The sensor shall report every 5 ms. */
    }
    requirement <'RES-R03'> {
        doc /* The sensor shall report its state. */
    }
}
package <'RES-VER'> 'Verification' {
    verification <'test_latency'> {
        objective {
            verify 'RES-SRS'::'RES-R01';
        }
    }
}
private import RequirementDerivation::*;
#derivation connection {
    end #original ::> 'RES-SRS'::'RES-R03';
    end #derive ::> 'RES-SRS'::'RES-R01';
    end #derive ::> 'RES-SRS'::'RES-R02';
}
