# SPDX-License-Identifier: Apache-2.0
"""Generate text fixtures with the native clients, or compare a writer's output."""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
PG = "pg_dump psql postgres initdb".split()


def environment(cwd, pg=False):
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC')
    if pg:
        host = str(cwd / 'db')
        if len(os.fsencode(host)) > 85 and Path('/proc/self/cwd').exists():
            host = '/proc/self/cwd/db'
        env.update(PGHOST=host, PGUSER='dumpuser', PGDATABASE='postgres', PGCLIENTENCODING='UTF8')
    return env


def run(cmd, *, cwd, data=None, pg=False):
    return subprocess.run(cmd, cwd=cwd, env=environment(cwd, pg), input=data, stdout=subprocess.PIPE,
                          check=True).stdout


@contextmanager
def private_pg(root, timeout=60):
    run(['initdb', '-D', 'db', '-U', 'dumpuser', '-A', 'trust', '--no-locale', '-E', 'UTF8'], cwd=root)
    # Keep the postmaster as a child: pg_ctl can time out before postmaster.pid exists.
    with (root / 'server.log').open('wb') as log, subprocess.Popen(
        ['postgres', '-D', 'db', '-k', '.', '-c', 'listen_addresses='],
        cwd=root, env=environment(root), stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
    ) as server:
        try:
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if server.poll() is not None:
                    raise RuntimeError((root / 'server.log').read_text())
                probe = subprocess.run(['psql', '-XAtqc', 'SELECT 1'], cwd=root,
                                       env=environment(root, pg=True), capture_output=True)
                if probe.returncode == 0:
                    break
                time.sleep(0.05)
            else:
                raise TimeoutError('private PostgreSQL startup timed out')
            yield
        finally:
            server.send_signal(signal.SIGINT)
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(server.pid, signal.SIGKILL)
                server.wait()


def psql(root, sql, db='postgres'):
    return run(['psql', '-X', '-q', '-v', 'ON_ERROR_STOP=1', '-d', db], cwd=root, data=sql, pg=True)


def pgdump(root, db, *options):
    return run(['pg_dump', '--format=plain', '--restrict-key=FixtureOnly', *options, db], cwd=root, pg=True)


def sqlite(root, db, sql):
    return run(['sqlite3', '-batch', '-bail', '-init', os.devnull, db], data=sql, cwd=root)


AWKWARD = "quote' slash\\ \\N \\. tab\t CR\r LF\n CRLF\r\n 🐇" + 'x' * 8192
LITERAL = "'" + AWKWARD.replace("'", "''") + "'"
SQLITE = f'''CREATE TABLE "all types"(id INTEGER NOT NULL, i INT, r REAL, s TEXT, b BLOB, a ANY,
 CONSTRAINT pk PRIMARY KEY (id), CONSTRAINT uq UNIQUE(i)) STRICT, WITHOUT ROWID;
INSERT INTO "all types" VALUES(-9223372036854775808,1,1.25,{LITERAL},X'0009ff','0001');
INSERT INTO "all types" VALUES(9223372036854775807,NULL,NULL,'',X'',NULL);
CREATE TABLE child(ref INTEGER, mixed NUMERIC, opaque, CONSTRAINT fk FOREIGN KEY(ref) REFERENCES "all types"(id) ON DELETE CASCADE);
INSERT INTO child VALUES(NULL,'text',X'00');
CREATE INDEX child_idx ON child(mixed);
CREATE VIEW child_view AS SELECT ref FROM child;
CREATE TABLE 'log'(end INTEGER);
CREATE TRIGGER child_trigger AFTER DELETE ON child BEGIN UPDATE log SET end = 1; INSERT INTO log VALUES(7); END;
CREATE TABLE nul_text(v TEXT);
INSERT INTO nul_text VALUES('before'||char(0)||'after');
CREATE TABLE affinity(r REAL, t TEXT, i INTEGER, n NUMERIC);
INSERT INTO affinity VALUES(5, 5.5, 1.0, ' 5e2 ');
CREATE VIRTUAL TABLE bounds USING rtree(id,lo,hi);
ANALYZE child;
'''.encode()
POSTGRES = f'''CREATE TABLE "all types"(id bigint NOT NULL, b boolean, i2 smallint, i4 integer,
 n numeric(16,4), f4 real, f8 double precision, s text, v character varying(8),
 bin bytea, u uuid, d date, ts timestamp(3) without time zone, tz timestamp with time zone,
 j json, jb jsonb, CONSTRAINT pk PRIMARY KEY(id), CONSTRAINT uq UNIQUE(i4));
INSERT INTO "all types" VALUES(-9223372036854775808,true,-32768,2147483647,-123.4500,
 '-0','Infinity',{LITERAL},'🐇','\\x0009ff','abcdefab-0123-4567-89ab-0123456789ab',
 '1999-12-31','2000-02-29 12:34:56.123','1969-07-20 20:17:40.123456+00',
 '{{ "x":1,"x":2 }}','{{"a":[null,true,1.230,"🐇"]}}');
INSERT INTO "all types"(id,b,s,bin) VALUES(9223372036854775807,false,'','\\x');
CREATE TABLE child(ref bigint, CONSTRAINT fk FOREIGN KEY(ref) REFERENCES "all types"(id) ON DELETE CASCADE);
CREATE INDEX child_idx ON child(ref);
CREATE VIEW child_view AS SELECT ref FROM child;
CREATE SEQUENCE counter; SELECT setval('counter',9);
COMMENT ON TABLE child IS 'child'; GRANT SELECT ON child TO PUBLIC;
CREATE RULE child_actions AS ON DELETE TO "all types" DO ALSO
 (INSERT INTO child VALUES(NULL); INSERT INTO child VALUES(NULL););
CREATE FUNCTION child_actions() RETURNS void LANGUAGE SQL BEGIN ATOMIC
 INSERT INTO child VALUES(NULL); INSERT INTO child VALUES(NULL); END;
CREATE TABLE padded(v character(10));
INSERT INTO padded VALUES('x');
CREATE TABLE numbers(n numeric, j jsonb);
INSERT INTO numbers VALUES(5e2, '[5e2]');
'''.encode()


