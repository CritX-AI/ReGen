package <A> Outer {
    package <B> Inner {
        package <C> Deep {
            requirement <R> Parent { requirement Child; }
            alias Other for Parent;
            comment about Parent /* A comment, not documentation. */
            metadata def Mark;
            metadata Mark about Parent;
        }
    }
}
package <Z> Second { requirement <S> Standalone; }
