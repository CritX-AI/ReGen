// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::time::{Duration, Instant};

const CHILD: &str = "REGEN_TEST_SITE_INSTALL_INTERLEAVING";

pub(super) fn after_install(root: &Path) -> Result<()> {
    if std::env::var_os(CHILD).is_some() {
        fs::write(root.join("installed"), b"").map_err(failed)?;
        await_file(&root.join("publish")).map_err(failed)?;
    }
    Ok(())
}

fn await_file(path: &Path) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.try_exists()? {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                path.display().to_string(),
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn build_site(root: &Path, level: &str) -> Result<(Value, u8)> {
    let args = Args::parse(vec![
        "site".into(),
        "--root".into(),
        root.to_string_lossy().into_owned(),
        "--config".into(),
        "site.json".into(),
        "--output".into(),
        "out".into(),
        "--evidence".into(),
        level.into(),
        "--json".into(),
    ])?;
    site_cli::run(&args, &Limits::bounded())
}

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn install_readback_and_record_publication_share_the_lock()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    const TEST: &str = "site_cli::enabled::delivery::interleaving::install_readback_and_record_publication_share_the_lock";
    if let Some(level) = std::env::var_os(CHILD) {
        assert_eq!(
            build_site(&std::env::current_dir()?, &level.to_string_lossy())?.1,
            0
        );
        return Ok(());
    }
    for first in ["none", "summary"] {
        let root =
            std::env::temp_dir().join(format!("regen-site-install-{}-{first}", std::process::id()));
        fs::create_dir(&root)?;
        let _fixture = Fixture(root.clone());
        fs::write(root.join("site.json"), br#"{"format":"regen.site-config/1","site_id":"sample","site":{"title":"Sample","base_url":"https://example.org","default_language":"en"},"languages":[{"code":"en","name":"English","direction":"ltr","data":"values.json"}],"pages":[{"language":"en","translation_id":"home","slug":"","template":"page.html","data":"values.json"}],"shared":"values.json","assets":[],"mode":"deployed","adapted_origins":[]}"#)?;
        fs::write(root.join("page.html"), b"<!doctype html><html><head><title>{{ page.title }}</title></head><body></body></html>")?;
        fs::write(
            root.join("values.json"),
            br#"{"title":"first","description":""}"#,
        )?;
        let summary = root.join(".regen/runs/out/regen-summary.json");
        let expected = if first == "summary" {
            assert_eq!(build_site(&root, first)?.1, 0);
            Some(fs::read(&summary)?)
        } else {
            None
        };
        let mut first_build = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", TEST])
            .current_dir(&root)
            .env(CHILD, first)
            .stdin(std::process::Stdio::null())
            .spawn()?;
        let attempt = (|| -> std::result::Result<_, Box<dyn std::error::Error>> {
            await_file(&root.join("installed"))?;
            fs::write(
                root.join("values.json"),
                br#"{"title":"second","description":""}"#,
            )?;
            Ok(build_site(&root, "summary"))
        })();
        fs::write(root.join("publish"), b"")?;
        assert!(first_build.wait()?.success());
        assert!(matches!(attempt?, Err(error) if error.code == "site_build_running"));
        let page = fs::read(root.join("out/index.html"))?;
        assert!(String::from_utf8_lossy(&page).contains("<title>first</title>"));
        assert_eq!(summary.exists(), first == "summary");
        if let Some(expected) = expected {
            assert_eq!(fs::read(summary)?, expected);
        }
    }
    Ok(())
}
