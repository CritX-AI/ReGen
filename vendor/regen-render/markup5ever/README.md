ReGen is published as several crates; this is the library for HTML parser interfaces (a markup5ever fork), not the program. Install the program with `cargo install --locked regen-cli`; see the [installation guide](https://regen.critx.ai/guide/start/#install).

# Markup interfaces

ReGen fork of markup5ever 0.40.0 (MIT OR Apache-2.0). The HTML reader can observe the buffer queue’s byte length without allocating. See `source-provenance/instrumentation.patch` in regen-render 2.1.0.