def generate(root):
    sqlite(root, 'reference', SQLITE)
    (HERE / 'sqlite.sql').write_bytes(sqlite(root, 'reference', b'.dump\n'))
    regressions = {
        'sqlite-numeral-comment.sql': b"""CREATE TABLE t(x INTEGER);
CREATE VIEW v AS SELECT x FROM t LIMIT 10--; INSERT INTO t VALUES(99)
;
""",
        'sqlite-numeral-apostrophe.sql': b"""CREATE TABLE prefs(x INTEGER DEFAULT 10-- the user's cap
);
CREATE TABLE t(x INTEGER);
INSERT INTO t VALUES(41),(42);
""",
    }
    for name, sql in regressions.items():
        (HERE / name).write_bytes(sqlite(root, ':memory:', sql + b'.dump\n'))
    with private_pg(root):
        psql(root, POSTGRES)
        for name, options in [('copy', []), ('inserts', ['--inserts']), ('columns', ['--column-inserts'])]:
            (HERE / f'pg-{name}.sql').write_bytes(pgdump(root, 'postgres', *options))
    versions = [(n, ['sqlite3', '--version']) for n in ('sqlite.sql', *regressions)]
    versions.extend((f'pg-{n}.sql', ['pg_dump', '--version']) for n in ('copy','inserts','columns'))
    (HERE / 'versions.txt').write_bytes(b''.join(name.encode() + b': ' + run(command, cwd=root) for name, command in versions))


