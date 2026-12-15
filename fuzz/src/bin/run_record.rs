// SPDX-License-Identifier: Apache-2.0
#![no_main]
regen_fuzz::target!(|bytes| {
    if let Ok(mut archive) = regen_core::evidence::read::Archive::open(std::io::Cursor::new(bytes))
    {
        let mut run = Vec::new();
        archive.read("run.json", &mut run).unwrap();
        assert_eq!(
            regen_core::sha256(&run),
            archive
                .members()
                .iter()
                .find(|m| m.role == "run")
                .unwrap()
                .sha256
        );
    }
});
