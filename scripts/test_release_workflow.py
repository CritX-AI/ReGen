# SPDX-License-Identifier: Apache-2.0
"""Run the release workflow's structure tests kept under ci/tests."""
from pathlib import Path
import sys
import unittest

TESTS = Path(__file__).resolve().parents[1] / 'ci' / 'tests'
if str(TESTS) not in sys.path:
    sys.path.insert(0, str(TESTS))


def load_tests(loader, tests, pattern):
    return loader.loadTestsFromModule(__import__('test_workflow'))


if __name__ == '__main__':
    unittest.main()
