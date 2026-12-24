# ReGen 2.2 & CritX CERT verification cell requirements

A local verification cell checks release artifacts offline over HTTPS. The CERT gate accepts signed audit requests, calls the ReGen MCP service to transform and trace format bundles, and stores sealed evidence in the bundle store. These checks cover public deployment settings without live credentials or host activation.

| ID | Shall | Acceptance | Strength | Domain | Targets |
|---|---|---|---|---|---|
| REQ-REL-1 | The bundle store, the ReGen MCP service, and the CERT gate shall pin immutable container images by SHA-256 digest. | `3 SHA-256 pins` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
| REQ-REL-2 | Only the CERT gate shall publish a host port for verification requests; the bundle store and ReGen MCP service shall remain internal. | `8443:8443/tcp` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
| REQ-REL-3 | The cell shall persist release bundles on a dedicated volume and mount both the ReGen profile catalog and CERT gate policy read-only. | `release-bundles:/var/lib/postgresql/data:rw, regen-profiles:/etc/regen:ro, cert-policy:/etc/cert:ro` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
| REQ-REL-4 | All services shall run as non-root users with read-only root filesystems, no new privileges, and all Linux capabilities dropped. | `70:70, 65532:65532, 65532:65532` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
| REQ-REL-5 | Aggregate container limits shall stay within the verification cell's memory and CPU budget. | `1024M / 2.0 CPU` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
| REQ-REL-6 | Startup shall proceed in three health-gated waves without cycles or port and mount conflicts, and each service shall restart on failure. | `bundle-store -> regen-mcp -> cert-gate, on-failure` | V2 | deployment | k8s, terraform, ansible, nixos, quadlet, rebuilt-compose |
