# Plain SQL dump subset

Run `python3 engines.py generate` in this directory with `TMPDIR` set to a private, writable directory. `engines.py` supplies the exact population and commands, including `initdb`, `postgres`, `psql -X`, `sqlite3 -batch` and `.dump`. The PostgreSQL instance has no TCP listener. The fixed restrict key is for reproducible fixtures only. `versions.txt` binds each file to its emitting client. No live engine is used by the codecs.

| Class | Example from the tool output | Carried |
| --- | --- | --- |
| Ordinary table | `CREATE TABLE public.child (ref bigint);` | Names, columns, native types and parameters, nullability and table flags |
| Key | `ALTER TABLE ONLY public.child ADD CONSTRAINT fk FOREIGN KEY (ref) REFERENCES public."all types"(id) ON DELETE CASCADE;` | Primary, unique and foreign keys; SQLite declares them inside the table |
| Insert | `INSERT INTO child VALUES(NULL,'text',x'00');` | Typed row; PG also writes an explicit column list with `--column-inserts` |
| Copy | `COPY public.child (ref) FROM stdin;` | Tab-separated fields up to the line `\.`; `\N` is null, an empty field is not |
| Session | `PRAGMA foreign_keys=OFF;`, `SET row_security = off;`, `SELECT pg_catalog.set_config('search_path', '', false);` | No |
| PostgreSQL client directive | `\restrict FixtureOnly`, `\unrestrict FixtureOnly`, `\connect dbname` | Counted, not carried. Other backslash commands are refused. SQLite input does not accept backslash commands. |
| Transaction | `BEGIN TRANSACTION;` | No |
| Comment | `-- PostgreSQL database dump`, `COMMENT ON TABLE public.child IS 'child';` | No |
| Owner | `ALTER TABLE public.child OWNER TO dumpuser;` | No |
| Grant | `GRANT SELECT ON TABLE public.child TO PUBLIC;` | No |
| Sequence | `CREATE SEQUENCE public.counter START WITH 1 INCREMENT BY 1 NO MINVALUE NO MAXVALUE CACHE 1;` | No |
| Sequence position | `SELECT pg_catalog.setval('public.counter', 9, true);` | No |
| Index | `CREATE INDEX child_idx ON child(mixed);` | No |
| View | `CREATE VIEW child_view AS SELECT ref FROM child;` | No |
| Trigger | `CREATE TRIGGER child_trigger AFTER DELETE ON child BEGIN UPDATE log SET end = 1; INSERT INTO log VALUES(7); END;` | No |
| Statistics | `ANALYZE sqlite_schema;`, `INSERT INTO sqlite_stat1 ...` | No |
| SQLite virtual table | `INSERT INTO sqlite_schema(...) VALUES(...,'CREATE VIRTUAL TABLE ...');` | The dump includes this definition and lists the storage tables separately as ordinary tables. The snapshot holds the storage tables and their rows, not the virtual table. It cannot be created again beside them because their names are taken. Strict reading refuses a dump that defines a virtual table. |
| Rule | `CREATE RULE ... DO ALSO (INSERT ...; INSERT ...;);` | No |
| Function | `CREATE FUNCTION ... BEGIN ATOMIC INSERT ...; INSERT ...; END;` | No |
| Non-profile table | `CREATE TABLE padded(v character(10));`, `CREATE TABLE m(a integer) PARTITION BY RANGE (a);` | Absent from the snapshot with all its rows. The result names the excluded table, reports its class and counts the rows omitted from COPY and INSERT. |

Profiles are unchanged. PostgreSQL's profile names ordinary relations on 17, not the command stream of a particular `pg_dump` minor. These 18.7 files contain a client restrict pair, `transaction_timeout`, `default_table_access_method`, explicit `ONLY` in key definitions, standard-conforming string literals and hex `bytea`. SQLite's profile names 3.51.3 or a fixed descendant. The 3.54.1 shell preserves source DDL, can add `IF NOT EXISTS`, and uses `unistr(...)` with escaped controls and doubled backslashes. These are observations of the reference versions, not a byte-compatibility claim about older clients.

Use a UTF-8 SQLite database: ReGen writes text containing NUL, CR or LF as a UTF-8 blob cast to text. SQLite 3.54.1 `.dump` truncates TEXT at its first NUL; a reader cannot recover absent bytes. Use a UTF8 PostgreSQL client with standard-conforming strings. An incompatible `SET` or `set_config`, a `RESET` of either setting, or `RESET ALL` stops reading even outside strict mode.

The writer refuses a cell if SQLite affinity would change its storage class, or if PostgreSQL would discard a positive exponent in an unconstrained numeric or JSONB decimal. Unquoted negative zero in a PostgreSQL INSERT loads as positive floating zero, including fractional and exponent spellings; quoted `'-0'` and COPY fields retain their sign.
