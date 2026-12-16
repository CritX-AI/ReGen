// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-service-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture(root: &Path) -> Inventory {
    std::fs::create_dir(root.join("manual")).unwrap();
    std::fs::write(
        root.join("manual/index.html"),
        b"<a href=\"source.txt\">source</a>",
    )
    .unwrap();
    std::fs::write(root.join("manual/source.txt"), b"original bytes").unwrap();
    Inventory {
        files: [
            ("manual/index.html", "text/html"),
            ("manual/source.txt", "text/plain"),
        ]
        .into_iter()
        .map(|(path, media)| {
            let bytes = std::fs::read(root.join(path)).unwrap();
            File {
                path: path.into(),
                bytes: bytes.len() as u64,
                sha256: sha256(&bytes),
                media_type: media.into(),
            }
        })
        .collect(),
        entrypoints: vec!["manual/index.html".into()],
    }
}
#[test]
fn inspection_serves_complete_selected_links_and_refuses_drift() {
    let directory = Directory::new();
    let inventory = fixture(&directory.0);
    std::fs::write(directory.0.join("private.txt"), b"never selected").unwrap();
    let session = Session::inspection(
        "reading",
        &directory.0,
        inventory,
        Limits::documentation(),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(
        &*session.respond("GET", "/manual/").unwrap().body,
        b"<a href=\"source.txt\">source</a>"
    );
    assert_eq!(
        &*session.respond("GET", "/manual/source.txt").unwrap().body,
        b"original bytes"
    );
    let head = session.respond("HEAD", "/manual/source.txt").unwrap();
    assert!(head.body.is_empty());
    assert_eq!(head.length, 14);
    for path in [
        "/private.txt",
        "/editor-session.json",
        "/manual/../private.txt",
    ] {
        assert_eq!(session.respond("GET", path).unwrap().status, 404);
    }
    assert_eq!(
        session
            .respond("POST", "/manual/source.txt")
            .unwrap()
            .status,
        405
    );
    let ready = session
        .ready("127.0.0.1:43111".parse().unwrap(), None)
        .unwrap();
    assert_eq!(ready.url, "http://127.0.0.1:43111/manual/index.html");
    assert_eq!(ready.session_id, session.status().unwrap().session_id);
    std::fs::write(directory.0.join("manual/source.txt"), b"changed bytes!").unwrap();
    assert!(session.respond("GET", "/manual/source.txt").is_err());
}
#[test]
fn explicit_large_inventory_keeps_all_files_and_rejects_aliases_caps_missing_and_symlinks() {
    let directory = Directory::new();
    let mut inventory = fixture(&directory.0);
    let large = vec![b'x'; 9 * 1024 * 1024];
    std::fs::write(directory.0.join("large.txt"), &large).unwrap();
    inventory.files.push(File {
        path: "large.txt".into(),
        bytes: large.len() as u64,
        sha256: sha256(&large),
        media_type: "text/plain".into(),
    });
    let host = HostRoot::authorize(&directory.0).unwrap();
    inventory
        .verify(&host, &Limits::documentation(), &Cancel::default())
        .unwrap();
    let mut cap = Limits::documentation();
    cap.bytes = 8 * 1024 * 1024;
    assert!(inventory.verify(&host, &cap, &Cancel::default()).is_err());
    let mut alias = inventory.clone();
    let mut duplicate = alias.files[0].clone();
    duplicate.path = "MANUAL/index.html".into();
    alias.files.push(duplicate);
    assert!(
        alias
            .verify(&host, &Limits::documentation(), &Cancel::default())
            .is_err()
    );
    std::fs::remove_file(directory.0.join("manual/source.txt")).unwrap();
    assert!(
        inventory
            .verify(&host, &Limits::documentation(), &Cancel::default())
            .is_err()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            directory.0.join("large.txt"),
            directory.0.join("manual/source.txt"),
        )
        .unwrap();
        assert!(
            inventory
                .verify(&host, &Limits::documentation(), &Cancel::default())
                .is_err()
        );
    }
}
#[cfg(feature = "inspection")]
#[test]
fn flat_layout_binds_manifest_itself_and_never_serves_unselected_neighbors() {
    let directory = Directory::new();
    let inventory = fixture(&directory.0);
    let files = inventory
        .files
        .iter()
        .map(|f| {
            (
                f.path.clone(),
                serde_json::json!({"bytes":f.bytes,"sha256":f.sha256}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let bytes=serde_json::to_vec(&serde_json::json!({"format":"consumer-byte-layout/1","entrypoints":{"manual":"manual/index.html"},"files":files})).unwrap();
    std::fs::write(directory.0.join("inventory.json"), &bytes).unwrap();
    let host = HostRoot::authorize(&directory.0).unwrap();
    let selected =
        crate::service_inventory::byte_inventory(&host, "inventory.json", &Limits::documentation())
            .unwrap();
    assert_eq!(selected.files.len(), 3);
    selected
        .verify(&host, &Limits::documentation(), &Cancel::default())
        .unwrap();
    let session = Session::inspection(
        "flat",
        &directory.0,
        selected,
        Limits::documentation(),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(
        &*session.respond("GET", "/inventory.json").unwrap().body,
        bytes.as_slice()
    );
    assert_eq!(session.respond("GET", "/neighbor.txt").unwrap().status, 404);
}

#[cfg(feature = "inspection")]
#[test]
fn artifact_layout_retains_complete_native_bindings_and_exact_manifest() {
    let directory = Directory::new();
    let html = b"<a href=\"source-original\">original</a>";
    let original = b"# Authored original\n";
    std::fs::write(directory.0.join("index.html"), html).unwrap();
    std::fs::write(directory.0.join("source-original"), original).unwrap();
    let artifact = |id: &str, media: &str, bytes: &[u8]| {
        regen_core::ArtifactStorage::capture(
            id,
            "document",
            media,
            regen_core::BindingStorage::new("opaque-copy", "1.0.0", "a".repeat(64)).unwrap(),
            bytes,
        )
        .unwrap()
    };
    let mut manifest = serde_json::json!({"format":"consumer-artifact-inventory/1","files":[
        {"destination":"index.html","artifact":artifact("page","text/html",html)},
        {"destination":"source-original","artifact":artifact("original","text/markdown",original)}
    ],"owner_metadata":{"semantic_admission":"not claimed"}});
    let bytes = serde_json::to_vec(&manifest).unwrap();
    std::fs::write(directory.0.join("manifest.json"), &bytes).unwrap();
    let host = HostRoot::authorize(&directory.0).unwrap();
    let inventory = crate::service_inventory::artifact_inventory(
        &host,
        "manifest.json",
        &Limits::documentation(),
        None,
    )
    .unwrap();
    assert_eq!(inventory.entrypoints, vec!["index.html"]);
    assert_eq!(inventory.files.len(), 3);
    let session = Session::inspection(
        "artifact",
        &directory.0,
        inventory,
        Limits::documentation(),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(&*session.respond("GET", "/").unwrap().body, html);
    let source = session.respond("GET", "/source-original").unwrap();
    assert_eq!(source.media_type, "text/markdown");
    assert_eq!(&*source.body, original);
    assert_eq!(
        &*session.respond("GET", "/manifest.json").unwrap().body,
        bytes.as_slice()
    );
    manifest["files"][0]["unexpected"] = serde_json::json!(true);
    std::fs::write(
        directory.0.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(
        crate::service_inventory::artifact_inventory(
            &host,
            "manifest.json",
            &Limits::documentation(),
            None
        )
        .is_err()
    );
    manifest["files"][0]
        .as_object_mut()
        .unwrap()
        .remove("unexpected");
    manifest["files"][0]["artifact"]["sha256"] = serde_json::json!("not a digest");
    std::fs::write(
        directory.0.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(
        crate::service_inventory::artifact_inventory(
            &host,
            "manifest.json",
            &Limits::documentation(),
            None
        )
        .is_err()
    );
}

#[cfg(feature = "inspection")]
#[test]
fn passive_video_and_caption_media_are_selected_and_served_with_their_declared_type() {
    let directory = Directory::new();
    let mut inventory = fixture(&directory.0);
    let media = [
        ("manual/first-run.webm", "video/webm"),
        ("manual/first-run.mp4", "video/mp4"),
        ("manual/first-run.vtt", "text/vtt"),
    ];
    for (path, media_type) in media {
        // Not UTF-8: the type comes from the closed selection, never the bytes.
        let mut bytes = path.as_bytes().to_vec();
        bytes.extend([0xff, 0xfe, 0x00]);
        std::fs::write(directory.0.join(path), &bytes).unwrap();
        inventory.files.push(File {
            path: path.into(),
            bytes: bytes.len() as u64,
            sha256: sha256(&bytes),
            media_type: media_type.into(),
        });
    }
    let host = HostRoot::authorize(&directory.0).unwrap();
    inventory
        .verify(&host, &Limits::documentation(), &Cancel::default())
        .unwrap();
    // The flat layout selects the same types by extension.
    let files = inventory
        .files
        .iter()
        .map(|f| {
            (
                f.path.clone(),
                serde_json::json!({"bytes":f.bytes,"sha256":f.sha256}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let bytes=serde_json::to_vec(&serde_json::json!({"format":"consumer-byte-layout/1","entrypoints":{"manual":"manual/index.html"},"files":files})).unwrap();
    std::fs::write(directory.0.join("inventory.json"), &bytes).unwrap();
    let selected =
        crate::service_inventory::byte_inventory(&host, "inventory.json", &Limits::documentation())
            .unwrap();
    let session = Session::inspection(
        "media",
        &directory.0,
        selected,
        Limits::documentation(),
        &Cancel::default(),
    )
    .unwrap();
    for (path, media_type) in media {
        let response = session.respond("GET", &format!("/{path}")).unwrap();
        assert_eq!(
            (response.status, response.media_type.as_str()),
            (200, media_type)
        );
        assert_eq!(
            &*response.body,
            std::fs::read(directory.0.join(path)).unwrap().as_slice()
        );
    }
    // The selection stays closed for every other type and extension.
    assert!(crate::service_inventory::media("manual/first-run.mkv").is_err());
    inventory.files[2].media_type = "video/x-matroska".into();
    assert!(
        inventory
            .verify(&host, &Limits::documentation(), &Cancel::default())
            .is_err()
    );
}

struct EditingBuilder {
    source: PathBuf,
    host: Arc<HostRoot>,
    change_during_build: Option<&'static str>,
}
impl Builder for EditingBuilder {
    fn sources(&mut self) -> Result<Sources> {
        Ok(Sources {
            roots: BTreeMap::from([("source".into(), self.host.clone())]),
            bindings: vec![Binding {
                root: "source".into(),
                path: "input.txt".into(),
            }],
        })
    }
    fn build(
        &mut self,
        captured: &[Captured],
        _: &str,
        output: &Path,
        _: &dyn Cancellation,
    ) -> Result<Product> {
        let original = captured.first().ok_or_else(|| Error::missing("input"))?;
        let text = std::str::from_utf8(&original.bytes)
            .map_err(|error| Error::invalid("source_encoding", error.to_string()))?;
        let bytes = format!("<p>{text}</p>").into_bytes();
        let write = |path: &str, data: &[u8]| {
            std::fs::write(output.join(path), data)
                .map_err(|error| Error::invalid("fixture_write", error.to_string()))
        };
        write("index.html", &bytes)?;
        write("source.txt", &original.bytes)?;
        write("regen-site.json", b"private report")?;
        if let Some(value) = self.change_during_build.take() {
            std::fs::write(self.source.join("input.txt"), value).unwrap();
        }
        Ok(Product {
            inventory: Inventory {
                files: vec![
                    File {
                        path: "index.html".into(),
                        bytes: bytes.len() as u64,
                        sha256: sha256(&bytes),
                        media_type: "text/html".into(),
                    },
                    File {
                        path: "source.txt".into(),
                        bytes: original.bytes.len() as u64,
                        sha256: original.sha256.clone(),
                        media_type: "text/plain".into(),
                    },
                ],
                entrypoints: vec!["index.html".into()],
            },
            editor_catalog: None,
        })
    }
}
#[test]
fn failed_saves_keep_the_last_inventory_and_only_two_complete_snapshots()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let source = Directory::new();
    let output = Directory::new();
    let generations = output.0.join("generations");
    std::fs::create_dir(&generations)?;
    let mut builder = EditingBuilder {
        source: source.0.clone(),
        host: Arc::new(HostRoot::authorize(&source.0)?),
        change_during_build: None,
    };
    let session = Session::development("guide", Limits::documentation())?;
    let cancel = Cancel::default();
    let input = source.0.join("input.txt");
    std::fs::write(&input, [0xff])?;
    assert!(!session.rebuild(&mut builder, &output.0, &cancel)?);
    assert_eq!(session.status()?.diagnostic, "source_encoding");
    assert!(session.status()?.last_installed.is_none());
    assert!(session.ready("127.0.0.1:8000".parse()?, None).is_err());
    assert_eq!(session.respond("GET", "/g/guide-1/index.html")?.status, 503);

    let mut observed = None;
    let mut save = |bytes: &[u8]| -> std::result::Result<Status, Box<dyn std::error::Error>> {
        std::fs::write(&input, bytes)?;
        session.watch_step(&mut builder, &output.0, &mut observed, &cancel)?;
        Ok(session.status()?)
    };
    let good = save(b"First")?.last_installed.ok_or("first build")?;
    let failed = save(&[0xfe])?;
    assert_eq!(failed.latest_attempt, "failed");
    assert_eq!(
        failed.last_installed.ok_or("lost preview")?.build_id,
        good.build_id
    );
    assert_eq!(save(&[0xfe])?.attempt, failed.attempt);
    assert_eq!(
        session.respond("GET", &good.entry)?.body.as_ref(),
        b"<p>First</p>"
    );

    let repaired = save(b"Second")?.last_installed.ok_or("second build")?;
    assert_ne!(good.build_id, repaired.build_id);
    let old = format!("/g/{}/", good.build_id);
    let asset = format!("{old}source.txt");
    let held = session.respond("GET", &asset)?;
    assert_eq!(held.body.as_ref(), b"First");
    assert_eq!(session.respond("GET", &old)?.body.as_ref(), b"<p>First</p>");
    assert_eq!(session.respond("HEAD", &asset)?.sha256, sha256(b"First"));
    assert_eq!(
        session.respond("GET", &repaired.entry)?.body.as_ref(),
        b"<p>Second</p>"
    );
    for suffix in ["regen-site.json", "editor-session.json", "../input.txt"] {
        assert_eq!(
            session.respond("GET", &format!("{old}{suffix}"))?.status,
            404
        );
    }
    assert_eq!(session.respond("GET", "/g/guide-3/index.html")?.status, 404);
    std::fs::write(
        generations.join(&good.build_id).join("source.txt"),
        b"Drift",
    )?;
    for method in ["GET", "HEAD"] {
        assert!(session.respond(method, &asset).is_err());
    }
    assert_eq!(save(b"Third")?.latest_attempt, "installed");
    assert_eq!(session.respond("GET", &good.entry)?.status, 404);
    assert_eq!(session.respond("GET", &asset)?.status, 404);
    assert_eq!(session.respond("GET", &repaired.entry)?.status, 200);
    assert_eq!(held.body.as_ref(), b"First");
    assert!(!generations.join(&good.build_id).exists());
    assert_eq!(std::fs::read_dir(generations)?.count(), 2);
    Ok(())
}

#[cfg(feature = "http")]
#[test]
fn only_retained_html_navigation_can_offer_the_live_page()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use crate::http::Responder;
    let source = Directory::new();
    let output = Directory::new();
    std::fs::create_dir(output.0.join("generations"))?;
    let mut builder = EditingBuilder {
        source: source.0.clone(),
        host: Arc::new(HostRoot::authorize(&source.0)?),
        change_during_build: None,
    };
    let session = Session::development("guide", Limits::documentation())?;
    let mut save = |value: &str| -> std::result::Result<bool, Box<dyn std::error::Error>> {
        std::fs::write(source.0.join("input.txt"), value)?;
        Ok(session.rebuild(&mut builder, &output.0, &Cancel::default())?)
    };
    assert!(save("First")?);
    let old = "/g/guide-1/index.html";
    assert!(session.document(old)?.1.is_none());
    assert!(save("Second")?);
    let (redirect, live) = session.document(old)?;
    assert_eq!(redirect.status, 307);
    assert_eq!(live.as_deref(), Some("/__regen/preview/guide/index.html"));
    assert_eq!(
        session
            .respond("GET", &live.ok_or("missing redirect")?)?
            .body,
        session.respond("GET", "/")?.body
    );
    assert_eq!(session.respond("GET", old)?.body.as_ref(), b"<p>First</p>");
    for path in [
        "/g/guide-2/index.html",
        "/g/guide-1/source.txt",
        "/g/guide-1/regen-site.json",
        "/g/guide-1/index.html?open=1",
        "/g/guide-1/%2e/index.html",
        "/g/other-1/index.html",
    ] {
        assert!(session.document(path)?.1.is_none(), "{path}");
    }
    assert_eq!(
        session
            .respond("GET", "/__regen/preview/other/index.html")?
            .status,
        404
    );
    assert!(save("Third")?);
    let (expired, redirect) = session.document(old)?;
    assert_eq!(expired.status, 404);
    assert!(redirect.is_none());
    assert!(expired.media_type.starts_with("text/html"));
    Ok(())
}

#[test]
fn build_failure_details_stay_off_the_public_status_channel() -> Result<()> {
    static REPORTED: AtomicU64 = AtomicU64::new(0);
    let session =
        Session::development("failure", Limits::documentation())?.with_diagnostics(|error| {
            assert_eq!(error.code, "limit_exceeded");
            assert!(
                error
                    .diagnostic_message()
                    .contains("https://regen.critx.ai/guide/workload-size/")
            );
            REPORTED.fetch_add(1, Ordering::Relaxed);
        });
    session.diagnostic(&Error::limit("private-name.json: too many sources"))?;
    let status = session.status()?;
    assert_eq!(status.diagnostic, "limit_exceeded");
    assert_eq!(REPORTED.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn obsolete_edit_is_rebuilt_when_inputs_return_to_the_sampled_value() -> Result<()> {
    let source = Directory::new();
    let output = Directory::new();
    std::fs::create_dir(output.0.join("generations")).unwrap();
    std::fs::write(source.0.join("input.txt"), "A").unwrap();
    let mut builder = EditingBuilder {
        source: source.0.clone(),
        host: Arc::new(HostRoot::authorize(&source.0).unwrap()),
        change_during_build: None,
    };
    let session = Session::development("edits", Limits::documentation()).unwrap();
    let cancel = Cancel::default();
    assert!(session.rebuild(&mut builder, &output.0, &cancel).unwrap());
    let first = session.status().unwrap().generation.unwrap();
    let mut observed = session.read()?.accepted.clone();
    std::fs::write(source.0.join("input.txt"), "B").unwrap();
    builder.change_during_build = Some("C");
    session
        .watch_step(&mut builder, &output.0, &mut observed, &cancel)
        .unwrap();
    assert_eq!(session.status().unwrap().latest_attempt, "obsolete");
    assert_eq!(
        &*session
            .respond("GET", &format!("/g/{first}/index.html"))
            .unwrap()
            .body,
        b"<p>A</p>"
    );
    std::fs::write(source.0.join("input.txt"), "B").unwrap();
    session
        .watch_step(&mut builder, &output.0, &mut observed, &cancel)
        .unwrap();
    let repaired = session.status().unwrap().generation.unwrap();
    assert_eq!(
        &*session
            .respond("GET", &format!("/g/{repaired}/index.html"))
            .unwrap()
            .body,
        b"<p>B</p>"
    );
    Ok(())
}

struct StopAfterPoll {
    armed: Arc<std::sync::atomic::AtomicBool>,
    stopped: std::sync::atomic::AtomicBool,
}
impl Cancellation for StopAfterPoll {
    fn is_cancelled(&self) -> bool {
        // Model stop arriving immediately after the final pre-read observation.
        // No timing or internal poll count determines this transition.
        if self.armed.swap(false, Ordering::SeqCst) {
            self.stopped.store(true, Ordering::SeqCst);
            return false;
        }
        self.stopped.load(Ordering::SeqCst)
    }
}
struct StopDuringFinalCapture {
    inner: EditingBuilder,
    armed: Arc<std::sync::atomic::AtomicBool>,
    built: bool,
}
impl Builder for StopDuringFinalCapture {
    fn sources(&mut self) -> Result<Sources> {
        if self.built {
            self.armed.store(true, Ordering::SeqCst);
        }
        self.inner.sources()
    }
    fn build(
        &mut self,
        captured: &[Captured],
        generation: &str,
        output: &Path,
        cancel: &dyn Cancellation,
    ) -> Result<Product> {
        let product = self.inner.build(captured, generation, output, cancel)?;
        self.built = true;
        Ok(product)
    }
}
#[test]
fn stop_during_the_final_source_capture_does_not_publish() {
    let source = Directory::new();
    let output = Directory::new();
    std::fs::create_dir(output.0.join("generations")).unwrap();
    std::fs::write(source.0.join("input.txt"), "A").unwrap();
    let mut builder = EditingBuilder {
        source: source.0.clone(),
        host: Arc::new(HostRoot::authorize(&source.0).unwrap()),
        change_during_build: None,
    };
    let session = Session::development("cancelled-edit", Limits::documentation()).unwrap();
    assert!(
        session
            .rebuild(&mut builder, &output.0, &Cancel::default())
            .unwrap()
    );
    let first = session.status().unwrap().generation.unwrap();
    std::fs::write(source.0.join("input.txt"), "B").unwrap();
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cancel = StopAfterPoll {
        armed: armed.clone(),
        stopped: std::sync::atomic::AtomicBool::new(false),
    };
    let mut builder = StopDuringFinalCapture {
        inner: builder,
        armed,
        built: false,
    };
    assert_eq!(
        session
            .rebuild(&mut builder, &output.0, &cancel)
            .unwrap_err()
            .code,
        "service_cancelled"
    );
    assert_eq!(session.status().unwrap().latest_attempt, "cancelled");
    assert_eq!(
        session.status().unwrap().generation.as_deref(),
        Some(first.as_str())
    );
    assert_eq!(
        &*session
            .respond("GET", &format!("/g/{first}/index.html"))
            .unwrap()
            .body,
        b"<p>A</p>"
    );
}
