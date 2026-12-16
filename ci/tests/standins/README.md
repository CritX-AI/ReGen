<!-- SPDX-License-Identifier: Apache-2.0 -->
# Release stand-ins

Three small programs that let release scripts run against local state instead of a hosting provider, an image registry and a crate registry. They know nothing about any particular project: point a script at them through its own configuration (the release scripts here read `RELEASE_GH_COMMAND`, `RELEASE_SKOPEO_COMMAND` and `RELEASE_REGISTRY_URL`) and seed them from a test.

Each one keeps a journal of the writes it accepted, so a test can assert exactly what was written, how often, and that nothing was deleted.

With `STANDIN_JOURNAL` naming a file, all three also append every request they serve to that one journal, in arrival order (`journal.py`). With `STANDIN_OBSERVE` naming the file the caller's standard output goes to (or `registry.observe` for the registry), each entry records the last marker line (`BEGIN`, `START`, `SEND`, `END`, `FINISH`) the caller had flushed when the request arrived, so a test can assert that a marker was written before its request.

## Hosting provider client: `gh.py`

Run as `python gh.py api ...` with `STANDIN_GH_STATE` naming a directory. It implements only `gh api`, with `--method`/`-X`, `-H`, `--input FILE|-`, `-f`, `-F` (typed `true`, `false`, `null`, integers), `--paginate` and `--slurp`. Errors print `gh: <message> (HTTP <status>)` on standard error and exit 1, as the real client does.

| Call | Behaviour |
| --- | --- |
| `GET repos/O/R/releases` | Every release with its assets, newest first |
| `POST repos/O/R/releases` | Create a release from `tag_name`, `name`, `body`, `draft` |
| `GET` or `PATCH repos/O/R/releases/ID` | Read or change `draft`, `name`, `body`, `tag_name`; publishing needs the tag |
| `GET repos/O/R/releases/ID/assets` | The release's assets with `id`, `name`, `size`, `state`, `digest` |
| `GET repos/O/R/releases/assets/ID` | The asset, or its bytes with `-H 'Accept: application/octet-stream'` |
| `POST https://uploads.github.com/repos/O/R/releases/ID/assets?name=N` | Store the body as an asset; the body must be a file (`--input FILE`), whose length the client sends, else 411; an existing name answers 422 |
| `DELETE` a release or an asset | Removes it and records the deletion in the journal |
| `GET repos/O/R/git/ref/tags/T` | Returns the commit supplied by the test. Annotated-tag peeling needs real provider evidence. |

The state is `state.json`, asset bytes are `blobs/<asset id>`, accepted writes are `journal.jsonl`. `State` in the module seeds tags, releases and assets from a test.

`fail.json` holds a list of rules `{"op": REGEX, "how": ..., "times": 1}` matched against `create-release`, `upload:<name>` and `edit-release:<id>`:

- `error` answers before the write with `status` (default 500) and `message`;
- `drop` applies the write, then reports a lost connection;
- `interrupt` applies the write, then kills the calling process, as a lost runner would;
- `interrupt-before` kills the calling process before the write;
- `tamper` (for `edit-release:<id>`) applies the edit and also changes the release notes, as a second writer would.

Rules for reads: `ref:tags/<tag>` answers a tag lookup with an error. A rule may carry `skip`, the number of matching calls to let through first.

Not implemented: other `gh` commands, GraphQL, authentication, rate limits, `--jq` and templates, asset labels, release generation from notes, immutable releases.

## Image copier: `skopeo.py`

Run as `python skopeo.py ...` with `STANDIN_OCI_ROOT` naming a directory. `docker://HOST/PATH:TAG` maps to the OCI image layout `$STANDIN_OCI_ROOT/HOST/PATH`, where each tag is an `index.json` entry annotated with `org.opencontainers.image.ref.name`; `oci:DIR:TAG` names a layout directly.

- `inspect --raw REF` prints the manifest bytes for a tag or digest, or fails with `manifest unknown`.
- `copy --preserve-digests SOURCE REF`, with `oci-archive:FILE` or `oci:DIR` as the source, checks every blob against its digest and writes the manifest and blobs unchanged under their digests. Copying a tag that exists replaces its entry, as a registry would; refusing to move a tag is the caller's job.
- `login` and `logout` accept anything; `--version` prints a stand-in version.

`fail.json` in the root holds rules `{"op": "copy", "how": "error" | "drop" | "interrupt" | "slow", "seconds": n}`; `slow` waits before copying. Copies are recorded in `journal.jsonl`.

Not implemented: other transports and commands, image indexes with several manifests, signatures, authentication, `--authfile` and every other flag.

## Crate registry: `registry.py`

`with Registry(token=..., owner=...) as registry:` serves on `registry.url` (127.0.0.1, a free port) until the block ends; `python registry.py` runs one until interrupted and prints its address.

| Path | Behaviour |
| --- | --- |
| `GET /index/<prefix>/<name>` | Sparse index lines with `name`, `vers`, `deps`, `cksum`, `features`, `yanked`; 404 when nothing is visible |
| `GET /api/v1/crates/<name>` and `/owners` | The crate's versions and its one owner |
| `PUT /api/v1/crates/new` | The publish body (length-prefixed JSON metadata, length-prefixed archive) with the token in `Authorization` |
| `GET /crates/<name>/<name>-<version>.crate` | The stored archive |

An upload is refused, following the Cargo Book's registry web API reference for publishing, when the token differs (403); when `Content-Type` is not `application/octet-stream` or `Accept` not `application/json` (415); when the metadata has members outside the reference, a dependency with another kind or registry, a `rust_version` with an operator or a feature name crates.io does not accept, or names, versions and dependencies (by kind and target) that differ from the archive's own `Cargo.toml` (400); when the version exists (400); or when a dependency is neither held nor listed in `external` (400). Admitted uploads are recorded in `registry.uploads`, every answer in `registry.requests`.

Behaviours a test can set:

- `rate_limits = N` answers the next N uploads with 429 and `Retry-After: retry_after` before admission;
- `drop = {'name@version'}` admits the upload, then closes the connection without an answer;
- `lag = N` hides a newly admitted version from the next N index reads;
- `refuse = {'name@version': (status, detail)}` answers with that error;
- `corrupt = {'name@version'}` admits the upload but lists and serves other bytes;
- `rate_limit_body = bytes` answers the 429s with that body instead of the registry's refusal;
- `errors_with_ok = {'name@version': detail}` answers 200 with an `errors` object and admits nothing;
- `hold(name, version, data)` makes the registry hold a version before the test starts.

Not implemented: yanking, owners management, the git index, authentication scopes, feature and dependency validation beyond names, size limits.
