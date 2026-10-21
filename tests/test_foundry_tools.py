"""The local-chain scripts find Foundry's tools on any machine, not only at one developer's home path."""
import os
import stat
import tempfile
import unittest
from pathlib import Path

from scripts.perp_miner_local_chain import foundry_tool


class FoundryToolTests(unittest.TestCase):
    def test_an_environment_variable_names_the_tool(self):
        self.assertEqual(foundry_tool('anvil', {'ANVIL': '/opt/foundry/anvil', 'PATH': ''}), '/opt/foundry/anvil')
        self.assertEqual(foundry_tool('forge', {'FORGE': '/opt/foundry/forge', 'PATH': ''}), '/opt/foundry/forge')

    def test_the_tool_on_path_comes_next(self):
        with tempfile.TemporaryDirectory() as directory:
            tool = Path(directory) / 'anvil'
            tool.write_text('#!/bin/sh\n')
            tool.chmod(stat.S_IRWXU)
            self.assertEqual(foundry_tool('anvil', {'PATH': directory}), str(tool))

    def test_foundryup_default_location_is_the_fallback(self):
        self.assertEqual(foundry_tool('forge', {'PATH': '', 'HOME': '/home/someone'}),
                         '/home/someone/.foundry/bin/forge')


if __name__ == '__main__':
    unittest.main()