def compare(root, engine, written, source_sql=None):
    if engine.startswith('pg-'):
        with private_pg(root):
            psql(root, b'CREATE DATABASE expected; CREATE DATABASE actual;')
            # Select just the carried tables and key constraints, not indexes or ACLs.
            fixture = source_sql.encode() if engine == 'pg-zeros' else (HERE / f'{engine}.sql').read_bytes()
            for db, source in [('expected', fixture), ('actual', written)]:
                psql(root, source, db)
            # Binary COPY observes native values, not the writer's SQL or its parser.
            # information_schema reports effective precision (timestamp and timestamp(6) agree).
            def capture(db):
                if engine == 'pg-zeros':
                    # Binary floats distinguish positive and negative zero at each width.
                    return psql(root, b'COPY (SELECT * FROM zeros ORDER BY id) TO STDOUT (FORMAT binary);', db)
                queries = [
                    """SELECT n.nspname,c.relname,c.relpersistence FROM pg_class c
                    JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public'
                    AND c.relkind='r' AND c.relname != 'padded' ORDER BY 1,2""",
                    """SELECT table_name,column_name,ordinal_position,udt_name,is_nullable,
                    character_maximum_length,numeric_precision,numeric_scale,datetime_precision
                    FROM information_schema.columns WHERE table_schema='public'
                    AND table_name IN ('all types','numbers','child') ORDER BY 1,3""",
                    """SELECT conrelid::regclass::text,conname,pg_get_constraintdef(oid)
                    FROM pg_constraint WHERE conrelid IN ('"all types"'::regclass,'child'::regclass)
                    AND contype IN ('p','u','f') ORDER BY 1,2""",
                    'SELECT * FROM "all types" ORDER BY id',
                    'SELECT * FROM child ORDER BY ref',
                    'SELECT * FROM numbers ORDER BY n',
                ]
                return [psql(root, f'COPY ({q}) TO STDOUT (FORMAT binary);'.encode(), db) for q in queries]
            assert capture('expected') == capture('actual'), 'PostgreSQL table capture differs'
            if engine == 'pg-copy':
                psql(root, b'CREATE DATABASE population;')
                psql(root, POSTGRES, 'population')
                assert capture('population') == capture('actual'), 'PostgreSQL seeded population differs'
    else:
        sqlite(root, 'expected', SQLITE)
        sqlite(root, 'actual', written)
        def capture(db):
            kinds = dict(line.split('|', 1) for line in sqlite(root, db, b"""
                SELECT name,type FROM pragma_table_list WHERE type IN ('table','shadow','virtual')
                AND name NOT GLOB 'sqlite_*' ORDER BY name;""").decode().splitlines())
            query = """.mode quote
SELECT name,wr,strict FROM pragma_table_list WHERE type IN ('table','shadow') AND name NOT GLOB 'sqlite_*' ORDER BY name;
"""
            for table, kind in kinds.items():
                if kind == 'virtual':
                    continue
                # All names in this independent population are fixed by SQLITE above.
                cols = sqlite(root, db, f"SELECT name FROM pragma_table_xinfo('{table}') ORDER BY cid;".encode()).decode().splitlines()
                cells = ','.join(f'typeof("{c}"),hex("{c}")' for c in cols)
                query += f'''SELECT * FROM pragma_table_xinfo('{table}');
SELECT * FROM pragma_foreign_key_list('{table}');
SELECT origin, group_concat(name) FROM (SELECT i.origin, x.name FROM pragma_index_list('{table}') i, pragma_index_info(i.name) x WHERE origin != 'c' ORDER BY i.origin,x.seqno) GROUP BY origin;
SELECT {cells} FROM "{table}" ORDER BY 1,2;
'''
            return kinds, sqlite(root, db, query.encode())
        expected, contents = capture('expected')
        actual, loaded = capture('actual')
        assert expected.pop('bounds') == 'virtual'
        for storage in ('bounds_node', 'bounds_parent', 'bounds_rowid'):
            assert expected[storage] == 'shadow', (storage, expected[storage])
            expected[storage] = 'table'
        assert actual == expected, (actual, expected)
        assert loaded == contents, 'SQLite table capture differs'
        print('SQLite: bounds excluded; bounds_node, bounds_parent, bounds_rowid changed from shadow to table')


if __name__ == '__main__':
    def exit_on_signal(signum, _frame):
        raise SystemExit(128 + signum)

    for sig in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, exit_on_signal)
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('action', choices=['generate', 'pg-copy', 'pg-inserts', 'pg-columns', 'pg-zeros', 'sqlite'])
    ap.add_argument('written', type=Path, nargs='?')
    ap.add_argument('--source-sql', help='original INSERT text for the pg-zeros comparison')
    args = ap.parse_args()
    tools = PG if args.action.startswith('pg-') else ['sqlite3'] if args.action == 'sqlite' else PG + ['sqlite3']
    missing = [t for t in tools if not shutil.which(t)]
    if missing:
        print('not run: missing', ', '.join(missing))
        raise SystemExit(77)
    with tempfile.TemporaryDirectory() as tmp:
        if args.action == 'generate':
            generate(Path(tmp))
        else:
            import sys
            compare(Path(tmp), args.action, args.written.read_bytes() if args.written else sys.stdin.buffer.read(), args.source_sql)
            print(args.action, 'native table comparison passed')
