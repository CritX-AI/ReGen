# SPDX-License-Identifier: Apache-2.0
import unittest

from pack_frame_controls import pack


class PackedFrameControls(unittest.TestCase):
    def test_standalone_readers_match_viewport(self):
        pack(check=True)
