package <S> Scope {
    requirement def <D> Specification;
    requirement <R> Spec : Specification;
    part def <H> Hardware;
    verification def <C> Procedure;
    part <P> Pump;
    satisfy R by P;
    part <Q> Backup : Hardware { satisfy R; }
    verification <V> Check : Procedure { objective { verify R; } }
}
