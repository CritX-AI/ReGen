package 'VehicleModel' {
    private import ScalarValues::*;
    private import VerificationCases::*;
    doc /* A model in the spelling of other tools: most of it is carried, not read. */
    attribute def MassValue :> Real;
    part def 'Vehicle' {
        attribute mass : MassValue;
        port fuelIn;
        action drive { first start; then done; }
    }
    requirement def <'VM-1'> 'MassLimit' {
        doc /* The total mass shall not exceed the limit. */
        attribute 'limit' : MassValue = 2000.0;
        subject vehicle : Vehicle;
        require constraint { vehicle.mass <= limit }
    }
    abstract requirement def 'Group';
    private requirement <'VM-2'> 'vehicleMass' : MassLimit {
        assume constraint { vehicle.mass > 0.0 }
    }
    part 'vehicle1' : Vehicle {
        satisfy vehicleMass;
    }
    verification def <'VM-T1'> 'MassTest' {
        subject testVehicle : Vehicle;
        objective {
            verify vehicleMass;
        }
        action weigh { out measured : MassValue; }
        return verdict : VerdictKind = PassIf(weigh.measured <= 1800.0);
    }
    not satisfy vehicleMass by vehicle1;
    /* A comment that belongs to the package. */
}
