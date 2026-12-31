<!-- SPDX-License-Identifier: Apache-2.0 -->
# Licenses and notices

**ReGen's code and documentation use [Apache-2.0](../LICENSE); see [NOTICE](../NOTICE).** Artwork, fonts, icons and dependencies keep their own terms, listed below.

## Code and documentation

The workspace packages, the root license and notice, and the source and documentation files carry Apache License 2.0, with its standard patent, notice, warranty and liability terms.

The licensor and sole copyright owner of the first-party work is Jan Toennemann `<jt@critx.ai>`.

Third-party dependencies, fonts, icons and reserved branding keep their own terms.

The default CLI reads CritX Foundation records without linking Foundation. The `foundation` feature selects ReGen’s JSON reader and a [field and constraint table](../crates/regen-formats/contracts/foundation-shapes.json). The rights holder licenses that table under Apache-2.0. Its [package notice](../crates/regen-formats/NOTICE) identifies the exact bytes. The maintainer’s [generator](../scripts/foundation_shapes.py) reads Foundation schemas and review declarations; neither the generator nor a Foundation checkout is needed to build ReGen.

The grant does not cover Foundation itself, its schemas, source or fixtures. Using Foundation, Workflow or CERT separately is subject to their own terms. To build just JSON, YAML, TOML and JSON Lines support without the Foundation reader or renderer, use `cargo build --locked -p regen-cli --no-default-features --features yaml,toml,jsonl`. This selects compiled capabilities, not a different license for the source archive.

The executable archives include ReGen under Apache-2.0. Linked packages and the Rust standard library keep their own licenses; their notices are in `THIRD-PARTY-LICENSES/`. In the image, the archive is under `/opt/regen/`. Debian packages keep their own licenses in `/usr/share/doc/*/copyright`.

## What you generate

Your content stays yours. Generated HTML does not take on the licenses of ReGen's dependencies because ReGen produced it. Files you include in a site keep their own terms; rendering them grants no right to redistribute them.

`regen init --kind site` and `regen init --kind report` use system fonts and include no logos or font files. Keep the template's Apache license and source notice when distributing the output. The site links `assets/LICENSE` and `assets/NOTICE` from each footer. The report embeds both texts in `index.html` through `licenses.html`.

To migrate an older starter, run `init` with the same kind in a new directory. Copy your content and merge custom routes, templates and styles into the new files. Review `resources` in `regen.project.json` and, for sites, `assets` in `site.json`. Rebuild and check the new `public/` before replacing a deployed copy. Existing projects keep their files and terms.

