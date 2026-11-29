// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Context, Profile, requirements::view::Format, sysml_json::SysmlJson};

regen_fuzz::target!(|bytes: &[u8]| {
    regen_fuzz::document(Profile::SysmlJson, bytes);
    let (context, limits) = (Context::default(), Limits::bounded());
    if let Ok(view) = SysmlJson::to_json(bytes, &context, &limits, &NeverCancel) {
        let back = SysmlJson::from_json(&view, &context, &limits, &NeverCancel).unwrap();
        let normalized =
            regen_formats::serialize(Profile::Json, bytes, &limits, &NeverCancel, false).unwrap();
        assert_eq!(back, normalized);
    }
});
