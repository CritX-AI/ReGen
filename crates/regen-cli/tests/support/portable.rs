// SPDX-License-Identifier: Apache-2.0
use std::path::Path;

/// Spell a relative path from a fixture tree as an inventory name.
pub fn relative_name(path: &Path) -> String {
    let mut name = String::new();
    for part in path {
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(part.to_str().unwrap());
    }
    name
}
