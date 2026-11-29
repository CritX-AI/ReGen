// SPDX-License-Identifier: Apache-2.0
#![no_main]
regen_fuzz::target!(|bytes| regen_fuzz::mapped(
    include_bytes!("../../../examples/report-mapping/clippy-jsonl.toml"),
    bytes
));
