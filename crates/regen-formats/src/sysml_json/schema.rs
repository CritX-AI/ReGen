// SPDX-License-Identifier: Apache-2.0
//! Required member names and wire kinds extracted from the pinned metaclasses, not a schema validator.
use std::{collections::BTreeMap, sync::LazyLock};
type Fields = BTreeMap<&'static str, &'static str>;
pub(super) fn fields(class: &str) -> Option<&'static Fields> {
    static TYPES: LazyLock<BTreeMap<&str, Fields>> = LazyLock::new(|| {
        let mut all = BTreeMap::<_, Fields>::new();
        for line in include_str!("members.tsv").lines() {
            let mut parts = line.split('\t');
            if let (Some(classes), Some(ty), Some(keys)) =
                (parts.next(), parts.next(), parts.next())
            {
                for c in classes.split_whitespace() {
                    let fields = all.entry(c).or_default();
                    for k in keys.split_whitespace() {
                        fields.insert(k, ty);
                    }
                }
            }
        }
        all
    });
    TYPES.get(class)
}
