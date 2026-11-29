// SPDX-License-Identifier: Apache-2.0
use regen_core::{Error, Result};
use std::collections::BTreeMap;

pub(crate) fn resolve(source: &str, target: &str) -> Result<String> {
    local_url(target)?;
    let mut parts: Vec<_> = source.split('/').collect();
    parts.pop();
    for part in target.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                if parts.pop().is_none() {
                    return Err(Error::invalid("docs_link", "link escapes source root"));
                }
            }
            value => parts.push(value),
        }
    }
    let result = parts.join("/");
    if !regen_core::portable_path(&result) {
        return Err(Error::invalid("docs_link", "nonportable source URL"));
    }
    Ok(result)
}

pub(crate) fn local_url(target: &str) -> Result<()> {
    if target.starts_with('/')
        || target.contains('\\')
        || target.contains(':')
        || target.contains('%')
        || target.contains('?')
    {
        return Err(Error::invalid(
            "docs_link",
            format!("unsupported local source URL: {target}"),
        ));
    }
    Ok(())
}

pub(crate) fn include<'a, T>(includes: &'a BTreeMap<String, T>, name: &str) -> Result<&'a T> {
    includes.get(name).ok_or_else(|| Error::invalid("docs_include", format!("regen-include {name}: not an include of the guide (\"includes\" in docs/guide-pages.json)")))
}
