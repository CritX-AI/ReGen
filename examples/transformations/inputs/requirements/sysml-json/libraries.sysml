library package <L> Local {
    requirement def <D> Spec;
    requirement <R> Duty : Spec;
    part <P> Device { satisfy R; }
}
package <W> Workshop {
    library package <N> Nested {
        requirement def <E> Rule;
        requirement <S> Supply : Rule;
        dependency S to E;
    }
}
