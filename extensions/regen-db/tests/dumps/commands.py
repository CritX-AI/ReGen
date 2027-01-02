# SPDX-License-Identifier: Apache-2.0
"""Exercise the CLI and compare its output with native captures in private databases."""
from contextlib import closing
import decimal
import json
import os
from pathlib import Path
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import engines


def _write_text(self, data, encoding='utf-8', errors=None, newline='\n'):
    """Path.write_text with LF line ends on every platform: sizes and spellings are exact."""
    with self.open('w', encoding=encoding, errors=errors, newline=newline) as f:
        return f.write(data)


Path.write_text = _write_text

PG = '''CREATE TABLE "odd; ' table" ("id\"\";" bigint NOT NULL, b boolean, s smallint, i integer, v varchar(4), t text, n numeric(9,3), stamp timestamptz, u uuid, j jsonb, raw bytea, CONSTRAINT pk PRIMARY KEY ("id\"\";"), CONSTRAINT uq UNIQUE (s));
INSERT INTO "odd; ' table" VALUES (9007199254740992, true, 1, 2, 'v', 'single'' quote; --', '12.340','2001-02-03 04:05:06+00','01234567-89ab-cdef-0123-456789abcdef','{"k":1}','\\x00ff');
CREATE TABLE child(ref bigint, CONSTRAINT fk FOREIGN KEY(ref) REFERENCES "odd; ' table"("id\"\";"));
INSERT INTO child VALUES (9007199254740992);
'''
SQLITE = '''CREATE TABLE "odd; ' table" ("id\"\";" INTEGER PRIMARY KEY, b BLOB, i INT, t TEXT, CONSTRAINT uq UNIQUE(i)) STRICT;
INSERT INTO "odd; ' table" VALUES (9007199254740992,x'00ff',-3,'single'' quote; --');
CREATE TABLE child(ref INT, CONSTRAINT fk FOREIGN KEY(ref) REFERENCES "odd; ' table"("id\"\";")) STRICT;
INSERT INTO child VALUES (9007199254740992);
'''


ROWS_BACK = ('--conversion', 'json-rows-to-sql', '--mapping', 'mapping/result.toml')
PG_RULES = {'int8-to-int', 'boolean-to-int', 'int2-to-int', 'int4-to-int', 'varchar-to-text', 'text-to-text',
            'numeric-to-text', 'instant-to-text', 'uuid-to-text', 'jsonb-to-text', 'bytea-to-blob'}
SQLITE_RULES = {'integer-to-int8', 'blob-to-bytea', 'int-to-int8', 'text-to-text'}
ROWID = 'sql-pg-to-sqlite'
EXPLICIT = 'sql-pg-to-sqlite-explicit-keys'


def check_station(sql: str, declared: str) -> None:
    """Run the same omitted-key insert against the source and the returned dump."""
    with closing(sqlite3.connect(':memory:')) as db:
        db.executescript(sql)
        assert db.execute("SELECT type FROM pragma_table_info('station') WHERE name='id'").fetchone() == (declared,)
        assert db.execute("SELECT id FROM station ORDER BY id").fetchall() == [(1,), (2,)]
        try:
            db.execute("INSERT INTO station(name) VALUES ('Central')")
        except sqlite3.IntegrityError as error:
            assert declared == 'INT' and str(error) == 'NOT NULL constraint failed: station.id', error
        else:
            assert declared == 'INTEGER', sql
            assert db.execute("SELECT id FROM station WHERE name='Central'").fetchone() == (3,)


def run(root, binary, case):
    def cmd(*args, fail=None):
        p = subprocess.run([binary, *args, '--json'], cwd=root, capture_output=True, timeout=600)
        if fail is None:
            assert p.returncode == 0, (args, p.stdout[-3000:], p.stderr[-3000:])
        else:
            messages = [d['message'] for group in json.loads(p.stdout).get('provider_diagnostics', []) for d in group['diagnostics']]
            assert p.returncode and any(fail in text for text in messages), (args, messages)
        return json.loads(p.stdout)

    def convert(src, dst, path, out, *options, fail=None):
        return cmd('convert', '--from', src, '--to', dst, '--input', path, '--output', out, *options, fail=fail)

    def kept(directory, name):
        """A record of a conversion kept with --evidence complete, in its per-unit form."""
        p = subprocess.run([binary, 'evidence', 'read', f'{directory}/regen-evidence.zip', name, '--expand'],
                           cwd=root, capture_output=True, timeout=600, check=True)
        return json.loads(p.stdout)

    if case == 'large':
        value = "owner's note; € " * 33
        quoted = value.replace("'", "''")
        for src, dst, integer in [('sql-pg', 'sql-sqlite', 'bigint'), ('sql-sqlite', 'sql-pg', 'INTEGER')]:
            with (root/'source.sql').open('w', encoding='utf-8') as f:
                for t in range(20):
                    name = f'ledger_{t:02d}'
                    f.write(f'CREATE TABLE {name}(id {integer} PRIMARY KEY, note text);\n')
                    for i in range(80):
                        f.write(f"INSERT INTO {name} VALUES ({i},'{quoted}');\n")
            assert (root/'source.sql').stat().st_size >= 2**20
            kept_record = ('--evidence', 'complete')
            convert(src, 'json', 'source.sql', 'typed', *kept_record)
            convert('json', src, 'typed/result.json', 'same', *kept_record)
            convert(src, dst, 'same/result.sql', 'cross', *kept_record)
            convert(dst, 'json', 'cross/result.sql', 'plain', '--conversion', 'sql-to-json-rows', *kept_record)
            convert(dst, 'toml', 'cross/result.sql', 'mapping', *kept_record)
            convert('json', dst, 'plain/result.json', 'back', *ROWS_BACK, *kept_record)
            assert (root/'back/result.sql').read_bytes() == (root/'cross/result.sql').read_bytes()
            rows = json.loads((root/'plain/result.json').read_bytes())
            assert set(rows) == {f'ledger_{t:02d}' for t in range(20)}
            for table in rows.values():
                assert sorted(table, key=lambda row: row['id']) == [{'id': i, 'note': value} for i in range(80)]
            for directory in ['typed', 'same', 'cross', 'plain', 'mapping', 'back']:
                records = kept(directory, 'format-dispositions.json')
                assert len(records) == 1 and records[0]['unit']['universe'] == 'source_bytes'
                assert records[0]['disposition'] == 'unknown'
                edges = kept(directory, 'format-provenance.json')['edges']
                assert len(edges) == 1 and edges[0]['output']['unit']['universe'] == 'source_bytes'
        return

    if case == 'application':
        application(root, convert)
        return
    if case == 'capacity':
        capacity(root, binary, convert)
        return
    if case == 'limits':
        limits(root, binary, convert)
        return
    if case == 'memory':
        memory(root, binary)
        return
    if case == 'interrupt':
        interrupt(root, binary)
        return
    for source, original, target in [('sql-pg', PG, 'sql-sqlite'), ('sql-sqlite', SQLITE, 'sql-pg')]:
        if case == 'postgres' and target != 'sql-pg' or case == 'sqlite' and target != 'sql-sqlite':
            continue
        (root/'source.sql').write_text(original)
        typed = convert(source, 'json', 'source.sql', 'typed')
        assert typed['convenience']['sql']['plain_rows'] == {
            'to': 'json', 'conversion': 'sql-to-json-rows',
            'mapping': {'to': 'toml', 'conversion': 'sql-to-toml-mapping'}}, typed
        document = json.loads((root/'typed/result.json').read_bytes())
        assert document['format'] == 'regen.db.typed-dump/1' and document['basis'] == {
            'source': 'dump_text', 'format': source, 'reader': 'regen', 'consistency': 'not_observed'}, document
        assert (root/'typed/result.json').read_bytes() == json.dumps(
            document, sort_keys=True, separators=(',', ':'), ensure_ascii=False).encode() + b'\n'
        convert('json', source, 'typed/result.json', 'same')
        convert(source, 'json', 'same/result.sql', 'again')
        assert (root/'typed/result.json').read_bytes() == (root/'again/result.json').read_bytes()
        report = convert(source, target, 'source.sql', 'cross')['convenience']['sql']
        tables = {entry['table']['id']: entry['type_rules']
                  for entry in cmd('rules', '--from', source, '--to', target)['tables']}
        table = tables[ROWID if source == 'sql-pg' else 'sql-sqlite-to-pg']
        assert set(report['rules']) <= {rule['id'] for rule in table}, report
        assert set(report['rules']) == (PG_RULES if source == 'sql-pg' else SQLITE_RULES), report
        assert sum(report['rules'].values()) == (12 if source == 'sql-pg' else 5), report
        convert(target, 'json', 'cross/result.sql', 'plain', '--conversion', 'sql-to-json-rows')
        convert(target, 'toml', 'cross/result.sql', 'mapping')
        rows = json.loads((root/'plain/result.json').read_bytes())
        row = rows["odd; ' table"][0]
        assert row['id";'] == '9007199254740992' and row['t'] == "single' quote; --", row
        assert row.get('raw', row.get('b')) == 'AP8=', row
        if source == 'sql-pg':
            mapped = {rule['from']: rule['to'] for rule in table}
            assert all(mapped[t] == 'INTEGER' for t in ('int2', 'int4', 'int8')), mapped
            assert mapped['bool'] == 'INT', mapped
            explicit = {rule['from']: rule['to'] for rule in tables[EXPLICIT]}
            assert explicit == dict(mapped, int2='INT', int4='INT', int8='INT'), explicit
            assert row['b'] == 1 and row['n'] == '12.340' and row['stamp'] == '2001-02-03T04:05:06.000000Z' and json.loads(row['j']) == {'k':1}, row
        else:
            losses = {rule['id']: rule['loss'] for rule in table}
            assert 'non-rowid explicit key' in losses['int-to-int8']
            assert 'rowid generation' in losses['integer-to-int8']
        convert('json', target, 'plain/result.json', 'back', *ROWS_BACK)
        assert (root/'cross/result.sql').read_bytes() == (root/'back/result.sql').read_bytes()
        if case == 'commands':
            # The mapping goes with json-rows-to-sql and nowhere else; --config is not an option.
            for options in [('--mapping', 'mapping/result.toml'), ('--conversion', 'json-rows-to-sql'),
                            ('--config', 'mapping/result.toml')]:
                p = subprocess.run([binary, 'convert', '--from', 'json', '--to', target, '--input',
                                    'plain/result.json', '--output', 'refused', *options], cwd=root,
                                   capture_output=True, text=True)
                assert p.returncode == 2 and not (root/'refused').exists(), (options, p.stderr)
            convert(target,target,'back/result.sql','normalized')
            assert (root/'normalized/result.sql').read_bytes() == (root/'back/result.sql').read_bytes()
            for k, v in [('unknown', 0), ('id";', None), ('id";', False)]:
                changed = dict(row); changed[k] = v
                if v is None:
                    del changed[k]
                (root/'bad.json').write_text(json.dumps({**rows, "odd; ' table":[changed]}))
                convert('json',target,'bad.json','rejected',*ROWS_BACK,fail=f'row 0 column {k}')
                assert not (root/'rejected').exists()
            continue
        for label in ('cross', 'back'):
            sql = (root/label/'result.sql').read_bytes()
            if case == 'sqlite':
                engines.sqlite(root,label+'.db',sql)
                captured = engines.sqlite(root,label+'.db',b'.dump\n')
            else:
                dbroot=root/('db-'+label); dbroot.mkdir()
                with engines.private_pg(dbroot):
                    engines.psql(dbroot,sql)
                    captured=engines.pgdump(dbroot,'postgres','--no-owner','--no-acl')
            (root/'native.sql').write_bytes(captured)
            convert(target,'json','native.sql','native')
            convert(target,'json',label+'/result.sql','before')
            assert (root/'native/result.json').read_bytes() == (root/'before/result.json').read_bytes(), label
    if case == 'commands':
        (root/'source.sql').write_text('CREATE TABLE kept(v bigint); CREATE TABLE padded(v character(9)); INSERT INTO padded VALUES (\'skip\');')
        report=convert('sql-pg','json','source.sql','out')['convenience']['sql']
        assert report['excluded']==[{'schema':'public','table':'padded','class':'unsupported_type','rows':1}], report
        assert report['omitted']=={'table':1,'insert':1},report
        human = subprocess.run([binary, 'convert', '--from', 'sql-pg', '--to', 'sql-sqlite',
                                '--input','source.sql','--output','human','--evidence','complete'], cwd=root, capture_output=True,
                               check=True, text=True).stdout
        for detail in ['Installed human/result.sql', 'Excluded "public"."padded": "unsupported_type", rows: 1',
                       'Omitted statements and clauses:', 'table 1', 'insert 1', 'Rules used: int8-to-int 0', '--strict refuses']:
            assert detail in human, human
        records = kept('human', 'format-dispositions.json')
        assert not any(r['disposition'] == 'mapped' or 'CommonMark' in r['reason'] for r in records)
        convert('sql-pg','json','source.sql','strict','--strict',fail='table')
        # A value without a destination value, and a schema object without a rule, name the
        # formats, the table, the row and column or type, and the next step.
        (root/'source.sql').write_text("CREATE TABLE t(v double precision); INSERT INTO t VALUES ('NaN');")
        convert('sql-pg','sql-sqlite','source.sql','missing',
                fail='sql-pg to sql-sqlite, table t: row 0 column v under float8-to-real')
        (root/'source.sql').write_text('CREATE SCHEMA s; CREATE TABLE s.t(v bigint);')
        convert('sql-pg','sql-sqlite','source.sql','missing',
                fail='non-default namespace; convert to plain rows (--conversion sql-to-json-rows)')
        capabilities = cmd('capabilities')
        assert {'role': 'sql-tables', 'cli': '--mapping', 'mcp': 'mapping',
                'conversion': 'json-rows-to-sql'} in capabilities['resources'], capabilities['resources']
        modes = [c['mode'] for c in capabilities['conversions']
                 if (c['from'], c['to']) == ('sql-pg', 'sql-sqlite')]
        assert modes == [ROWID, EXPLICIT], modes
        for declared, mode, flags in [('INTEGER', ROWID, ()), ('INT', EXPLICIT, ('--conversion', EXPLICIT))]:
            station = (f"CREATE TABLE station(id {declared} NOT NULL, name TEXT NOT NULL, PRIMARY KEY(id)) STRICT;\n"
                       "INSERT INTO station VALUES (1,'A');\nINSERT INTO station VALUES (2,'B');\n")
            check_station(station, declared)
            (root/'station.sql').write_text(station)
            pg = convert('sql-sqlite', 'sql-pg', 'station.sql', 'pg')
            assert pg['convenience']['sql']['omitted'] == {'strict_table': 1}, pg
            back = convert('sql-pg', 'sql-sqlite', 'pg/result.sql', 'station', '--strict', *flags)
            assert back['convenience']['conversion'] == mode, back
            check_station((root/'station/result.sql').read_text(), declared)
        clauses_keys_and_names(root, convert, binary)


