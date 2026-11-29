// SPDX-License-Identifier: Apache-2.0
use regen_core::contracts::*;
pub fn policy() -> EquivalencePolicy<'static> {
    EquivalencePolicy {
        id: &Binding {
            id: &Id("format-regression-exact-values"),
            version: &Version("1.0.0"),
            sha256: &Digest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        },
        object_order: EquivalencePolicyObjectOrder::Insignificant,
        number: EquivalencePolicyNumber::ExactValue,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::KindEqual,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
