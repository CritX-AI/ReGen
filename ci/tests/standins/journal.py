# SPDX-License-Identifier: Apache-2.0
"""One ordered journal shared by the stand-ins, observing the caller's log at each request.

With $STANDIN_JOURNAL set, every request a stand-in serves is appended there as one JSON line. With
$STANDIN_OBSERVE naming the file the caller's standard output goes to, each entry also records the
last marker line (BEGIN, START, SEND, END, FINISH) that the caller had flushed when the request
arrived. A test can then assert that a marker was written before the request, not merely before
the request's result was printed.
"""
import json
import os
import re

MARKER = re.compile(r'^(BEGIN|START|SEND|END|FINISH) ')


def last_marker(path):
    if not path or not os.path.exists(path):
        return None
    with open(path, encoding='utf-8', errors='replace') as log:
        lines = [line.rstrip('\n') for line in log if MARKER.match(line)]
    return lines[-1] if lines else None


def record(source, op, target, journal=None, observe=None, **detail):
    journal = journal or os.environ.get('STANDIN_JOURNAL')
    if not journal:
        return
    entry = {'source': source, 'op': op, 'target': target,
             'log': last_marker(observe or os.environ.get('STANDIN_OBSERVE')), **detail}
    with open(journal, 'a', encoding='utf-8') as out:
        out.write(json.dumps(entry) + '\n')
        out.flush()


def read(journal):
    if not os.path.exists(journal):
        return []
    with open(journal, encoding='utf-8') as lines:
        return [json.loads(line) for line in lines]
