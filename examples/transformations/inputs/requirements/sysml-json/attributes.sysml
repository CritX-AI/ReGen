package <K> Values {
    private import ISQ::*;
    private import SI::*;
    enum def Mode { auto; manual; }
    part def <H> Hardware {
        attribute massActual : MassValue;
        attribute m = 5 [kg];
        attribute mode = Mode::manual;
        attribute total = 2 + 3;
        attribute limit default = 120;
        attribute count := 0;
        port signal { doc /* Not about Hardware. */ attribute frequency = 5; }
    }
    part <P> Pump : Hardware { attribute :>> massActual = 1500; }
}