LATE_KEYS = '''CREATE TABLE public.child (id integer NOT NULL, parent_id integer, pa integer, pb integer);
CREATE TABLE public.parent (id integer, code text NOT NULL);
CREATE TABLE public.pair (a integer NOT NULL, b integer NOT NULL);
COPY public.parent (id, code) FROM stdin;
1\tone
2\ttwo
\\.
INSERT INTO public.pair VALUES (1, 1);
INSERT INTO public.child VALUES (10, 1, 1, 1), (11, NULL, NULL, NULL);
ALTER TABLE ONLY public.parent ADD CONSTRAINT parent_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.parent ADD CONSTRAINT parent_code_key UNIQUE (code);
ALTER TABLE ONLY public.pair ADD CONSTRAINT pair_pkey PRIMARY KEY (a, b);
ALTER TABLE ONLY public.child ADD CONSTRAINT child_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.child ADD CONSTRAINT child_parent_fkey FOREIGN KEY (parent_id) REFERENCES public.parent(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.child ADD CONSTRAINT child_pair_fkey FOREIGN KEY (pa, pb) REFERENCES public.pair(a, b) ON UPDATE CASCADE ON DELETE SET NULL;
'''


def clauses_keys_and_names(root, convert, binary):
    """Keys declared after the rows, strict refusal of each clause class on its own, a named
    inline default, read-back of a mapping's own namespaces, a tagged value the other engine
    cannot take, and the smallest exponent."""
    # Keys added after the data (pg_dump's order) arrive at the destination.
    (root/'late.sql').write_text(LATE_KEYS)
    convert('sql-pg', 'sql-sqlite', 'late.sql', 'late-sqlite')
    written = (root/'late-sqlite/result.sql').read_text()
    for key in ['CONSTRAINT "parent_pkey" PRIMARY KEY ("id")', 'CONSTRAINT "parent_code_key" UNIQUE ("code")',
                'CONSTRAINT "child_pkey" PRIMARY KEY ("id")', 'CONSTRAINT "pair_pkey" PRIMARY KEY ("a", "b")',
                'CONSTRAINT "child_parent_fkey" FOREIGN KEY ("parent_id") REFERENCES "parent" ("id")',
                'CONSTRAINT "child_pair_fkey" FOREIGN KEY ("pa", "pb") REFERENCES "pair" ("a", "b")',
                'CREATE TABLE "parent" ("id" "INTEGER" NOT NULL']:
        assert key in written, (key, written)
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("PRAGMA foreign_keys = ON")
        assert db.execute("PRAGMA foreign_keys").fetchone() == (1,)
        db.executescript(written)
        assert db.execute("PRAGMA foreign_key_check").fetchall() == []
        assert db.execute("SELECT id FROM child ORDER BY id").fetchall() == [(10,), (11,)]
        db.execute("INSERT INTO parent(code) VALUES ('three')")
        assert db.execute("SELECT id FROM parent WHERE code = 'three'").fetchall() == [(3,)]
    convert('sql-sqlite', 'sql-pg', 'late-sqlite/result.sql', 'late-pg')
    written = (root/'late-pg/result.sql').read_text()
    for key in ['"parent_pkey" PRIMARY KEY ("id")', '"parent_code_key" UNIQUE ("code")', '"child_pkey" PRIMARY KEY ("id")',
                '"pair_pkey" PRIMARY KEY ("a", "b")',
                '"child_parent_fkey" FOREIGN KEY ("parent_id") REFERENCES "public"."parent" ("id")',
                '"child_pair_fkey" FOREIGN KEY ("pa", "pb") REFERENCES "public"."pair" ("a", "b")']:
        assert key in written, (key, written)
    # A foreign key whose two sides differ in type after the rules is omitted and counted,
    # in either direction, and refused under --strict.
    for src, dst, sql in [
        ('sql-sqlite', 'sql-pg', "CREATE TABLE p(k TEXT PRIMARY KEY NOT NULL);\nINSERT INTO p VALUES('1');\n"
         "CREATE TABLE c(id INTEGER PRIMARY KEY, r INTEGER REFERENCES p(k) ON DELETE CASCADE);\nINSERT INTO c VALUES(1,1);\n"),
        ('sql-pg', 'sql-sqlite', 'CREATE TABLE p(k numeric PRIMARY KEY);\nINSERT INTO p VALUES (1);\n'
         'CREATE TABLE c(r integer REFERENCES p(k));\nINSERT INTO c VALUES (1);\n'),
    ]:
        (root/'fk.sql').write_text(sql)
        report = convert(src, dst, 'fk.sql', 'fk-out')['convenience']['sql']
        assert report['omitted'] == {'foreign_key': 1}, report
        assert 'FOREIGN KEY' not in (root/'fk-out/result.sql').read_text()
        convert(src, dst, 'fk.sql', 'fk-strict', '--strict', fail='strict dump reading refuses foreign_key')
        shutil.rmtree(str(root/'fk-out'), ignore_errors=True)
    # A foreign key to a table that is not carried, or to columns without a carried key, is
    # omitted and counted with what made it so.
    for sql, omitted in [
        ('CREATE TABLE p(id integer PRIMARY KEY, x character(3));\nCREATE TABLE c(r integer REFERENCES p(id));\n',
         {'table': 1, 'foreign_key': 1}),
        ('CREATE TABLE p(id integer);\nCREATE UNIQUE INDEX pi ON p(id);\nCREATE TABLE c(r integer);\n'
         'ALTER TABLE ONLY c ADD CONSTRAINT f FOREIGN KEY (r) REFERENCES p(id);\n', {'index': 1, 'foreign_key': 1}),
    ]:
        (root/'fk.sql').write_text(sql)
        report = convert('sql-pg', 'sql-pg', 'fk.sql', 'fk-out')['convenience']['sql']
        assert report['omitted'] == omitted, report
        shutil.rmtree(str(root/'fk-out'), ignore_errors=True)
    # A primary key added after the rows to a column not declared NOT NULL makes the column
    # NOT NULL, as PostgreSQL does.
    (root/'late-null.sql').write_text('CREATE TABLE public.t (id integer);\nINSERT INTO public.t VALUES (1);\n'
                                      'ALTER TABLE ONLY public.t ADD CONSTRAINT t_pkey PRIMARY KEY (id);\n')
    convert('sql-pg', 'sql-pg', 'late-null.sql', 'late-null')
    assert '"id" int4 NOT NULL' in (root/'late-null/result.sql').read_text()
    statements(root, convert)
    spellings(root, binary)
    # Rows are carried as inserted: a NULL that a later DELETE would remove stays, and the
    # later primary key makes its column NOT NULL, so the conversion refuses it by name.
    (root/'late-null.sql').write_text('CREATE TABLE t(id integer);\nINSERT INTO t VALUES (NULL);\n'
                                      'DELETE FROM t WHERE id IS NULL;\nALTER TABLE ONLY t ADD CONSTRAINT pk PRIMARY KEY (id);\n')
    for dst in ['json', 'sql-pg', 'sql-sqlite']:
        convert('sql-pg', dst, 'late-null.sql', 'late-null-out', fail='table t row 0 column id: NULL in a column that a later key makes NOT NULL')
    # A SQLite primary key that is not an integer and not declared NOT NULL is NOT NULL in
    # PostgreSQL; a NULL in it is refused with its table, row and column.
    (root/'text-key.sql').write_text("CREATE TABLE p(k TEXT PRIMARY KEY);\nINSERT INTO p VALUES('a');\n")
    convert('sql-sqlite', 'sql-pg', 'text-key.sql', 'text-key')
    assert '"k" text NOT NULL' in (root/'text-key/result.sql').read_text()
    (root/'text-key.sql').write_text("CREATE TABLE p(k TEXT PRIMARY KEY);\nINSERT INTO p VALUES(NULL);\n")
    convert('sql-sqlite', 'sql-pg', 'text-key.sql', 'text-key-null', fail='row 0 column k: NULL in destination key')
    # The encoded-row limit holds for the row as read and as written, by the same refusal.
    # As read: each JSONB null is a tagged object in the PostgreSQL row, compact SQLite text after.
    cell = '[' + ','.join(['null'] * 1000) + ',"' + 'x' * 4_185_000 + '"]'
    (root/'wide.sql').write_text(f'CREATE TABLE t(a jsonb, b jsonb);\nCOPY t (a, b) FROM stdin;\n{cell}\t{cell}\n\\.\n')
    for dst in ['sql-sqlite', 'sql-pg']:
        convert('sql-pg', dst, 'wide.sql', 'wide-out', fail='table t row 0: encoded bytes of one row above 8388608 bytes')
    (root/'wide.sql').unlink()
    # As written: a SQLite row that fits, whose PostgreSQL form, numeric for its NUMERIC
    # columns, is larger than the limit.
    numeric = 254
    sqlite_cells = [{'t': 'int', 'v': '7'}] * numeric
    pg_cells = [{'c': '7', 'e': 0, 't': 'decimal'}] * numeric
    size = lambda cells, n: len(json.dumps([{'t': 'text', 'v': 'x' * n}] * 2 + cells, separators=(',', ':'))) + 1
    n = (8 * MIB - size(sqlite_cells, 0)) // 2
    assert size(sqlite_cells, n) <= 8 * MIB < size(pg_cells, n), (size(sqlite_cells, n), size(pg_cells, n))
    columns = ', '.join(['a TEXT', 'b TEXT'] + [f'n{i} NUMERIC' for i in range(numeric)])
    (root/'grow.sql').write_text(f'CREATE TABLE t({columns});\nINSERT INTO t VALUES (' + ', '.join(["'" + 'x' * n + "'"] * 2 + ['7'] * numeric) + ');\n')
    convert('sql-sqlite', 'sql-sqlite', 'grow.sql', 'grow-same')
    convert('sql-sqlite', 'sql-pg', 'grow.sql', 'grow-pg', fail='encoded bytes of one row above 8388608 bytes')
    (root/'grow.sql').unlink()
    shutil.rmtree(root/'grow-same', ignore_errors=True)
    # --strict refuses each clause by its class, on an input without an earlier omission.
    for engine, sql, cls in [
        ('sql-pg', 'CREATE TABLE t(v integer DEFAULT 1);', 'default_clause'),
        ('sql-pg', 'CREATE TABLE t(v integer CONSTRAINT d DEFAULT 1);', 'default_clause'),
        ('sql-pg', 'CREATE TABLE t(v integer CHECK (v > 0));', 'check_clause'),
        ('sql-pg', 'CREATE TABLE t(v integer CONSTRAINT c CHECK (v > 0));', 'check_clause'),
        ('sql-sqlite', 'CREATE TABLE t(v INTEGER DEFAULT 1);', 'default_clause'),
        ('sql-sqlite', 'CREATE TABLE t(v INTEGER CONSTRAINT d DEFAULT 1);', 'default_clause'),
        ('sql-sqlite', 'CREATE TABLE t(v INTEGER CHECK (v > 0));', 'check_clause'),
        ('sql-sqlite', 'CREATE TABLE t(v INTEGER CONSTRAINT c CHECK (v > 0));', 'check_clause'),
    ]:
        (root/'clause.sql').write_text(sql + '\n')
        report = convert(engine, engine, 'clause.sql', 'clause-lenient')['convenience']['sql']
        assert report['omitted'] == {cls: 1}, (sql, report)
        convert(engine, engine, 'clause.sql', 'clause-strict', '--strict', fail=f'strict dump reading refuses {cls}')
        for directory in ['clause-lenient']:
            shutil.rmtree(str(root/directory), ignore_errors=True)
    # A named inline default keeps the table, its rows and its key.
    (root/'named.sql').write_text("CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT CONSTRAINT d DEFAULT 'x');\n"
                                  "INSERT INTO t VALUES (1,'kept');\n")
    report = convert('sql-sqlite', 'sql-sqlite', 'named.sql', 'named')['convenience']['sql']
    assert report['omitted'] == {'default_clause': 1} and report['excluded'] == [], report
    written = (root/'named/result.sql').read_text()
    assert 'PRIMARY KEY ("id")' in written and "(1, 'kept')" in written, written
    # A mapping names its engine; read by that engine, schema main stays main beside public.
    (root/'two.sql').write_text('CREATE SCHEMA main;\nCREATE TABLE main.t(v integer);\nCREATE TABLE public.t(v integer);\n'
                                'INSERT INTO main.t VALUES (1);\nINSERT INTO public.t VALUES (2);\n')
    convert('sql-pg', 'json', 'two.sql', 'two-rows', '--conversion', 'sql-to-json-rows')
    convert('sql-pg', 'toml', 'two.sql', 'two-map')
    assert (root/'two-map/result.toml').read_text().startswith('engine = "postgresql"\n'), (root/'two-map/result.toml').read_text()
    report = convert('json', 'sql-pg', 'two-rows/result.json', 'two-back', '--conversion', 'json-rows-to-sql',
                     '--mapping', 'two-map/result.toml')['convenience']['sql']
    assert report.get('mapping_ignored', []) == [], report
    convert('sql-pg', 'sql-pg', 'two.sql', 'two-same')
    assert (root/'two-back/result.sql').read_bytes() == (root/'two-same/result.sql').read_bytes()
    # The same mapping read for SQLite exchanges the default namespace and says so.
    (root/'main.sql').write_text('CREATE TABLE public.t(v integer);\nINSERT INTO public.t VALUES (2);\n')
    convert('sql-pg', 'json', 'main.sql', 'main-rows', '--conversion', 'sql-to-json-rows')
    convert('sql-pg', 'toml', 'main.sql', 'main-map')
    (root/'main-map.toml').write_text((root/'main-map/result.toml').read_text().replace('type = "int4"', 'type = "INTEGER"'))
    report = convert('json', 'sql-sqlite', 'main-rows/result.json', 'main-back', '--conversion', 'json-rows-to-sql',
                     '--mapping', 'main-map.toml')['convenience']['sql']
    assert 'table t: schema public (PostgreSQL\'s) becomes main' in report['mapping_ignored'], report
    # A tagged SQLite value the PostgreSQL column type cannot take names the edit.
    (root/'blob.sql').write_text("CREATE TABLE t(v TEXT);\nINSERT INTO t VALUES ('ordinary'),(X'61');\n")
    convert('sql-sqlite', 'json', 'blob.sql', 'blob-rows', '--conversion', 'sql-to-json-rows')
    convert('sql-sqlite', 'toml', 'blob.sql', 'blob-map')
    (root/'blob-map.toml').write_text((root/'blob-map/result.toml').read_text().replace('type = "TEXT"', 'type = "text"'))
    convert('json', 'sql-pg', 'blob-rows/result.json', 'blob-pg', '--conversion', 'json-rows-to-sql', '--mapping',
            'blob-map.toml', fail='table t row 0 column v: the SQLite bytes value {"bytes": ...} is not a PostgreSQL '
            'text value; replace the object in the plain rows by a value of type text')
    rows = json.loads((root/'blob-rows/result.json').read_text())
    assert rows == {'t': [{'v': {'bytes': 'YQ=='}}, {'v': 'ordinary'}]}, rows
    rows['t'][0]['v'] = 'a'
    (root/'blob-edited.json').write_text(json.dumps(rows))
    convert('json', 'sql-pg', 'blob-edited.json', 'blob-edited', '--conversion', 'json-rows-to-sql', '--mapping', 'blob-map.toml')
    # The smallest exponent is refused with PostgreSQL's numeric range, from a dump and from the typed form.
    rng = 'a PostgreSQL numeric has at most 131072 digits before the point and 16383 after it'
    (root/'exponent.sql').write_text('CREATE TABLE t(v numeric);\nINSERT INTO t VALUES (1e-9223372036854775808);\n')
    convert('sql-pg', 'json', 'exponent.sql', 'exponent', fail='table t row 0 column v: ' + rng)
    (root/'one.sql').write_text('CREATE TABLE t(v numeric);\nINSERT INTO t VALUES (1);\n')
    convert('sql-pg', 'json', 'one.sql', 'one')
    typed = (root/'one/result.json').read_text()
    assert '"c":"1","e":0' in typed, typed
    (root/'exponent.json').write_text(typed.replace('"c":"1","e":0', '"c":"1","e":-9223372036854775808'))
    convert('json', 'sql-pg', 'exponent.json', 'exponent-typed', fail=rng)


