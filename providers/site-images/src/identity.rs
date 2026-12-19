// SPDX-License-Identifier: Apache-2.0
//! What the helper is, for keys, records and its descriptor.
//!
//! The provider identity that enters every key is the SHA-256 of the
//! helper's registered descriptor. The descriptor binds the helper's version,
//! the SHA-256 of its executable and, as its dependencies, every codec and
//! compression package that decides a variant's bytes with its exact version
//! and source digest. A site build has those descriptor bytes from the
//! registration, so it can compute a key without starting the helper.

/// The adapter identifier the host registers the helper under.
pub const ADAPTER_ID: &str = "regen-site-images";
/// The helper's own version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A pinned package whose code decides a variant's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Codec {
    pub name: &'static str,
    pub version: &'static str,
    /// SHA-256 of the pristine crate archive or of the local fork's source tree.
    pub source_sha256: &'static str,
    pub license: &'static str,
}

/// The codec and compression packages pinned by the workspace. Registry
/// packages bind their archive; local forks bind their distinct package
/// version and tree digest in `source-provenance/manifest.json`.
pub const CODECS: [Codec; 8] = [
    Codec {
        name: "regen-vendor-image",
        version: "0.25.10-regen.1",
        source_sha256: "13dd6c2bd30e9c2fe6a78552b8eec5eb8ff1890a626859631c0894da331a94be",
        license: "MIT OR Apache-2.0",
    },
    Codec {
        name: "regen-vendor-zune-jpeg",
        version: "0.5.15-regen.1",
        source_sha256: "70f9b3adf55f765a55d8c52e3846e6e8709039dc722c8d3637cae5d1deb31afc",
        license: "MIT OR Apache-2.0 OR Zlib",
    },
    Codec {
        name: "zune-core",
        version: "0.5.3",
        source_sha256: "d56377fd46368984a170bc5aac5567e52ca5da874caa60bea39fcbca78fb658b",
        license: "MIT OR Apache-2.0 OR Zlib",
    },
    Codec {
        name: "png",
        version: "0.18.1",
        source_sha256: "60769b8b31b2a9f263dae2776c37b1b28ae246943cf719eb6946a1db05128a61",
        license: "MIT OR Apache-2.0",
    },
    Codec {
        name: "fdeflate",
        version: "0.3.7",
        source_sha256: "1e6853b52649d4ac5c0bd02320cddc5ba956bdb407c4b75a2c6b75bf51500f8c",
        license: "MIT OR Apache-2.0",
    },
    Codec {
        name: "flate2",
        version: "1.1.10",
        source_sha256: "6e634e2e0ebac1ee034020da1ca582e17ffe4e0f5e985823721e168928136dcb",
        license: "MIT OR Apache-2.0",
    },
    Codec {
        name: "zlib-rs",
        version: "0.6.8",
        source_sha256: "b268e58e7c693d7c271f93ffc4ba3b380412554231c85bf61ca7af91042a4112",
        license: "Zlib",
    },
    Codec {
        name: "moxcms",
        version: "0.8.1",
        source_sha256: "bb85c154ba489f01b25c0d36ae69a87e4a1c73a72631fc6c0eb6dde34a73e44b",
        license: "BSD-3-Clause OR Apache-2.0",
    },
];

/// Version of the helper's own pixel pipeline: orientation, alpha handling,
/// Lanczos3 resampling, rounding and the encoder settings. Raised whenever any
/// of them would change a byte of a variant.
pub const PIPELINE: &str = "pipeline/2";

/// The native target the helper was built for.
pub const TARGET: &str = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    "linux-x86_64"
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    "linux-aarch64"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "macos-arm64"
} else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    "windows-x86_64"
} else {
    "other"
};

/// A one-line description for records and messages: helper version,
/// pipeline version, target and codec versions. The key uses the
/// descriptor's SHA-256, which binds all of these and the executable.
#[must_use]
pub fn description() -> String {
    let mut text = format!("{ADAPTER_ID}/{VERSION} {PIPELINE} target/{TARGET}");
    for codec in CODECS {
        text.push(' ');
        text.push_str(codec.name);
        text.push('/');
        text.push_str(codec.version);
    }
    text
}
