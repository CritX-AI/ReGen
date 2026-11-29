# Changelog

## 2.0.0

`cargo install --locked regen-cli` installs the `regen` command with the dependency versions tested for this release.

The release archives for Linux x86_64, Windows x64 and Apple silicon contain the full CLI and support `cargo binstall regen-cli`. The linux/amd64 container `ghcr.io/critx-ai/regen:v2.0.0` contains the Linux archive's executable.

ReGen converts documents, records what each conversion carried or lost, and renders sites, reports and guides. The default CLI creates site and report starters with `regen init`; `regen run` also builds a guide manifest into HTML and plain text. Convert between JSON, YAML and TOML, or between JSON arrays and JSON Lines. Each checked pair names what it carries and refuses; `regen rules`, `regen model` and `regen measure` expose the declarations and the rules exercised by your input. `regen roundtrip` checks reconstructed values or exact bytes for pairs with a declared inverse.

If graph, diagram, site rendering or watch is unavailable, the diagnostic gives the feature to add without disabling the default features.

The default MCP server has ten tools, including `regen_source_index` for locating nodes in the original source bytes. Enable `csv`, `frontmatter`, `html-convert`, `xml` and `xhtml` by name when installing with Cargo. `frontmatter` adds no format to the default build.

The `csv` feature normalizes header-bearing tables, converts them to JSON Lines or JSON arrays, and writes CSV from ordered objects of strings. CSV through JSON Lines restores normalized CSV bytes. Measurement distinguishes the BOM, quote characters, delimiters, record ends and terminal newline. Cells are written unchanged; import untrusted CSV as text to avoid spreadsheet formula evaluation.

`regen requirement-set` imports specifications. ReqIF, reStructuredText with Sphinx-Needs and SysML v2 text use the `reqif`, `rst` and `sysml` features outside the default build. `regen capabilities` lists the operations and format pairs in your build. `sysml-json` reads Systems Modeling API element arrays into the requirements view. A generated array is ReGen's element form of a requirements view. ReGen reads it back; this does not establish that another SysML v2 tool reads it as the same model.

Guide pages can declare the build features their examples need. Live guides serve CSV, JSON Lines and newline-delimited JSON downloads with their media types. Select a line of a continued command to copy the whole command. In the coverage explorer, use Up, an enclosing level or a path segment to return from a nested value.

If a source changes during capture, the refusal names the file. Run the command again after the save or build finishes.

`regen map` reads tool reports using a supplied mapping. The [report mappings](docs/report-mapping.md) cover Clippy JSON streams and SARIF 2.1.0 reports. Bind the files named by SARIF locations, including byte-only locations. Rows keep the reporting tool and result state. The record names each run's line-break rule and identifies the files used for coordinate conversion by SHA-256. JUnit XML needs the `xml` feature: keep reported cases, outcomes and durations, with bound test locations or without positions.

The `html-convert` feature renders CommonMark to HTML with source positions and converts representable HTML fragments back to Markdown. CommonMark passes raw HTML and link destinations through without sanitizing them. If the Markdown is not yours, the result is not safe to open as a page.

The non-default `xml` and `xhtml` features read UTF-8 documents without fetching or applying a DTD. XML exchanges ordered element trees with JSON; the way back writes ReGen's XML normal form, which is neither the original spelling nor W3C Canonical XML. XHTML carries element and attribute vocabulary without validating or executing it.

`--output` replaces a directory. Commands refuse `input_output_overlap` before replacement when the directory contains a supplied source or control file, including a format mapping, needs configuration or loss record.

Markdown guides render email autolinks as mail links. Bare email addresses in reference definitions resolve locally first; missing file-like targets are errors. Use `mailto:` for an explicit mail link.

Site and exploration links do not support `blob:` targets.

TOML grammar parsing enforces the 64-level nesting limit, and Markdown reports reference destinations that extend beyond the source.

With one step, the coverage explorer opens on the comparison of its two files. A longer chain shows file totals and member tiles on its covers, measured shares at its joints and, when you point to or visit a cover, its measured breakdown and contents under the toolbar. Where the record says a value ended at a step, the value stays lit beside the outcome and the rule or reason recorded there. Larger frames show more members or larger tiles. A count beside a travel arrow opens an unshown counterpart. The path, step row and key mark the edges that scroll. Keyboard focus stays with the reader through navigation and selection. Hosts can label the return button, route to a file, container, element, step or question through the [explorer interface](crates/regen-render/README.md#hosting-the-explorer), and store a part to bring the reader back to the same place.

In architecture views without groups, flowcharts, trees, dependency graphs and assurance cases, ReGen reorders boxes within rows to reduce crossing arrows. Grouped architecture views, state machines and data flows keep their group, band or step order. Unless you set an attachment offset, arrows meet each side of a box in the order of the boxes at their other ends.

Assurance cases open as a collapsible argument outline with the evidence beside each solution. Each element type has a colour, glyph and name. Switch to **Diagram** to see the selection in context: a wide frame shows the argument or its supporting branch; an upright frame keeps the selected name at reading size.

Diagrams use the Triadic palette by default; a guide can set its own colors. Diagram Studio opens dark. Its appearance control switches the Studio and its native preview together. A key below a drawing names the component roles it uses, with their symbols and colors. Zoom, Fit and Reset keep their places. The minimap outlines the visible area only when part of the drawing is outside the frame.

Drag a linked diagram label to pan, or tap it to follow its link. Drag the details divider to size the panel or pull it shut. In an assurance case, each relation in the panel names its target and shows its statement on one line. A small control opens the key for special line styles.

See the [2.0.0 release notes](docs/release.md) for supported environments, feature prerequisites and qualification limits.
