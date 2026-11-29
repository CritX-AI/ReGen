package Negative {
    requirement <R> Spec;
    part <P> Pump;
    part <A> Assembly { not satisfy R by P; }
}
