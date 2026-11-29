package <O> Ordinary {
    private import ModelingMetadata::*;
    requirement def <D> Spec;
    requirement def <D2> Detailed :> Spec;
    part def <H> Hardware;
    requirement <R> Use : Spec {
        doc /* The first paragraph
               wraps here.

               The second paragraph. */
        doc /* Inspect the supply. */
        subject device : Hardware;
        assume constraint { true }
        require constraint { true }
        attribute temperature = -40;
        attribute fraction = 0.5;
        attribute label = "quote: \" and slash: \\";
        attribute enabled = true;
    }
    part <P> Pump : Hardware;
    part <B> Backup;
    requirement <R3> Supply;
    satisfy R3 by Pump;
    connect Pump to Backup;
    verification <V> Check { objective { verify R; } }
    #refinement dependency Check to Use;
}
