# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Init | `regen init --kind site --output DIR` | None: local files |
| Render | `regen render --input DATA.json --template PAGE.html --output DIR` | None: local files |
| Site | `regen site --config SITE.json --output DIR` | None: local files |
| Prepare a private catalog | `regen editor-session --root DIR --report-root public --report regen-site.json --config site.json --json` | None: local files |
| Inspect a fixed guide | `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` | None: local service |
| Draw a graph | `regen graph --input FILE --output DIR` | None: local files |
| Watch | `regen watch --input DATA.json --template PAGE.html --output DIR` | None: local files |
| Develop a Markdown guide | `regen docs-dev --source-root DIR --output NEW_DIR --session ID` | None: local service |
| Documentation | `regen documentation SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE` | None: local files |
