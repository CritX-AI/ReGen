// Brake-by-wire: requirements, the parts that satisfy them and the cases that verify them.
// Written by hand in a spelling the canonical writer does not use. Synthetic; no real project.
package <'BBW-SRS'> 'Brake requirements' {
    requirement def <'BBW-G01'> 'Brake command path' {
        doc /* The brake command shall reach the actuator
             * on two independent channels.
             *
             * A single fault shall not remove both. */
        attribute asil = "D";
        requirement <'BBW-R01'> 'Latency' {
            doc /* The actuator shall apply 90 % of the commanded force within 150 ms. */
            attribute status = "approved";
            attribute budget_ms : ScalarValues::Integer = 150;
            attribute margin = 0.25;
            attribute offset = -3;
            attribute safety_related = true;
        }
    }
    requirement <'BBW-R02'> {
        doc /* The pedal sensor shall report its position every 5 ms. */
    }
    package Derived {
        requirement <'BBW-R03'> 'Channel A latency';
        requirement <'BBW-R04'> 'Channel B latency';
    }
}
package <'BBW-ARCH'> Architecture {
    part def <'BBW-P01'> 'Brake controller' {
        satisfy 'BBW-SRS'::'BBW-R02';
    }
    part <'BBW-P02'> actuator;
    part pedal;
}
package <'BBW-VER'> Verification {
    verification <'test_latency_hil'> 'Latency on the HIL rig' {
        objective {
            verify 'BBW-SRS'::Derived::'BBW-R03';
            verify 'BBW-SRS'::Derived::'BBW-R04';
        }
    }
    verification def <'test_pedal_rate'> {
        objective { verify 'BBW-SRS'::'BBW-R02'; }
    }
}
satisfy 'BBW-SRS'::Derived::'BBW-R03' by 'BBW-ARCH'::'BBW-P02';
private import RequirementDerivation::*;
#derivation connection {
    end #original ::> 'BBW-SRS'::'BBW-R02';
    end #derive ::> 'BBW-SRS'::Derived::'BBW-R03';
    end #derive ::> 'BBW-SRS'::Derived::'BBW-R04';
}
private import ModelingMetadata::*;
#refinement dependency 'BBW-SRS'::Derived::'BBW-R04' to 'BBW-SRS'::'BBW-R02';
dependency 'BBW-ARCH'::pedal to 'BBW-SRS'::'BBW-G01'::'BBW-R01';
