// SPDX-License-Identifier: Apache-2.0
use super::*;
pub fn run(args: &Args) -> Result<()> {
    if args.command == "docs-dev" {
        args.allowed(
            &[
                "--source-root",
                "--inputs-root",
                "--output",
                "--session",
                "--resource-root",
                "--source-routing",
                "--http",
                "--capacity",
                "--evidence",
                "--mode",
                "--glossary",
                "--glossary-page",
            ],
            false,
        )?;
        #[cfg(feature = "documentation")]
        {
            let values = args
                .values
                .iter()
                .map(|(k, v)| (k.trim_start_matches("--").to_owned(), v.clone()))
                .collect();
            return documentation::dev::run(&values);
        }
        #[cfg(not(feature = "documentation"))]
        return Err(Error::missing(
            "docs-dev requires the documentation feature",
        ));
    }
    args.allowed(
        &[
            "--root",
            "--inventory",
            "--layout",
            "--session",
            "--http",
            "--entry",
        ],
        false,
    )?;
    #[cfg(feature = "watch-http")]
    {
        let root = Path::new(args.get("--root")?);
        let host = HostRoot::authorize(root)?;
        let limits = regen_dev::service::Limits::documentation();
        let path = args.get("--inventory")?;
        let entry = args.values.get("--entry").map(|e| vec![e.clone()]);
        let inventory = match args.get("--layout")? {
            "byte-inventory" => regen_dev::service_inventory::byte_inventory_with_entrypoints(
                &host, path, &limits, entry,
            )?,
            "regen-guide" => regen_dev::service_inventory::byte_inventory_with_entrypoints(
                &host,
                path,
                &limits,
                Some(entry.unwrap_or_else(|| vec!["guide/index.html".into()])),
            )?,
            "artifact-inventory" => {
                regen_dev::service_inventory::artifact_inventory(&host, path, &limits, entry)?
            }
            _ => {
                return Err(Error::invalid(
                    "usage",
                    "--layout byte-inventory|artifact-inventory|regen-guide required; no directory fallback",
                ));
            }
        };
        // Serving is not verification: a tailored build is served, never silently.
        if let Some(file) = inventory.files.iter().find(|file| {
            file.path.rsplit('/').next() == Some(regen_core::capacity::TAILORED_MARKER)
        }) {
            notice!(
                "regen: warning: {} marks a tailored build: not a complete build; do not verify, assemble or publish it",
                bounded_message(&file.path)
            );
        }
        let cancel = regen_dev::watch::Cancel::default();
        let session = regen_dev::service::Session::inspection(
            args.get("--session")?,
            root,
            inventory,
            limits,
            &cancel,
        )?;
        let address = args
            .values
            .get("--http")
            .map_or("127.0.0.1:0", String::as_str)
            .parse()
            .map_err(|_| Error::invalid("usage", "numeric loopback IP:PORT required"))?;
        regen_dev::service_run::run(session, address, None)
    }
    #[cfg(not(feature = "watch-http"))]
    Err(Error::missing("inspect requires the watch-http feature"))
}