def copy_lines(sql):
    """The data lines of every COPY block of a written PostgreSQL dump."""
    lines, inside = [], False
    for line in sql.decode().split('\n'):
        if line.startswith('COPY '):
            inside = True
        elif line == '\\.':
            inside = False
        elif inside:
            lines.append(line)
    return lines


def capacity(root, binary, convert):
    """What the command writes under a capacity reads back under it, and a refusal names the
    dimension, its maximum and what must change."""
    for size_name in ['bounded', 'large']:
        at = ('--capacity', size_name)
        def back(src, name, *options):
            convert(src, 'json', name + '.sql', f'{name}-rows-{size_name}', '--conversion', 'sql-to-json-rows', *at, *options)
            convert(src, 'toml', name + '.sql', f'{name}-map-{size_name}', *at, *options)
            convert('json', src, f'{name}-rows-{size_name}/result.json', f'{name}-back-{size_name}', '--conversion',
                    'json-rows-to-sql', '--mapping', f'{name}-map-{size_name}/result.toml', *at)
            convert(src, src, name + '.sql', f'{name}-same-{size_name}', *at, *options)
            assert (root/f'{name}-back-{size_name}/result.sql').read_bytes() == (root/f'{name}-same-{size_name}/result.sql').read_bytes(), name
        # Counterexample 1: plain rows one byte above 4 MiB, one table, one column, one value.
        size = 2**22 + 1 - len(b'{"t":[{"v":""}]}\n')
        (root/'boundary.sql').write_text("CREATE TABLE t(v text); INSERT INTO t VALUES('" + 'x' * size + "');\n")
        back('sql-pg', 'boundary')
        assert (root/f'boundary-rows-{size_name}/result.json').stat().st_size == 2**22 + 1
        # Counterexample 2: 384,008 bytes of plain rows from 48,000 integer zeros; every row survives.
        (root/'dense.sql').write_bytes(b'CREATE TABLE t(v integer);\nCOPY t(v) FROM stdin;\n' + b'0\n' * 48000 + b'\\.\n')
        back('sql-pg', 'dense')
        assert (root/f'dense-rows-{size_name}/result.json').stat().st_size == 384008
        assert copy_lines((root/f'dense-back-{size_name}/result.sql').read_bytes()) == ['0'] * 48000
        convert('sql-pg', 'json', 'dense.sql', f'dtyped-{size_name}', *at)
        convert('json', 'sql-pg', f'dtyped-{size_name}/result.json', f'dtback-{size_name}', *at)
        assert copy_lines((root/f'dtback-{size_name}/result.sql').read_bytes()) == ['0'] * 48000
        # The reviewer's first case: four rows of 1 MiB of tabs, whose typed form is three
        # times their plain form; plain rows go back to the dump without the typed form.
        tabs = '\\t' * (1 << 20)
        (root/'tabs.sql').write_text('CREATE TABLE t(id integer, v text);\nCOPY t(id, v) FROM stdin;\n'
                                     + ''.join(f'{i}\t{tabs}\n' for i in range(4)) + '\\.\n')
        back('sql-pg', 'tabs')
        assert len(copy_lines((root/f'tabs-back-{size_name}/result.sql').read_bytes())) == 4
        # The reviewer's second case: 80,000 small binary values in a SQLite TEXT column; the
        # generated mapping does not grow with them.
        with (root/'blobs.sql').open('w', newline='\n') as f:
            f.write('CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT);\n')
            for i in range(80000):
                f.write(f"INSERT INTO t VALUES({i},X'{i % 256:02x}');\n")
        back('sql-sqlite', 'blobs')
        assert (root/f'blobs-map-{size_name}/result.toml').stat().st_size < 1024
        assert b'INSERT' in (root/f'blobs-back-{size_name}/result.sql').read_bytes()
        assert (root/f'blobs-back-{size_name}/result.sql').read_bytes().count(b'INSERT INTO') == 80000
    # A value above the bounded decoded-cell limit is refused where it is read, naming the
    # dimension, its maximum and the larger capacity, without a records hint; it converts
    # under that capacity.
    (root/'cell.sql').write_text("CREATE TABLE t(v text); INSERT INTO t VALUES('" + 'y' * (2**22 + 1) + "');\n")
    p = subprocess.run([binary, 'convert', '--from', 'sql-pg', '--to', 'json', '--input', 'cell.sql',
                        '--output', 'cell-bounded', '--json'], cwd=root, capture_output=True, text=True)
    expected = ('SQL dump conversion: table t row 0 column v: decoded bytes of one cell above 4194304 bytes (4 MiB) '
                'under --capacity bounded; this value must be shorter; --capacity large (MCP: capacity large) '
                'allows 16777216 bytes (16 MiB) for this limit')
    assert p.returncode == 5, p.stdout[-2000:]
    messages = [d['message'] for g in json.loads(p.stdout).get('provider_diagnostics', []) for d in g['diagnostics']]
    assert any(m.endswith(expected.split(': ', 1)[1]) and 'table t row 0 column v' in m for m in messages), messages
    assert '--records' not in p.stdout + p.stderr and '--mode quick' not in p.stdout + p.stderr, p.stdout[-2000:]
    convert('sql-pg', 'json', 'cell.sql', 'cell-large', '--capacity', 'large')
    # A BLOB of exactly the bounded cell limit is admitted: base64 padding is not counted.
    (root/'blob.sql').write_text("CREATE TABLE t(v BLOB);\nINSERT INTO t VALUES(X'" + '00' * (2**22) + "');\n")
    convert('sql-sqlite', 'sql-sqlite', 'blob.sql', 'blob-exact')
    (root/'blob.sql').write_text("CREATE TABLE t(v BLOB);\nINSERT INTO t VALUES(X'" + '00' * (2**22 + 1) + "');\n")
    convert('sql-sqlite', 'sql-sqlite', 'blob.sql', 'blob-past', fail='decoded bytes of one cell above 4194304 bytes')
    # Plain SQL streams past the retained-input ceiling; evidence still holds its input.
    head = b'CREATE TABLE t(v text);\nCOPY t (v) FROM stdin;\n'
    tail = b'\\.\n'
    line = b'x' * 1023 + b'\n'
    body = line * ((2**24 - len(head) - len(tail)) // len(line))
    body += b'y' * (2**24 - len(head) - len(tail) - len(body) - 1) + b'\n'
    (root/'input.sql').write_bytes(head + body + tail)
    assert (root/'input.sql').stat().st_size == 2**24
    convert('sql-pg', 'toml', 'input.sql', 'input-exact')
    (root/'input.sql').write_bytes(head + body[:-1] + b'y\n' + tail)
    assert (root/'input.sql').stat().st_size == 2**24 + 1
    convert('sql-pg', 'toml', 'input.sql', 'input-streamed')
    assert (root/'input-exact/result.toml').read_bytes() == (root/'input-streamed/result.toml').read_bytes()
    p = subprocess.run([binary, 'convert', '--from', 'sql-pg', '--to', 'toml', '--input', 'input.sql',
                        '--output', 'input-past', '--evidence', 'summary', '--json'], cwd=root, capture_output=True, text=True)
    assert p.returncode == 5 and ('SQL dump conversion: input file bytes above 16777216 bytes (16 MiB) under --capacity bounded; '
                                  'split the input into smaller files') in p.stdout, p.stdout[-1500:]
    # The staging directory is gone after every run.
    # The host retains its lock file, never the private stage or a payload.
    residue = [p for p in root.glob('.regen-stage-*') if not (p.is_file() and p.name.endswith('.copies.lock'))]
    assert not residue, residue


# Every statement and clause form the reader consumes, one input each, with what it does:
# carried (nothing omitted), or the omitted classes counted. 'other' also names keywords.
BASE_PG = 'CREATE TABLE t(id integer NOT NULL);\n'
BASE_SQLITE = 'CREATE TABLE t(id INTEGER NOT NULL);\n'
STATEMENTS = [
    ('sql-pg', 'CREATE TABLE t(id integer NOT NULL, v text, CONSTRAINT k PRIMARY KEY (id));', {}),
    ('sql-pg', 'CREATE UNLOGGED TABLE t(id integer);', {}),
    ('sql-pg', 'CREATE TABLE t(v integer DEFAULT 1);', {'default_clause': 1}),
    ('sql-pg', 'CREATE TABLE t(v integer CONSTRAINT d DEFAULT 1);', {'default_clause': 1}),
    ('sql-pg', 'CREATE TABLE t(v integer CHECK (v > 0));', {'check_clause': 1}),
    ('sql-pg', 'CREATE TABLE t(v integer, CONSTRAINT c CHECK (v > 0));', {'check_clause': 1}),
    ('sql-pg', 'CREATE TABLE t(v character(3));', {'table': 1}),
    ('sql-pg', 'CREATE TABLE t(v integer) PARTITION BY RANGE (v);', {'table': 1}),
    ('sql-pg', 'CREATE SCHEMA s;\nCREATE TABLE s.t(v integer);', {}),
    ('sql-pg', 'CREATE SCHEMA spare;', {'schema': 1}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t ADD CONSTRAINT t_pkey PRIMARY KEY (id);', {}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t ADD CONSTRAINT u UNIQUE (id);', {}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t ADD CONSTRAINT c CHECK (id > 0);', {'check_clause': 1}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t ADD CONSTRAINT x EXCLUDE USING gist (id WITH =);', {'constraint': 1}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t ALTER COLUMN id SET NOT NULL;', {'not_null_clause': 1}),
    ('sql-pg', BASE_PG + "ALTER TABLE ONLY t ALTER COLUMN id SET DEFAULT nextval('s');", {'default_clause': 1}),
    ('sql-pg', BASE_PG + 'ALTER TABLE t OWNER TO someone;', {'owner': 1}),
    ('sql-pg', BASE_PG + 'ALTER TABLE ONLY t REPLICA IDENTITY FULL;', {'other': 1}),
    ('sql-pg', 'CREATE SEQUENCE s;', {'sequence': 1}),
    ('sql-pg', BASE_PG + 'ALTER SEQUENCE s OWNED BY t.id;', {'sequence_ownership': 1}),
    ('sql-pg', 'ALTER SEQUENCE s RESTART WITH 5;', {'sequence': 1}),
    ('sql-pg', "SELECT pg_catalog.setval('s', 1, true);", {'sequence_position': 1}),
    ('sql-pg', BASE_PG + 'CREATE INDEX i ON t (id);', {'index': 1}),
    ('sql-pg', BASE_PG + 'CREATE UNIQUE INDEX i ON t (id);', {'index': 1}),
    ('sql-pg', 'CREATE VIEW v AS SELECT 1;', {'view': 1}),
    ('sql-pg', "CREATE FUNCTION f() RETURNS integer LANGUAGE sql AS 'SELECT 1';", {'function': 1}),
    ('sql-pg', BASE_PG + 'CREATE TRIGGER g AFTER INSERT ON t FOR EACH ROW EXECUTE FUNCTION f();', {'trigger': 1}),
    ('sql-pg', BASE_PG + 'CREATE RULE r AS ON INSERT TO t DO NOTHING;', {'rule': 1}),
    ('sql-pg', "CREATE TYPE e AS ENUM ('a');", {'create': 1}),
    ('sql-pg', 'SET statement_timeout = 0;', {'session': 1}),
    ('sql-pg', "SELECT pg_catalog.set_config('search_path', '', false);", {'session': 1}),
    ('sql-pg', BASE_PG + 'ANALYZE t;', {'statistics': 1}),
    ('sql-pg', 'BEGIN;', {'transaction': 1}),
    ('sql-pg', BASE_PG + "COMMENT ON TABLE t IS 'x';", {'comment': 1}),
    ('sql-pg', '-- a comment', {'comment': 1}),
    ('sql-pg', BASE_PG + 'GRANT SELECT ON t TO someone;', {'grant': 1}),
    ('sql-pg', 'SELECT 1;', {'select': 1}),
    ('sql-pg', '\\restrict FixtureOnly', {'directive': 1}),
    ('sql-pg', BASE_PG + 'INSERT INTO t VALUES (1), (2);', {}),
    ('sql-pg', BASE_PG + 'INSERT INTO t DEFAULT VALUES;', {'insert': 1}),
    ('sql-pg', BASE_PG + 'COPY t (id) FROM stdin;\n1\n\\.', {}),
    ('sql-pg', BASE_PG + 'COPY t (id) TO stdout;', {'copy': 1}),
    ('sql-pg', 'DROP TABLE IF EXISTS x;', {'other': 1}),
    ('sql-sqlite', 'PRAGMA foreign_keys=OFF;', {'session': 1}),
    ('sql-sqlite', 'BEGIN TRANSACTION;', {'transaction': 1}),
    ('sql-sqlite', 'COMMIT;', {'transaction': 1}),
    ('sql-sqlite', 'CREATE TABLE t(id INTEGER PRIMARY KEY, v TEXT) STRICT;', {}),
    ('sql-sqlite', 'CREATE TABLE t(id INTEGER NOT NULL, PRIMARY KEY (id)) WITHOUT ROWID;', {}),
    ('sql-sqlite', 'CREATE TABLE t(v INTEGER DEFAULT 1);', {'default_clause': 1}),
    ('sql-sqlite', 'CREATE TABLE t(v INTEGER CONSTRAINT d DEFAULT 1);', {'default_clause': 1}),
    ('sql-sqlite', 'CREATE TABLE t(v INTEGER CHECK (v > 0));', {'check_clause': 1}),
    ('sql-sqlite', 'CREATE TABLE t(v INTEGER, CONSTRAINT c CHECK (v > 0));', {'check_clause': 1}),
    ('sql-sqlite', 'CREATE TABLE t(id INTEGER PRIMARY KEY AUTOINCREMENT);', {'table': 1}),
    ('sql-sqlite', BASE_SQLITE + 'CREATE INDEX i ON t(id);', {'index': 1}),
    ('sql-sqlite', 'CREATE VIEW v AS SELECT 1;', {'view': 1}),
    ('sql-sqlite', BASE_SQLITE + 'CREATE TRIGGER g AFTER INSERT ON t BEGIN SELECT 1; END;', {'trigger': 1}),
    ('sql-sqlite', 'CREATE VIRTUAL TABLE v USING fts5(x);', {'create': 1}),
    ('sql-sqlite', "INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql)VALUES('table','v','v',0,'CREATE VIRTUAL TABLE v USING fts5(x)');",
     {'virtual_table': 1}),
    ('sql-sqlite', "INSERT INTO sqlite_sequence VALUES('t',1);", {'sequence_position': 1}),
    ('sql-sqlite', 'ANALYZE sqlite_schema;', {'statistics': 1}),
    ('sql-sqlite', "INSERT INTO sqlite_stat1 VALUES('t','i','1');", {'statistics': 1}),
    ('sql-sqlite', BASE_SQLITE + 'INSERT INTO t VALUES(1),(2);', {}),
    ('sql-sqlite', 'DELETE FROM sqlite_sequence;', {'other': 1}),
]
OTHERS = {'ALTER TABLE ONLY t ADD CONSTRAINT x EXCLUDE USING gist (id WITH =);': None,
          'ALTER TABLE ONLY t REPLICA IDENTITY FULL;': 'ALTER TABLE', 'DROP TABLE IF EXISTS x;': 'DROP TABLE',
          'DELETE FROM sqlite_sequence;': 'DELETE FROM'}


# Table clauses one engine has and the other does not, counted on the cross-engine route.
CROSS_STATEMENTS = [
    ('sql-sqlite', 'sql-pg', 'CREATE TABLE t(id INTEGER PRIMARY KEY) STRICT;', {'strict_table': 1}),
    ('sql-sqlite', 'sql-pg', 'CREATE TABLE t(id INTEGER NOT NULL, PRIMARY KEY (id)) WITHOUT ROWID;', {'without_rowid_table': 1}),
    ('sql-sqlite', 'sql-pg', 'CREATE TABLE t(id INTEGER PRIMARY KEY) STRICT, WITHOUT ROWID;\nINSERT INTO t VALUES (1);',
     {'strict_table': 1, 'without_rowid_table': 1}),
    ('sql-sqlite', 'sql-pg', 'CREATE TABLE t(k TEXT PRIMARY KEY);', {}),
    ('sql-pg', 'sql-sqlite', 'CREATE TABLE t(id integer NOT NULL, CONSTRAINT k PRIMARY KEY (id));', {}),
]
# Each date and time spelling the PostgreSQL decoder reads, with the value PostgreSQL gives
# it (microseconds or days since 2000-01-01, UTC), or None where the decoder refuses it.
SPELLINGS = [
    ('date', '2000-01-01', 0), ('date', '2000-1-1', 0), ('date', '0099-01-01', -694325), ('date', '99-01-01', None),
    ('date', '+2000-01-01', None), ('date', '2000-01-01 BC', -1460604), ('date', '4714-11-24 BC', -2451545),
    ('date', '4714-11-23 BC', None), ('date', '5874897-12-31', 2145031948), ('date', '5874898-01-01', None),
    ('date', '2000-02-30', None), ('date', '2024-02-29', 8825), ('date', 'infinity', None), ('date', 'epoch', None),
    ('timestamp', '2000-01-01 12:00:00', 43200000000), ('timestamp', '2000-01-01 12:00:00.5', 43200500000),
    ('timestamp', '2000-01-01 12:00:00.123456', 43200123456), ('timestamp', '2000-01-01 12:00:00.1234567', None),
    ('timestamp', '2000-01-01 1:2:3', 3723000000), ('timestamp', '2000-01-01 24:00:00', None),
    ('timestamp', '2000-01-01 23:59:60', None), ('timestamp', '2000-01-01T12:00:00', None),
    ('timestamp', '2000-01-01 12:00', None), ('timestamp', '294276-12-31 23:59:59.999999', 9223371331199999999),
    ('timestamp', '294277-01-01 00:00:00', None), ('timestamp', '2000-01-01 12:00:00 BC', -126196142400000000),
    ('timestamp', '2000-01-01 12:00:00.', 43200000000),
    ('timestamptz', '2000-01-01 12:00:00+00', 43200000000), ('timestamptz', '2000-01-01 12:00:00+05', 25200000000),
    ('timestamptz', '2000-01-01 12:00:00+5', 25200000000), ('timestamptz', '2000-01-01 12:00:00-0330', 55800000000),
    ('timestamptz', '2000-01-01 12:00:00+0015', 42300000000), ('timestamptz', '2000-01-01 12:00:00+00:15', 42300000000),
    ('timestamptz', '2000-01-01 12:00:00+00:15:30', 42270000000), ('timestamptz', '2000-01-01 12:00:00+15:59', -14340000000),
    ('timestamptz', '2000-01-01 12:00:00+15:59:59', -14399000000), ('timestamptz', '2000-01-01 12:00:00+16', None),
    ('timestamptz', '2000-01-01 12:00:00+515', None), ('timestamptz', '2000-01-01 12:00:00+001500', None),
    ('timestamptz', '2000-01-01 12:00:00+0015:30', None), ('timestamptz', '2000-01-01 12:00:00+05:', None),
    ('timestamptz', '2000-01-01 12:00:00+05:3', None), ('timestamptz', '2000-01-01 12:00:00 +05', None),
    ('timestamptz', '2000-01-01 12:00:00Z', None), ('timestamptz', '2000-01-01 12:00:00.25-08', 72000250000),
    ('timestamptz', '2000-01-01 12:00:00+05 BC', -126196160400000000),
]


def spellings(root, binary):
    """Each spelling decodes to the value PostgreSQL gives it, or is refused."""
    for ty, spelling, value in SPELLINGS:
        (root/'spelling.sql').write_text(f'CREATE TABLE t(v {ty});\nCOPY t (v) FROM stdin;\n{spelling}\n\\.\n')
        shutil.rmtree(root/'spelling', ignore_errors=True)
        p = subprocess.run([binary, 'convert', '--from', 'sql-pg', '--to', 'json', '--input', 'spelling.sql',
                            '--output', 'spelling', '--json'], cwd=root, capture_output=True, text=True)
        if value is None:
            assert p.returncode != 0, (ty, spelling)
            continue
        assert p.returncode == 0, (ty, spelling, p.stdout[-1000:])
        cell = next(iter(json.loads((root/'spelling/result.json').read_text())['rows'].values()))[0][0]
        assert int(cell.get('days', cell.get('us'))) == value, (ty, spelling, cell, value)


def statements(root, convert):
    """One input for each statement and clause form the reader consumes: what is not carried
    is counted under its class, and --strict refuses it."""
    for engine, sql, omitted in STATEMENTS:
        (root/'statement.sql').write_text(sql + '\n')
        report = convert(engine, engine, 'statement.sql', 'statement-out')['convenience']['sql']
        assert report['omitted'] == omitted, (sql, report)
        last = sql.rsplit('\n', 1)[-1]
        if 'other' in omitted:
            assert report['other'] == {OTHERS[last]: 1}, (sql, report)
        if omitted:
            first = next(iter(omitted)) if len(omitted) == 1 else ''
            convert(engine, engine, 'statement.sql', 'statement-strict', '--strict',
                    fail=f'strict dump reading refuses {first}')
        shutil.rmtree(str(root/'statement-out'), ignore_errors=True)
    for src, dst, sql, omitted in CROSS_STATEMENTS:
        (root/'statement.sql').write_text(sql + '\n')
        report = convert(src, dst, 'statement.sql', 'statement-out')['convenience']['sql']
        assert {k: v for k, v in report['omitted'].items()} == omitted, (sql, report)
        if omitted:
            first = next(iter(omitted)) if len(omitted) == 1 else ''
            convert(src, dst, 'statement.sql', 'statement-strict', '--strict', fail=f'strict dump reading refuses {first}')
        shutil.rmtree(str(root/'statement-out'), ignore_errors=True)


MIB = 1 << 20
CAPACITIES = {'bounded': 256 * MIB, 'large': 1024 * MIB}


def refused(root, binary, args, message, code=5, env=None):
    """Run the command, require exit `code` and a provider message containing `message`."""
    p = subprocess.run([binary, *args, '--json'], cwd=root, capture_output=True, text=True, env=env)
    document = json.loads(p.stdout)
    messages = [d['message'] for g in document.get('provider_diagnostics', []) for d in g['diagnostics']]
    messages += [d['message'] for d in document.get('diagnostics', [])]
    assert p.returncode == code and any(message in m for m in messages), (args, p.returncode, messages, p.stderr[-2000:])
    return messages


def limits(root, binary, convert):
    """Each limit of the formats page's table through the command, at exactly the limit and one
    past it; a refusal names the limit. The row limit at both capacities, the others where
    they differ by capacity at both, otherwise at bounded."""
    def drop(*names):
        for name in names:
            if (root/name).is_dir():
                shutil.rmtree(root/name)
            else:
                (root/name).unlink(missing_ok=True)
    for capacity, memory in CAPACITIES.items():
        at = ('--capacity', capacity)
        file, cell, row = memory // 16, memory // 64, memory // 32
        # A plain SQL input streams on either side of the retained-input limit.
        head, tail = b'CREATE TABLE t(v text);\nCOPY t (v) FROM stdin;\n', b'\\.\n'
        line = b'x' * 1023 + b'\n'
        body = line * ((file - len(head) - len(tail)) // len(line))
        body += b'y' * (file - len(head) - len(tail) - len(body) - 1) + b'\n'
        (root/'input.sql').write_bytes(head + body + tail)
        assert (root/'input.sql').stat().st_size == file
        convert('sql-pg', 'toml', 'input.sql', 'input-at', *at)
        (root/'input.sql').write_bytes(head + body[:-1] + b'y\n' + tail)
        assert (root/'input.sql').stat().st_size == file + 1
        convert('sql-pg', 'toml', 'input.sql', 'input-past', *at)
        assert (root/'input-at/result.toml').read_bytes() == (root/'input-past/result.toml').read_bytes()
        drop('input.sql', 'input-at', 'input-past')
        # Output file: the typed form of rows whose last one is sized to make it exactly the limit.
        half = cell // 2
        def output(last):
            rows = [f'{i}\t' + 'x' * half for i in range(file // half - 2)] + ['99\t' + 'x' * last]
            (root/'output.sql').write_text('CREATE TABLE t(id integer, v text);\nCOPY t (id, v) FROM stdin;\n'
                                           + '\n'.join(rows) + '\n\\.\n')
        output(1)
        convert('sql-pg', 'json', 'output.sql', 'output-probe', *at)
        last = 1 + file - (root/'output-probe/result.json').stat().st_size
        assert 0 < last <= cell, last
        output(last)
        convert('sql-pg', 'json', 'output.sql', 'output-at', *at)
        assert (root/'output-at/result.json').stat().st_size == file
        # Read back at the same capacity, the rows' content compared with the input's.
        convert('json', 'sql-pg', 'output-at/result.json', 'output-back', *at)
        assert sorted(copy_lines((root/'output-back/result.sql').read_bytes())) == sorted(copy_lines((root/'output.sql').read_bytes()))
        drop('output-back')
        output(last + 1)
        refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'output.sql', '--output',
                               'output-past', *at], f'output file bytes of the typed JSON above {file} bytes')
        drop('output.sql', 'output-probe', 'output-at')
        # One cell: decoded bytes.
        for n, name in [(cell, 'at'), (cell + 1, 'past')]:
            (root/'cell.sql').write_text('CREATE TABLE t(v text);\nCOPY t (v) FROM stdin;\n' + 'x' * n + '\n\\.\n')
            if name == 'at':
                convert('sql-pg', 'sql-pg', 'cell.sql', 'cell-at', *at)
                assert copy_lines((root/'cell-at/result.sql').read_bytes()) == ['x' * n]
                convert('sql-pg', 'sql-pg', 'cell-at/result.sql', 'cell-back', *at)
                drop('cell-back')
            else:
                refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'cell.sql',
                                       '--output', 'cell-past', *at], f'decoded bytes of one cell above {cell} bytes')
        drop('cell.sql', 'cell-at')
        # One row, encoded: [{"t":"text","v":A},{"t":"text","v":B}] and its newline are 42 bytes
        # besides the two values. The sort key's table prefix is not part of the row.
        for extra, name in [(0, 'at'), (1, 'past')]:
            a, b = 'x' * (row // 2 - 21), 'x' * (row // 2 - 21 + extra)
            assert len(json.dumps([{'t': 'text', 'v': a}, {'t': 'text', 'v': b}], separators=(',', ':'))) + 1 == row + extra
            (root/'row.sql').write_text(f'CREATE TABLE t(a text, b text);\nCOPY t (a, b) FROM stdin;\n{a}\t{b}\n\\.\n')
            if name == 'at':
                convert('sql-pg', 'sql-pg', 'row.sql', 'row-at', *at)
                assert copy_lines((root/'row-at/result.sql').read_bytes()) == [f'{a}\t{b}']
            else:
                refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'row.sql',
                                       '--output', 'row-past', *at], f'encoded bytes of one row above {row} bytes')
        drop('row.sql', 'row-at')
        # Decoded content of one row: four times the cell limit. An array of nulls and a string
        # at exactly the limit (1024 bytes a node and the string's bytes) converts by every
        # route and reads back with the same content; one byte more is refused.
        content = 4 * cell
        nulls = 16_000 if capacity == 'bounded' else 50_000
        length = content - (nulls + 2) * 1024
        for extra, name in [(0, 'at'), (1, 'past')]:
            value = '[' + ','.join(['null'] * nulls) + ',"' + 'x' * (length + extra) + '"]'
            (root/'content.sql').write_text(f"CREATE TABLE t(j jsonb);\nINSERT INTO t VALUES ('{value}');\n")
            if name == 'past':
                refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'content.sql',
                                       '--output', 'content-past', *at], f'decoded content of one row above {content} bytes')
                continue
            convert('sql-pg', 'sql-pg', 'content.sql', 'content-same', *at)
            convert('sql-pg', 'json', 'content.sql', 'content-rows', '--conversion', 'sql-to-json-rows', *at)
            convert('sql-pg', 'toml', 'content.sql', 'content-map', *at)
            convert('json', 'sql-pg', 'content-rows/result.json', 'content-back', '--conversion', 'json-rows-to-sql',
                    '--mapping', 'content-map/result.toml', *at)
            convert('sql-pg', 'json', 'content.sql', 'content-typed', *at)
            convert('json', 'sql-pg', 'content-typed/result.json', 'content-typed-back', *at)
            same = (root/'content-same/result.sql').read_bytes()
            assert (root/'content-back/result.sql').read_bytes() == same
            assert (root/'content-typed-back/result.sql').read_bytes() == same
            assert json.loads(copy_lines(same)[0]) == json.loads(value)
            # Across the engines: the JSONB value becomes SQLite text with the same content,
            # which reads back at the same capacity.
            convert('sql-pg', 'sql-sqlite', 'content.sql', 'content-sqlite', *at)
            written = (root/'content-sqlite/result.sql').read_text()
            literal = written[written.index("VALUES ('") + len("VALUES ('"):written.rindex("');")]
            assert json.loads(literal.replace("''", "'")) == json.loads(value)
            convert('sql-sqlite', 'sql-sqlite', 'content-sqlite/result.sql', 'content-sqlite-back', *at)
            assert (root/'content-sqlite-back/result.sql').read_bytes() == (root/'content-sqlite/result.sql').read_bytes()
        refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-sqlite', '--input', 'content.sql',
                               '--output', 'content-sqlite-past', *at], f'decoded content of one row above {content} bytes')
        drop('content.sql', 'content-same', 'content-rows', 'content-map', 'content-back', 'content-typed',
             'content-typed-back', 'content-sqlite', 'content-sqlite-back')
        # One identifier: 256 bytes, at either capacity (a SQLite name; PostgreSQL's are below).
        for n, name in [(256, 'at'), (257, 'past')]:
            (root/'ident.sql').write_text(f'CREATE TABLE "{"i" * n}"(v INTEGER);\n')
            if name == 'at':
                convert('sql-sqlite', 'json', 'ident.sql', 'ident-at', *at)
            else:
                refused(root, binary, ['convert', '--from', 'sql-sqlite', '--to', 'json', '--input', 'ident.sql', '--output',
                                       'ident-past', *at], 'above 256 bytes')
        drop('ident.sql', 'ident-at')
    # PostgreSQL keeps 63 bytes of a name: a 63-byte SQLite name is written, a 64-byte one refused;
    # a PostgreSQL dump holds none longer, and reading one refuses it.
    for n, name in [(63, 'at'), (64, 'past')]:
        (root/'pgname.sql').write_text(f'CREATE TABLE "{"p" * n}"(v INTEGER);\n')
        (root/'pgread.sql').write_text(f'CREATE TABLE "{"p" * n}"(v integer);\n')
        if name == 'at':
            convert('sql-sqlite', 'sql-pg', 'pgname.sql', 'pgname-at')
            convert('sql-pg', 'json', 'pgread.sql', 'pgread-at')
        else:
            refused(root, binary, ['convert', '--from', 'sql-sqlite', '--to', 'sql-pg', '--input', 'pgname.sql',
                                   '--output', 'pgname-past'], 'above 63, the most PostgreSQL keeps of a name')
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'pgread.sql',
                                   '--output', 'pgread-past'], 'above 63, the most PostgreSQL keeps of a name')
    # The same for an unquoted name.
    for n, name in [(63, 'at'), (64, 'past')]:
        (root/'unquoted.sql').write_text(f'CREATE TABLE {"u" * n}(v integer);\n')
        if name == 'at':
            convert('sql-pg', 'json', 'unquoted.sql', 'unquoted-at')
        else:
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'unquoted.sql',
                                   '--output', 'unquoted-past'], 'above 63, the most PostgreSQL keeps of a name')
    # Keys of one table: 768.
    for n, name in [(768, 'at'), (769, 'past')]:
        cols = ', '.join(f'c{i} integer' for i in range(256))
        keys = ', '.join(f'CONSTRAINT u{i} UNIQUE (c{i % 256})' for i in range(n))
        (root/'keys.sql').write_text(f'CREATE TABLE t({cols}, {keys});\n')
        if name == 'at':
            convert('sql-pg', 'sql-pg', 'keys.sql', 'keys-at')
            assert (root/'keys-at/result.sql').read_text().count(' UNIQUE (') == 768
            convert('sql-pg', 'sql-pg', 'keys-at/result.sql', 'keys-back')
            assert (root/'keys-back/result.sql').read_bytes() == (root/'keys-at/result.sql').read_bytes()
        else:
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'keys.sql',
                                   '--output', 'keys-past'], 'keys of table t above 768')
    # The nesting of one JSONB value (arrays and objects around a value) and of one JSON
    # value (arrays and objects open at once): 64, by the dump.
    for ty, kind in [('jsonb', 'JSONB'), ('json', 'JSON')]:
        for n, name in [(64, 'at'), (65, 'past')]:
            value = '[' * n + '1' + ']' * n
            (root/'depth.sql').write_text(f'CREATE TABLE t(j {ty});\nCOPY t (j) FROM stdin;\n{value}\n\\.\n')
            if name == 'at':
                convert('sql-pg', 'sql-pg', 'depth.sql', 'depth-at')
                assert json.loads(copy_lines((root/'depth-at/result.sql').read_bytes())[0]) == json.loads(value)
                convert('sql-pg', 'sql-pg', 'depth-at/result.sql', 'depth-back')
                assert (root/'depth-back/result.sql').read_bytes() == (root/'depth-at/result.sql').read_bytes()
                drop('depth-at', 'depth-back')
            else:
                refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'depth.sql',
                                       '--output', 'depth-past'], f'nesting of one {kind} value above 64')
    # By the typed form: a JSON value is text there, so 64 holds and one level more is refused
    # by name; a JSONB value is a tree of objects, which ReGen's JSON reader reads to 28 levels.
    for ty, kind, most in [('json', 'JSON', 64), ('jsonb', 'JSONB', 28)]:
        value = '[' * most + '1' + ']' * most
        (root/'depth.sql').write_text(f'CREATE TABLE t(j {ty});\nCOPY t (j) FROM stdin;\n{value}\n\\.\n')
        convert('sql-pg', 'json', 'depth.sql', 'depth-typed')
        convert('json', 'sql-pg', 'depth-typed/result.json', 'depth-back')
        assert json.loads(copy_lines((root/'depth-back/result.sql').read_bytes())[0]) == json.loads(value)
        if ty == 'json':
            typed = json.loads((root/'depth-typed/result.json').read_text())
            cell = next(iter(typed['rows'].values()))[0][0]
            cell['v'] = '[' + cell['v'] + ']'
            (root/'depth-past.json').write_text(json.dumps(typed, sort_keys=True, separators=(',', ':')))
            refused(root, binary, ['convert', '--from', 'json', '--to', 'sql-pg', '--input', 'depth-past.json',
                                   '--output', 'depth-typed-past'], 'nesting of one JSON value above 64')
        else:
            deeper = '[' * (most + 1) + '1' + ']' * (most + 1)
            (root/'depth.sql').write_text(f'CREATE TABLE t(j jsonb);\nCOPY t (j) FROM stdin;\n{deeper}\n\\.\n')
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'depth.sql',
                                   '--output', 'depth-typed-past'], 'nesting of one JSONB value in the typed form above 28')
        drop('depth-typed', 'depth-back', 'depth-past.json')
    # Tables, and columns of one table: 256 each.
    for n, name in [(256, 'at'), (257, 'past')]:
        (root/'tables.sql').write_text(''.join(f'CREATE TABLE t{i}(v integer);\n' for i in range(n)))
        (root/'columns.sql').write_text('CREATE TABLE t(' + ', '.join(f'c{i} integer' for i in range(n)) + ');\n')
        if name == 'at':
            convert('sql-pg', 'json', 'tables.sql', 'tables-at')
            convert('sql-pg', 'json', 'columns.sql', 'columns-at')
            convert('json', 'sql-pg', 'tables-at/result.json', 'tables-back')
            convert('json', 'sql-pg', 'columns-at/result.json', 'columns-back')
            assert (root/'tables-back/result.sql').read_text().count('CREATE TABLE') == 256
            assert (root/'columns-back/result.sql').read_text().count(' int4') == 256
            drop('tables-back', 'columns-back')
        else:
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'tables.sql', '--output',
                                   'tables-past'], 'tables above 256')
            refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'json', '--input', 'columns.sql', '--output',
                                   'columns-past'], 'columns of table t above 256')
    drop('tables-at', 'columns-at')
    # The schema and the table mapping: column names one byte longer, column by column, bring
    # the measured form to exactly its limit; one byte more is refused. SQLite names, since
    # PostgreSQL keeps 63 bytes of one.
    def tables_sql(tables, length, longer):
        text = []
        for t in range(tables):
            names = []
            for c in range(256):
                n = t * 256 + c
                names.append(f'"{f"c{c:03d}".ljust(length + (n < longer), "n")}" INTEGER')
            text.append(f'CREATE TABLE t{t:03d}(' + ', '.join(names) + ');\n')
        (root/'names.sql').write_text(''.join(text))

    def schema_size(*capacity):
        drop('schema-probe')
        convert('sql-sqlite', 'json', 'names.sql', 'schema-probe', *capacity)
        typed = (root/'schema-probe/result.json').read_bytes()
        start = typed.index(b',"schema":') + len(b',"schema":')
        # The canonical schema and its newline, as the limit counts it.
        return len(typed) - start - len(b'}\n') + 1
    schema_limit = 8 * MIB
    # 95 tables, 256 columns each, with 7,910 of the 202-byte names one byte longer.
    # This fixed input yields the 6,462,798-byte mapping at the admitted schema edge.
    tables_sql(95, 202, 7910)
    assert schema_size() == schema_limit
    convert('json', 'sql-sqlite', 'schema-probe/result.json', 'schema-back')
    tables_sql(95, 202, 7911)
    refused(root, binary, ['convert', '--from', 'sql-sqlite', '--to', 'json', '--input', 'names.sql', '--output',
                           'schema-past'], f'schema bytes above {schema_limit} bytes')
    drop('schema-probe', 'schema-back')
    # This schema has exactly 8 MiB of canonical bytes. The TOML mapping must fit at both
    # capacities; an earlier refusal in the TOML reader is a regression, not a new test edge.
    for capacity in CAPACITIES:
        at = ('--capacity', capacity)
        tables_sql(95, 202, 7910)
        convert('sql-sqlite', 'toml', 'names.sql', 'mapping-probe', *at)
        assert (root/'mapping-probe/result.toml').stat().st_size == 6_462_798
        convert('sql-sqlite', 'json', 'names.sql', 'mapping-rows', '--conversion', 'sql-to-json-rows', *at)
        convert('json', 'sql-sqlite', 'mapping-rows/result.json', 'mapping-back', '--conversion', 'json-rows-to-sql',
                '--mapping', 'mapping-probe/result.toml', *at)
        tables_sql(95, 202, 7911)
        refused(root, binary, ['convert', '--from', 'sql-sqlite', '--to', 'toml', '--input', 'names.sql',
                               '--output', 'mapping-past', *at], f'schema bytes above {schema_limit} bytes')
        drop('mapping-probe', 'mapping-rows', 'mapping-back')
    drop('names.sql')
    # The host retains its lock file, never the private stage or a payload.
    residue = [p for p in root.glob('.regen-stage-*') if not (p.is_file() and p.name.endswith('.copies.lock'))]
    assert not residue, residue


