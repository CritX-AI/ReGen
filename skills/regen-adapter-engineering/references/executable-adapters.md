# Executable adapters

Step 5 of the skill in full. An executable adapter needs a `regen` built with the feature `executable`, outside the default build.

## For executables, close the actual runtime and wire boundary

Follow `docs/agents/adapters.md`, “Registration and identity”, “Frames”, “Admission and acceptance rules”, and “Platform support cells”.
- Register only an executable the owner supplied at planning, and bind its `regen.local-executable/2` registration explicitly: canonical absolute executable, fixed argv, exact static descriptor, native target/isolation, required `address_space_bytes`, and every interpreter/script/import/runtime/asset member with observed length/hash. Use `provider.identity()` or `regen executable-identity` for the actual closure encoding; do not guess it. That command needs a `regen` built with the non-default `executable` feature; a build without it refuses with `executable_unavailable`, exit 3. Changed members/argv/policy require renewed bindings. Catalog metadata never grants execution rights.
- One fresh process handles one invocation. The prefix is `u8 kind + u32be metadata_length + u64be payload_length`; DATA uses 16 metadata bytes (stream ID and offset) plus opaque bytes. Implement exact HELLO/ACK binding, READY-before-content, finite credit, offsets, empty begin/end streams, bounded stderr and independent pipe progress. No stdout banners, base64 payload wrapper, shell/PATH discovery, ambient imports, or automatic retries.
- Accept only after complete streams/inventories, one terminal, exit zero, both stdout/stderr EOF and no trailing bytes. Exercise late cancellation, partial streams and nonzero-after-COMPLETE at their intended phase as part of verification.
- Compiled Rust is trusted, not sandboxed. Linux/macOS confinement and Windows trusted Job execution are different cells; unsupported stronger isolation must not downgrade. Opened/hashed closure files are not immutable loaded-image custody; protect them from concurrent writers and retain the documented limitation. Cross-compilation does not establish native execution or containment.
