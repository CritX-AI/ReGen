// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_state::{browser_host, capacity::CapacityProfile};
use serde_json::{Value, json};

fn invalid() -> Error {
    Error::invalid(
        "component_model",
        "provide an import-free regen.model.linear-memory/1 module and matching model, schemas and initial documents",
    )
}
fn number(data: &mut &[u8]) -> Result<u32> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let (&byte, rest) = data.split_first().ok_or_else(invalid)?;
        *data = rest;
        if shift == 28 && byte > 15 {
            return Err(invalid());
        }
        value |= u32::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value);
        }
    }
    Err(invalid())
}
fn block<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = number(data)? as usize;
    let (value, rest) = data.split_at_checked(n).ok_or_else(invalid)?;
    *data = rest;
    Ok(value)
}
// Check the static ABI boundary without executing library code at build time.
fn module(bytes: &[u8], capacity: CapacityProfile) -> Result<()> {
    let mut rest = bytes.strip_prefix(b"\0asm\x01\0\0\0").ok_or_else(invalid)?;
    let mut memory = false;
    let mut exports = false;
    let mut code = false;
    while let Some((&id, tail)) = rest.split_first() {
        rest = tail;
        let mut section = block(&mut rest)?;
        match id {
            2 if number(&mut section)? == 0 => (),
            5 if !memory
                && number(&mut section)? == 1
                && number(&mut section)? == 1
                && number(&mut section)? == 16
                && number(&mut section)? == capacity.linear_pages() =>
            {
                memory = true
            }
            7 if !exports && number(&mut section)? == 5 => {
                let mut names = BTreeSet::from([
                    "memory",
                    "regen_alloc",
                    "regen_free",
                    "regen_call",
                    "regen_abi_version",
                ]);
                for _ in 0..5 {
                    let name = std::str::from_utf8(block(&mut section)?)
                        .map_err(|e| Error::invalid("component_model", e.to_string()))?;
                    if !names.remove(name)
                        || number(&mut section)? != if name == "memory" { 2 } else { 0 }
                    {
                        return Err(invalid());
                    }
                    let index = number(&mut section)?;
                    if name == "memory" && index != 0 {
                        return Err(invalid());
                    }
                }
                exports = true;
            }
            10 if !code && number(&mut section)? >= 4 => {
                code = true;
                continue;
            }
            0 | 1 | 3 | 4 | 6 | 9 | 11 | 12 => continue,
            _ => return Err(invalid()),
        }
        if !section.is_empty() {
            return Err(invalid());
        }
    }
    if !(code && memory && exports) {
        return Err(invalid());
    }
    Ok(())
}
impl Plan {
    pub(super) fn model(
        &mut self,
        inputs: &Inputs<'_>,
        alias: &str,
        model: &site::components::Model,
    ) -> Result<()> {
        let capacity = CapacityProfile::from_id(&model.capacity_profile)?;
        let mut total = 0usize;
        let mut identity = serde_json::Map::new();
        identity.insert("abi".into(), json!("regen.model.linear-memory/1"));
        let mut artifacts = serde_json::Map::new();
        let dir = format!("models/{}", model.name);
        for (field, path) in model.files() {
            let bytes = inputs.read(
                &inputs.root(alias)?.host,
                Some(alias),
                path,
                capacity.resource_bytes() as u64,
            )?;
            total += bytes.len();
            if total > capacity.observations_bytes() {
                return Err(Error::limit(
                    "component exceeds selected model capacity_profile",
                ));
            }
            let hash = sha256(&bytes);
            let filename = if field == "wasm_module" {
                module(&bytes, capacity)?;
                identity.insert(field.into(), json!({"bytes":bytes.len(),"sha256":hash}));
                "model.wasm".to_owned()
            } else {
                let doc = Document::parse(&bytes, inputs.limits)?;
                if !field.starts_with("initial_") {
                    let root = doc.root();
                    let id = if field == "numeric_policy" && bytes == regen_state::logo::NUMERIC {
                        // The registered logo policy has no embedded id.
                        "regen.logo.integer-policy"
                    } else if field.ends_with("_schema") {
                        root.field("$id")?.string()?
                    } else {
                        root.field("id")?.string()?
                    };
                    let version = root
                        .get("version")
                        .map(|v| v.string())
                        .transpose()?
                        .unwrap_or("1.0.0");
                    let binding = regen_core::BindingStorage::new(id, version, hash.clone())?;
                    identity.insert(field.into(), json!(binding));
                }
                format!("{field}.json")
            };
            artifacts.insert(
                field.into(),
                json!({"path":filename,"sha256":hash,"bytes":bytes.len()}),
            );
            self.add(alias, &format!("{dir}/{filename}"), bytes)?;
        }
        let binding: regen_state::wire::Identity = serde_json::from_value(Value::Object(identity))
            .map_err(regen_state::wire::json_error)?;
        binding.validate()?;
        let initial = self
            .assets
            .get(&format!("libraries/{alias}/{dir}/initial_state.json"))
            .ok_or_else(invalid)?;
        let snapshots = self
            .assets
            .get(&format!("libraries/{alias}/{dir}/initial_snapshots.json"));
        match binding.model.id() {
            "regen.example.two-channel" => {
                regen_state::example::supported(&binding)?;
                let state: regen_state::example::State =
                    serde_json::from_slice(initial).map_err(regen_state::wire::json_error)?;
                state.validate()?;
                if let Some(bytes) = snapshots {
                    let book: regen_state::example::Snapshots =
                        serde_json::from_slice(bytes).map_err(regen_state::wire::json_error)?;
                    book.validate(&state, &binding)?;
                }
            }
            "regen.logo.cut-aperture" => {
                regen_state::logo::supported(&binding)?;
                let state: regen_state::logo::State =
                    serde_json::from_slice(initial).map_err(regen_state::wire::json_error)?;
                state.validate()?;
                if let Some(bytes) = snapshots {
                    let book: regen_state::logo::Snapshots =
                        serde_json::from_slice(bytes).map_err(regen_state::wire::json_error)?;
                    book.validate(&state, &binding)?;
                }
            }
            _ => (),
        }
        let common = regen_core::BindingStorage::new(
            "urn:regen:contract:common:1",
            "1.0.0",
            sha256(regen_core::COMMON_SCHEMA_BYTES),
        )?;
        let descriptor: Value = json!({"format":"regen.component-model/1","identity":binding,"artifacts":artifacts,"capacity_profile":capacity,"common":common,"limits":capacity.limits()});
        let key = self.add(
            alias,
            &format!("{dir}/descriptor.json"),
            site_cli::enabled::encode(&descriptor, inputs.limits)?,
        )?;
        self.head
            .libraries
            .get_mut(alias)
            .ok_or_else(invalid)?
            .models
            .insert(model.name.clone(), key);
        if !self
            .assets
            .contains_key("libraries/regen-state/browser/component.mjs")
        {
            for (file, bytes) in [
                ("bundle.mjs", browser_host::BUNDLE),
                ("model-host.mjs", browser_host::MODEL_HOST),
                ("component.mjs", browser_host::COMPONENT),
            ] {
                let path = self.add("regen-state", &format!("browser/{file}"), bytes.to_vec())?;
                if file == "component.mjs" {
                    self.head.scripts.push(Script {
                        path,
                        kind: ScriptKind::Module,
                    });
                }
            }
            self.add(
                "regen-dev",
                "browser/model-worker.mjs",
                regen_dev::MODEL_WORKER.to_vec(),
            )?;
        }
        Ok(())
    }
}
