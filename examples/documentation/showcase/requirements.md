# Ledger deployment requirements

Review these values in offline deployment candidates for the synthetic release-routing check. The review does not authorize or observe activation.

| ID | Shall | Acceptance | Strength | Domain | Targets |
|---|---|---|---|---|---|
| REQ-DEP-1 | The release-routing check shall retain the logical workload name. | `ledger` | V2 | deployment | pod, nixos, quadlet |
| REQ-DEP-2 | The release-routing check shall receive the service port as an argument. | `8443` | V2 | deployment | pod, nixos, quadlet |
| REQ-DEP-3 | The release-routing check shall receive the exact release revision as an argument. | `9007199254740993` | V2 | deployment | pod, nixos, quadlet |
| REQ-DEP-4 | The release-routing check shall receive the public region in its environment. | `eu-west` | V2 | deployment | pod, nixos, quadlet |
| REQ-DEP-5 | The release-routing check shall use an image pinned by digest. | `registry.example.invalid/releases/ledger-routing-check@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa` | V2 | deployment | pod, nixos, quadlet |