def peak(root, binary, args, env=None):
    """Run the command; return its exit code, peak resident memory in MiB and output. Linux
    only: os.wait4 reports ru_maxrss in KiB there (macOS reports bytes; Windows has no wait4)."""
    assert sys.platform.startswith('linux'), 'peak memory is measured on Linux only'

    with (root/'peak.out').open('wb') as out:
        p = subprocess.Popen([binary, *args, '--json'], cwd=root, stdout=out, stderr=subprocess.STDOUT, env=env)
        _, status, usage = os.wait4(p.pid, 0)
        p.returncode = os.waitstatus_to_exitcode(status)
    return p.returncode, usage.ru_maxrss // 1024, (root/'peak.out').read_text(errors='replace')


# A bound for these inputs, three quarters of the bounded capacity's 256 MiB: what the page
# states is measured, not promised; this keeps the measurement from growing unnoticed.
PEAK_MIB = 192


def memory(root, binary):
    """A row's decoded content is counted as it is decoded: a row of 40 JSONB arrays of
    16,000 nulls each is refused before its trees are built, and one INSERT of 2.2 million
    tuples converts, each within the bound above (Linux; see peak)."""
    cols = ', '.join(f'c{i} jsonb' for i in range(40))
    cell = '[' + ','.join(['null'] * 16000) + ']'
    (root/'jsonb.sql').write_text(f'CREATE TABLE t({cols});\nCOPY t FROM stdin;\n' + '\t'.join([cell] * 40) + '\n\\.\n')
    code, mib, text = peak(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'jsonb.sql',
                                         '--output', 'jsonb-out'])
    assert code == 5 and 'decoded content of one row above 16777216 bytes' in text, text[-2000:]
    assert mib <= PEAK_MIB, mib
    print('40 JSONB columns of 16,000 nulls: refused, peak', mib, 'MiB', flush=True)
    (root/'tuples.sql').write_text('CREATE TABLE t(v integer);\nINSERT INTO t VALUES ' + ','.join(['(0)'] * 2_200_000) + ';\n')
    assert (root/'tuples.sql').stat().st_size < 9_000_000
    code, mib, text = peak(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'tuples.sql',
                                         '--output', 'tuples-out'])
    assert code == 0, text[-2000:]
    assert mib <= PEAK_MIB, mib
    assert copy_lines((root/'tuples-out/result.sql').read_bytes()) == ['0'] * 2_200_000
    print('one INSERT of 2,200,000 tuples: converted, peak', mib, 'MiB', flush=True)


