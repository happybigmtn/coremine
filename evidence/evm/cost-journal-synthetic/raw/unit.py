import sys, unittest
from unittest.mock import patch
import tests.test_perp_miner_local_chain as module
with patch.object(module,'build_contracts',side_effect=AssertionError('compiler forbidden')), \
     patch.object(module,'build_miner',side_effect=AssertionError('C build forbidden')), \
     patch.object(module.LocalChain,'__init__',side_effect=AssertionError('Anvil forbidden')):
    suite=unittest.BaseTestSuite(unittest.defaultTestLoader.loadTestsFromTestCase(module.CostJournalUnitTests))
    result=unittest.TextTestRunner(verbosity=2).run(suite)
    sys.exit(not result.wasSuccessful())
