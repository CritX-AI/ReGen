# Report captures

| Fixture | Producer | SHA-256 of the captured XML |
| --- | --- | --- |
| `health.xml` | GoogleTest 1.12.1 | `f93c0d64e1eda1d31a02fb10ace5679fa0a0a0c74d351b532447e5398c0b8a0b` |
| `ctest-before.xml` | CTest 4.5.1 | `280b9d1f658072b35e9ef25e69f01044ef4ab139707c708c49b3f4cbb5cffca3` |
| `ctest-after.xml` | CTest 4.5.1 | `f90ae4b957bf4fd01ea66a49a8fc315de9080d0cc9d4a8292d18d62cf95ff0c5` |

The CTest captures cover eight cases. One failed before the correction; all eight passed afterward.

`health.toml` and `health-legacy.json` retain the mapping and findings for `health.xml` from `69dd3a7`. `junit-legacy.toml` is the mapping shipped at `4d7fc45`; `junit-legacy.json` is the compact record for `examples/report-mapping/junit.xml` with `--source counts_cases.py=counts_cases.py`. Neither mapping selects a pass by convention.