def interrupt(root, binary):
    """The command sorts in a new directory under the system's temporary directory (TMPDIR on
    Unix, TMP or TEMP on Windows), owner-only on Unix. A run killed at its first spill leaves
    only that directory, and nothing beside the output; the next run converts and removes its
    own, as does a run refused after it spilled."""
    tmp = root/'tmp'
    tmp.mkdir()
    env = {**os.environ, 'TMPDIR': str(tmp), 'TMP': str(tmp), 'TEMP': str(tmp)}
    (root/'t.sql').write_bytes(b'CREATE TABLE t(v integer);\nCOPY t (v) FROM stdin;\n' + b'0\n' * 2_000_000 + b'\\.\n')
    args = ['normalize', '--format', 'sql-pg', '--input', 't.sql', '--output', 'out']
    with (root/'first.out').open('wb') as out:
        first = subprocess.Popen([binary, *args], cwd=root, env=env, stdout=out, stderr=subprocess.STDOUT)
        spilled = None
        deadline = time.monotonic() + 300
        while spilled is None and first.poll() is None and time.monotonic() < deadline:
            spilled = next((p for p in tmp.glob('regen-sort-*/run-*.bin') if p.stat().st_size > 0), None)
            time.sleep(0.05)
        first.kill()
        first.wait()
    assert spilled is not None, (root/'first.out').read_text()
    left = list(tmp.iterdir())
    assert left == [spilled.parent], left
    if os.name == 'posix':
        assert spilled.parent.stat().st_mode & 0o777 == 0o700, oct(spilled.parent.stat().st_mode)
        assert spilled.stat().st_mode & 0o777 == 0o600, oct(spilled.stat().st_mode)
    assert not [p for p in root.iterdir() if p.name.startswith('.regen')], list(root.iterdir())
    second = subprocess.run([binary, *args], cwd=root, env=env, capture_output=True, text=True)
    assert second.returncode == 0, second.stderr[-2000:]
    assert copy_lines((root/'out/result.sql').read_bytes()) == ['0'] * 2_000_000
    assert list(tmp.iterdir()) == left, list(tmp.iterdir())
    (root/'bad.sql').write_bytes(b'CREATE TABLE t(v integer);\nCOPY t (v) FROM stdin;\n' + b'0\n' * 2_000_000 + b'x\n\\.\n')
    refused(root, binary, ['convert', '--from', 'sql-pg', '--to', 'sql-pg', '--input', 'bad.sql', '--output', 'bad'],
            'table t row 2000000 column v', code=2, env=env)
    assert list(tmp.iterdir()) == left, list(tmp.iterdir())
    print('killed at the spill, then converted: one directory left in TMPDIR, none beside the output', flush=True)


