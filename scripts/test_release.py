# SPDX-License-Identifier: Apache-2.0
"""Run the release script tests kept under ci/tests (plan, inventory, publication and stand-ins)."""
from pathlib import Path
import sys
import unittest

TESTS = Path(__file__).resolve().parents[1] / 'ci' / 'tests'
if str(TESTS) not in sys.path:
    sys.path.insert(0, str(TESTS))
MODULES = ('test_plan', 'test_inventory', 'test_publish', 'test_crates', 'test_image', 'test_contract',
           'test_seal', 'test_editor_assets')


def load_tests(loader, tests, pattern):
    suite = unittest.TestSuite()
    for name in MODULES:
        suite.addTests(loader.loadTestsFromModule(__import__(name)))
    return suite


if __name__ == '__main__':
    unittest.main()