For your own artwork or fonts, [declare site assets](site.md#add-a-stylesheet-image-or-download) or [include a report fragment](report.md#split-the-layout-into-parts). Check redistribution rights and keep the notices for every asset you include.

## ReGen artwork

`assets/brand/` holds the seven ReGen wordmarks: static ([dark ground](../assets/brand/regen-v3-logo.svg), [light ground](../assets/brand/regen-v3-logo-light.svg)), compact ([dark ground](../assets/brand/regen-v3-compact.svg), [light ground](../assets/brand/regen-v3-compact-light.svg)), [monochrome](../assets/brand/regen-v3-mono.svg), and motion ([dark ground](../assets/brand/regen-v3-rendezvous.svg), [light ground](../assets/brand/regen-v3-rendezvous-light.svg)).

Jan Toennemann `<jt@critx.ai>` holds the rights to them and authorizes their use in ReGen documentation and packages. **The artwork is not under Apache-2.0.** It carries no trademark grant and no permission for unrelated reuse, modification or endorsement claims; see the [NOTICE](../NOTICE).

The browser icon uses the [silver CritX tile](../examples/documentation/newbrand/r1-tile.svg). The header uses the [silver symbol](../examples/documentation/newbrand/r1.svg) on dark and the [paper profile](../examples/documentation/newbrand/r1-paper.svg) on light. See [CritX branding](#critx-branding) and the shell’s [artwork and font notices](../examples/documentation/newbrand/NOTICE.txt).

## Fonts

The [bilingual example](../examples/site/font-notices.txt) embeds Space Grotesk, Manrope and IBM Plex Mono under the SIL Open Font License 1.1, outside the Apache grant. The linked notices and the example's stylesheet include the copyright and license text.

The reference guide is set in IBM Plex Sans, an unchanged upstream master, and Terminess Nerd Font Mono, under the SIL Open Font License 1.1. The guide ships a subset of Terminess: an OFL Modified Version; its coverage, provenance and fallback records travel beside it, and no Reserved Font Name is used. Their [IBM Plex Sans](../crates/regen-render/src/fonts/ibm-plex-sans-OFL.txt) and [Terminess](../crates/regen-render/src/fonts/terminess-OFL.txt) license files travel with the fonts and the generated guide. Terminess is Terminus patched by Nerd Fonts and carries third-party glyph sets: see the [complete notice bundle](../crates/regen-render/src/fonts/companion-fonts-NOTICES.txt) and the [acquisition record](../crates/regen-render/src/fonts/companion-provenance.json). Reserved font names are Plex, Terminus Font, Terminus (TTF) and Pomicons.

[Space Grotesk](../crates/regen-render/src/fonts/space-grotesk-OFL.txt) and [Exo 2](../crates/regen-render/src/fonts/exo-2-OFL.txt) serve the standalone diagram renderer; [the renderer notice](../crates/regen-render/NOTICE) binds the packaged files.

## Icons and adapted design sources

The lineage component and the documentation shell draw icons and pictograms from the [Carbon Design System](https://github.com/carbon-design-system/carbon), Copyright IBM Corp. 2016, 2023, under Apache-2.0, at release v11.119.0. The geometry is unchanged. The [renderer provenance](../crates/regen-render/src/icons.provenance.json) and [documentation shell provenance](../examples/documentation/carbon/provenance.json) list the upstream paths and SHA-256 digests. The shell uses 19 icons and three pictograms. Carbon and IBM are named to state origin. GitHub’s name and logo identify the repository destination only. No trademark right, sponsorship or endorsement is implied.

Jan Toennemann `<jt@critx.ai>` holds the rights to the etched plate in the [start-page header](../libraries/regen-docs/templates/landing.html). It is not under Apache-2.0.

## Rust dependencies

The product crates declare Apache-2.0, except `regen-render`, which declares `Apache-2.0 AND OFL-1.1` for its code and fonts. Dependencies keep their own licenses when you download them with Cargo or compile them into an executable. The source release includes `Cargo.lock`, the upstream notices in `vendor/` and the supplemental notices in `licenses/`.

[Notice provenance](../licenses/supplemental.json) records each supplemental notice, its upstream commit and its SHA-256 digest. It includes the `AUTHORS` files for [`r-efi`](https://crates.io/crates/r-efi) 5.3.0 and 6.0.0, which state that crate's license terms and attribution. The macOS build also compiles in [`block2`](https://crates.io/crates/block2), [`dispatch2`](https://crates.io/crates/dispatch2), [`objc2`](https://crates.io/crates/objc2) and [`objc2-encode`](https://crates.io/crates/objc2-encode). Their packages declare MIT but ship no license text, so the notices add the project's license declaration and the standard MIT terms. `dispatch2` offers Zlib, Apache-2.0 or MIT; ReGen uses it under MIT.

The collected notices are a best effort and do not certify legal compliance.

## Upstream test suites

ReGen is tested against JSONTestSuite, yaml-test-suite, toml-test, html5lib-tests and the examples of the CommonMark 0.31.2 specification. **The source release, crates and generated starter sites and reports include none of their files.** The repository records where each suite comes from, the exact revision and a SHA-256 digest for every file used. `python3 scripts/materialize_upstream.py` downloads and verifies them on your machine, where they keep their own terms: MIT, and CC-BY-SA-4.0 for the CommonMark specification, Copyright (C) 2014-16 John MacFarlane. The [formats](../crates/regen-formats/tests/upstream/NOTICE) and [HTML](../crates/regen-render/tests/upstream/NOTICE) notices beside the pins give each attribution.

[csv-spectrum](https://github.com/max-mapper/csv-spectrum), by Max Ogden, declares BSD-2-Clause in `package.json`. The repository pins the twelve CSV inputs, their JSON expectations and that declaration; none of the upstream files is distributed here.

The requirements formats pin strictdoc-project/reqif and its tool exports, Sphinx-Needs, Docutils and the SysML v2 Release. None of their files is carried; the [requirements suites notice](../crates/regen-formats/tests/upstream-requirements/NOTICE) gives each licence.

Tests for the XML reader use selected cases from the [W3C XML Conformance Test Suite](https://www.w3.org/XML/Test/), release 20130923, as local test inputs. No suite bytes are distributed. James Clark's XMLTEST notice permits internal use and modification; its redistribution permission is for the unmodified `xmltest.zip`, not individual cases. The Edinburgh cases retain their contributors' terms.

## CritX branding

**Modified copies of ReGen or its documentation must remove or replace every form of the CritX symbol, including the site icons and must not state or imply affiliation with or endorsement by the rights holder.** Including the logo in a modified distribution, reusing it separately, modifying it, or using it as another project's branding requires prior written permission from Jan Toennemann `<jt@critx.ai>`.

These restrictions apply to CritX branding and leave the Apache-2.0 grant for code and documentation as it is. No trademark rights are granted. Uses permitted by applicable law remain unaffected.