def copy_fields(line):
    """Split a PostgreSQL COPY text line into values, None for NULL."""
    out = []
    for field in line.split('\t'):
        if field == '\\N':
            out.append(None)
            continue
        text, i = [], 0
        while i < len(field):
            c = field[i]
            if c == '\\' and i + 1 < len(field):
                text.append({'n': '\n', 't': '\t', 'r': '\r', '\\': '\\'}.get(field[i + 1], field[i + 1]))
                i += 2
            else:
                text.append(c)
                i += 1
        out.append(''.join(text))
    return out


def sqlite_rows(root, db, table, columns):
    """Each value as SQLite stores it: its storage class and its exact value; a real by the
    IEEE bits SQLite holds."""
    cells = ", ".join(f"""typeof("{c}"), CASE typeof("{c}") WHEN 'real' THEN hex(ieee754_to_blob("{c}"))
        WHEN 'integer' THEN "{c}" WHEN 'null' THEN '' ELSE hex("{c}") END""" for c in columns)
    text = engines.sqlite(root, db, f'.separator "\\t"\nSELECT {cells} FROM "{table}" ORDER BY 1, 2;\n'.encode()).decode()
    rows = []
    for line in text.splitlines():
        fields = line.split('\t')
        row = []
        for kind, value in zip(fields[0::2], fields[1::2]):
            row.append((kind, {'null': lambda v: None, 'integer': int, 'real': str.lower,
                               'text': lambda v: bytes.fromhex(v).decode(), 'blob': bytes.fromhex}[kind](value)))
        rows.append(row)
    return rows


