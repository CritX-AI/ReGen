package Demo {
    requirement def <D> Spec;
    part def <PD> Hardware;
    verification def <VD> Check;
    requirement <R> Use {
        doc /* Test. */
        attribute a = 9;
        attribute b = 0.125;
        attribute c = false;
        attribute d = "text";
    }
    requirement <R2> Derived { doc /* */ }
    part <P> Pump { satisfy R; }
    verification <V> Test { objective { verify R; } }
    dependency V to R;
}
private import RequirementDerivation::*;
#derivation connection {
    end #original ::> Demo::R;
    end #derive ::> Demo::R2;
}
private import ModelingMetadata::*;
#refinement dependency Demo::R2 to Demo::R;