def sqlite_declared(root, db, table):
    return engines.sqlite(root, db, f"SELECT type FROM pragma_table_info('{table}') ORDER BY cid;".encode()).decode().splitlines()


def pg_columns(root, table, db='postgres'):
    out = engines.psql(root, f"""COPY (SELECT column_name, udt_name FROM information_schema.columns
        WHERE table_schema='public' AND table_name='{table}' ORDER BY ordinal_position) TO STDOUT;""".encode(), db)
    return [tuple(line.split('\t')) for line in out.decode().splitlines()]


def pg_rows(root, table, columns, db='postgres'):
    """Each value as text, a float as the IEEE bits PostgreSQL holds (float4send, float8send)."""
    def expr(name, udt):
        if udt in ('float4', 'float8'):
            return f'encode({udt}send("{name}"), \'hex\')'
        return f'"{name}"::text'
    exprs = ', '.join(expr(c, u) for c, u in columns)
    order = ', '.join(str(i + 1) for i in range(min(2, len(columns))))
    out = engines.psql(root, f'COPY (SELECT {exprs} FROM "{table}" ORDER BY {order}) TO STDOUT;'.encode(), db)
    return [copy_fields(line) for line in out.decode().splitlines()]


def pg_keys(root, db='postgres'):
    """Primary, unique and foreign keys of schema public as PostgreSQL holds them:
    (table, kind, columns, referenced table, referenced columns)."""
    columns = lambda rel, keys: (f"(SELECT string_agg(a.attname, ',' ORDER BY k.o) FROM unnest({keys}) WITH ORDINALITY "
                                 f"k(n, o) JOIN pg_attribute a ON a.attrelid = {rel} AND a.attnum = k.n)")
    out = engines.psql(root, f"""COPY (SELECT cl.relname, c.contype, {columns('c.conrelid', 'c.conkey')},
        coalesce(fr.relname, ''), coalesce({columns('c.confrelid', 'c.confkey')}, ''),
        CASE WHEN c.contype = 'f' THEN c.confdeltype::text ELSE '' END,
        CASE WHEN c.contype = 'f' THEN c.confupdtype::text ELSE '' END
        FROM pg_constraint c JOIN pg_class cl ON cl.oid = c.conrelid JOIN pg_namespace n ON n.oid = cl.relnamespace
        LEFT JOIN pg_class fr ON fr.oid = c.confrelid
        WHERE n.nspname = 'public' AND c.contype IN ('p', 'u', 'f')) TO STDOUT;""".encode(), db)
    actions = {'': '', 'a': 'NO ACTION', 'r': 'RESTRICT', 'c': 'CASCADE', 'n': 'SET NULL', 'd': 'SET DEFAULT'}
    keys = [line.split('\t') for line in out.decode().splitlines()]
    return sorted((*k[:5], actions[k[5]], actions[k[6]]) for k in keys)


def sqlite_keys(root, db, tables):
    """The same keys as SQLite holds them, from its table, index and foreign key lists, with
    each foreign key's delete and update actions."""
    def query(sql):
        return engines.sqlite(root, db, (".separator '\t'\n" + sql + '\n').encode()).decode().splitlines()
    keys = []
    for table in tables:
        pk = query(f"SELECT name FROM pragma_table_info('{table}') WHERE pk > 0 ORDER BY pk;")
        if pk:
            keys.append((table, 'p', ','.join(pk), '', '', '', ''))
        for index in query(f"SELECT name FROM pragma_index_list('{table}') WHERE origin = 'u' ORDER BY name;"):
            cols = query(f"SELECT name FROM pragma_index_info('{index}') ORDER BY seqno;")
            keys.append((table, 'u', ','.join(cols), '', '', '', ''))
        fks = {}
        for line in query(f"SELECT id, \"table\", \"from\", coalesce(\"to\", ''), on_delete, on_update FROM pragma_foreign_key_list('{table}') ORDER BY id, seq;"):
            n, ref, col, to, delete, update = line.split('\t')
            fks.setdefault(n, (ref, [], [], delete, update))
            fks[n][1].append(col)
            fks[n][2].append(to)
        for ref, cols, tos, delete, update in fks.values():
            if not all(tos):
                tos = query(f"SELECT name FROM pragma_table_info('{ref}') WHERE pk > 0 ORDER BY pk;")
            keys.append((table, 'f', ','.join(cols), ref, ','.join(tos), delete, update))
    return sorted(keys)


def iso_date(text):
    """PostgreSQL date text as the ISO 8601 text of date-to-text."""
    date, bc = (text[:-3], True) if text.endswith(' BC') else (text, False)
    year, rest = date.split('-', 1)
    year = 1 - int(year) if bc else int(year)
    return (f'-{-year:04d}' if year < 0 else f'{year:04d}') + '-' + rest


def iso_time(text, zone):
    date, time = text.split(' ', 1)
    if zone:
        assert time.endswith('+00'), text
        time = time[:-3]
    clock, _, fraction = time.partition('.')
    return f'{iso_date(date)}T{clock}.{fraction.ljust(6, "0")}' + ('Z' if zone else '')


def canonical_json(text):
    """JSON text by value: object member order and number spelling aside, as JSONB keeps it."""
    value = json.loads(text, parse_float=decimal.Decimal, parse_int=decimal.Decimal)
    return json.dumps(value, sort_keys=True, default=lambda n: repr(n.normalize()))


# What each PostgreSQL type becomes in SQLite, pinned here rather than read from the result.
PG_TO_SQLITE_TYPE = {'int2': 'INTEGER', 'int4': 'INTEGER', 'int8': 'INTEGER', 'bool': 'INT', 'float4': 'REAL',
                     'float8': 'REAL', 'bytea': 'BLOB'}


def expected_sqlite(udt, text):
    """What each PostgreSQL type's rule stores in SQLite, derived from PostgreSQL's own values."""
    if text is None:
        return ('null', None)
    if udt in ('int2', 'int4', 'int8'):
        return ('integer', int(text))
    if udt == 'bool':
        return ('integer', 1 if text in ('t', 'true') else 0)
    if udt == 'float4':
        # SQLite holds the double whose value is the float4's: the same value, widened.
        return ('real', struct.pack('>d', struct.unpack('>f', bytes.fromhex(text))[0]).hex())
    if udt == 'float8':
        return ('real', text)
    if udt == 'bytea':
        return ('blob', bytes.fromhex(text[2:]))
    if udt == 'date':
        return ('text', iso_date(text))
    if udt in ('timestamp', 'timestamptz'):
        return ('text', iso_time(text, udt == 'timestamptz'))
    if udt == 'jsonb':
        return ('jsonb', canonical_json(text))
    return ('text', text)   # text, varchar, numeric (positional, NaN and infinities by name), uuid, json


def sqlite_affinity(declared):
    """SQLite's own affinity rules for a declared type."""
    t = declared.upper()
    if 'INT' in t:
        return 'INTEGER'
    if any(k in t for k in ('CHAR', 'CLOB', 'TEXT')):
        return 'TEXT'
    if t == '' or 'BLOB' in t or t == 'ANY':
        return 'BLOB'
    if any(k in t for k in ('REAL', 'FLOA', 'DOUB')):
        return 'REAL'
    return 'NUMERIC'


def expected_pg_type(declared, kinds):
    """The PostgreSQL type each SQLite declared type becomes, pinned from the rules: a DATE,
    DATETIME or JSON column holding only text keeps text."""
    if declared.upper() in ('DATE', 'DATETIME', 'JSON') and kinds <= {'text', 'null'}:
        return 'text'
    return {'INTEGER': 'int8', 'TEXT': 'text', 'REAL': 'float8', 'NUMERIC': 'numeric', 'BLOB': 'bytea'}[sqlite_affinity(declared)]


def expected_pg(udt, cell):
    """What PostgreSQL holds for a SQLite value under its rule."""
    kind, value = cell
    if kind == 'null':
        return None
    if udt == 'int8':
        assert kind == 'integer', cell
        return ('int', value)
    if udt == 'float8':
        assert kind == 'real', cell
        return ('float', value)
    if udt == 'numeric':
        assert kind in ('integer', 'real'), cell
        if kind == 'real':
            number = struct.unpack('>d', bytes.fromhex(value))[0]
            if number in (float('inf'), float('-inf')):
                return ('decimal', 'Infinity' if number > 0 else '-Infinity')
            return ('decimal', decimal.Decimal(repr(number)))
        return ('decimal', decimal.Decimal(value))
    if udt == 'bytea':
        assert kind == 'blob', cell
        return ('bytes', value)
    assert udt == 'text' and kind == 'text', (udt, cell)
    return ('text', value)


def pg_value(udt, text):
    if text is None:
        return None
    def number(t):
        return ('decimal', t if t in ('Infinity', '-Infinity', 'NaN') else decimal.Decimal(t))
    return {'int8': lambda t: ('int', int(t)), 'float8': lambda t: ('float', t),
            'numeric': number, 'bytea': lambda t: ('bytes', bytes.fromhex(t[2:])),
            'text': lambda t: ('text', t)}[udt](text)


def application(root, convert):
    """Twenty tables of each engine with an ordinary application's declared types: loaded into
    the native engine, dumped by its own tool, converted to the other engine, loaded there, the
    destination types checked against the rules, and every value compared by query (reals and
    floats by their stored bits) with what its rule says. Then the refused and the strict cases."""
    fixtures = Path(__file__).resolve().parent
    # PostgreSQL to SQLite.
    with engines.private_pg(root):
        engines.psql(root, (fixtures/'application-pg.sql').read_bytes())
        (root/'app-pg.sql').write_bytes(engines.pgdump(root, 'postgres', '--no-owner', '--no-acl'))
        report = convert('sql-pg', 'sql-sqlite', 'app-pg.sql', 'pg-to-sqlite')['convenience']['sql']
        assert report['excluded'] == [], report
        assert report['omitted'].get('default_clause', 0) >= 2 and report['omitted'].get('check_clause', 0) >= 2, report
        # pg_dump's own header comes first: strict reading stops at its opening comment, by
        # class. Each clause class on its own is refused in the commands case.
        convert('sql-pg', 'sql-sqlite', 'app-pg.sql', 'pg-strict', '--strict', fail='strict dump reading refuses comment')
        engines.sqlite(root, 'pg-to-sqlite.db', (root/'pg-to-sqlite/result.sql').read_bytes())
        tables = engines.psql(root, b"COPY (SELECT tablename FROM pg_tables WHERE schemaname='public' ORDER BY 1) TO STDOUT;").decode().split()
        assert len(tables) == 20, tables
        # pg_dump writes every key after the rows; each arrives at the destination.
        source_keys = pg_keys(root)
        assert len(source_keys) == 39 and {k[1] for k in source_keys} == {'p', 'u', 'f'}, source_keys
        assert sqlite_keys(root, 'pg-to-sqlite.db', tables) == source_keys, (source_keys, sqlite_keys(root, 'pg-to-sqlite.db', tables))
        print('PostgreSQL to SQLite: 20 tables,', len(source_keys), 'primary, unique and foreign keys loaded', flush=True)
        # The reviewer's order exactly: a table, its row, then its key; and keys of two tables.
        late = root/'late'
        late.mkdir()
        engines.psql(root, b'CREATE DATABASE late;')
        engines.psql(root, LATE_KEYS.encode(), 'late')
        (root/'late.sql').write_bytes(engines.pgdump(root, 'late', '--no-owner', '--no-acl'))
        dumped = (root/'late.sql').read_text()
        assert dumped.index('COPY public.parent') < dumped.index('ADD CONSTRAINT parent_pkey'), dumped
        late_keys = pg_keys(root, 'late')
        convert('sql-pg', 'sql-sqlite', 'late.sql', 'late-sqlite')
        engines.sqlite(root, 'late.db', (root/'late-sqlite/result.sql').read_bytes())
        assert sqlite_keys(root, 'late.db', ['child', 'pair', 'parent']) == late_keys, late_keys
        assert {k[5:] for k in late_keys if k[1] == 'f'} == {('CASCADE', 'NO ACTION'), ('SET NULL', 'CASCADE')}, late_keys
        values = 0
        for table in tables:
            columns = pg_columns(root, table)
            names = [name for name, _ in columns]
            declared = sqlite_declared(root, 'pg-to-sqlite.db', table)
            assert declared == [PG_TO_SQLITE_TYPE.get(udt, 'TEXT') for _, udt in columns], (table, declared)
            source = [[expected_sqlite(udt, text) for (_, udt), text in zip(columns, row)]
                      for row in pg_rows(root, table, columns)]
            loaded = sqlite_rows(root, 'pg-to-sqlite.db', table, names)
            for row in loaded:
                for i, (kind, value) in enumerate(row):
                    if columns[i][1] == 'jsonb' and kind == 'text':
                        row[i] = ('jsonb', canonical_json(value))
            assert sorted(map(repr, source)) == sorted(map(repr, loaded)), (table, source, loaded)
            values += sum(len(row) for row in source)
        print('PostgreSQL to SQLite: 20 tables,', values, 'values compared by query', flush=True)
    # SQLite to PostgreSQL.
    engines.sqlite(root, 'app.db', (fixtures/'application-sqlite.sql').read_bytes())
    (root/'app-sqlite.sql').write_bytes(engines.sqlite(root, 'app.db', b'.dump\n'))
    report = convert('sql-sqlite', 'sql-pg', 'app-sqlite.sql', 'sqlite-to-pg')['convenience']['sql']
    assert report['excluded'] == [], report
    assert report['rules'].get('date-text-to-text', 0) > 0 and report['rules'].get('json-text-to-text', 0) > 0, report
    assert report['omitted'].get('default_clause', 0) >= 1 and report['omitted'].get('check_clause', 0) >= 1, report
    # The shell's own header comes first: strict reading stops at its PRAGMA, a session setting.
    convert('sql-sqlite', 'sql-pg', 'app-sqlite.sql', 'sqlite-strict', '--strict', fail='strict dump reading refuses session')
    tables = engines.sqlite(root, 'app.db', b"SELECT name FROM sqlite_schema WHERE type='table' ORDER BY 1;").decode().split()
    assert len(tables) == 20, tables
    source_keys = sqlite_keys(root, 'app.db', tables)
    assert len(source_keys) == 38 and {k[1] for k in source_keys} == {'p', 'u', 'f'}, source_keys
    # The SQLite file converted from the late-key PostgreSQL dump, dumped by the shell, back to PostgreSQL.
    (root/'late-back.sql').write_bytes(engines.sqlite(root, 'late.db', b'.dump\n'))
    convert('sql-sqlite', 'sql-pg', 'late-back.sql', 'late-pg')
    dbroot = root/'pg-target'
    dbroot.mkdir()
    with engines.private_pg(dbroot):
        engines.psql(dbroot, b'CREATE DATABASE late;')
        engines.psql(dbroot, (root/'late-pg/result.sql').read_bytes(), 'late')
        assert pg_keys(dbroot, 'late') == late_keys, (pg_keys(dbroot, 'late'), late_keys)
        engines.psql(dbroot, (root/'sqlite-to-pg/result.sql').read_bytes())
        assert pg_keys(dbroot) == source_keys, (pg_keys(dbroot), source_keys)
        print('SQLite to PostgreSQL: 20 tables,', len(source_keys), 'primary, unique and foreign keys loaded', flush=True)
        values = 0
        for table in tables:
            columns = pg_columns(dbroot, table)
            names = [name for name, _ in columns]
            source = sqlite_rows(root, 'app.db', table, names)
            declared = sqlite_declared(root, 'app.db', table)
            kinds = [{row[i][0] for row in source} for i in range(len(names))]
            assert [udt for _, udt in columns] == [expected_pg_type(d, k) for d, k in zip(declared, kinds)], (table, columns, declared)
            expected = [[expected_pg(udt, cell) for (_, udt), cell in zip(columns, row)] for row in source]
            loaded = [[pg_value(udt, text) for (_, udt), text in zip(columns, row)]
                      for row in pg_rows(dbroot, table, columns)]
            assert sorted(map(repr, expected)) == sorted(map(repr, loaded)), (table, expected, loaded)
            values += sum(len(row) for row in source)
        print('SQLite to PostgreSQL: 20 tables,', values, 'values compared by query', flush=True)
    # Refused as decided: textual booleans, mixed untyped and STRICT ANY values name the
    # formats, table, row and column and the plain-rows next step.
    for name, sql, where in [
        ('bool', "CREATE TABLE f(id INTEGER PRIMARY KEY, ok BOOLEAN); INSERT INTO f VALUES(1,1),(2,'true');",
         'table f: row 1 column ok under numeric-affinity-to-numeric'),
        ('untyped', "CREATE TABLE u(id INTEGER PRIMARY KEY, v); INSERT INTO u VALUES(1,X'00'),(2,'text');",
         'table u: row 1 column v under blob-affinity-to-bytea'),
        ('any', "CREATE TABLE a(id INTEGER PRIMARY KEY, v ANY) STRICT; INSERT INTO a VALUES(1,X'00'),(2,5);",
         'table a: row 1 column v under blob-affinity-to-bytea'),
        ('mixed-date', "CREATE TABLE d(id INTEGER PRIMARY KEY, at DATETIME); INSERT INTO d VALUES(1,'2024-05-01 10:00:00'),(2,1714557600);",
         'table d: row 0 column at under numeric-affinity-to-numeric'),
    ]:
        engines.sqlite(root, name + '.db', sql.encode())
        (root/(name + '.sql')).write_bytes(engines.sqlite(root, name + '.db', b'.dump\n'))
        convert('sql-sqlite', 'sql-pg', name + '.sql', 'refused-' + name, fail='sql-sqlite to sql-pg, ' + where)
    print('SQLite to PostgreSQL: textual booleans, mixed untyped, STRICT ANY and mixed DATETIME values refused', flush=True)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='regen-sql-') as tmp:
        run(Path(tmp), sys.argv[1], sys.argv[2])
