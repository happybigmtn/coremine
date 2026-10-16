"""The native C miner must reproduce each separately configured reference vector."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from dataclasses import replace
from coremine.configuration import load
from coremine.vectors import render
from perp_reference import mining
from scripts.perp_miner_local_chain import build_miner

ROOT=Path(__file__).resolve().parents[1]


class ConfiguredVectors(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory=tempfile.TemporaryDirectory(prefix='coremine-vector-build-')
        cls.addClassCleanup(cls.directory.cleanup)
        cls.computer=build_miner(Path(cls.directory.name)/'build')

    def test_both_configurations_regenerate_and_native_miner_reproduces_their_proofs(self):
        observed=[]
        for name in ('prrp-local','copper-local'):
            with self.subTest(configuration=name), tempfile.TemporaryDirectory(prefix='coremine-values-') as directory:
                vector=json.loads((ROOT/'vectors'/f'{name}.json').read_text())
                self.assertEqual(render(ROOT/'configurations'/f'{name}.json'),vector)
                arguments=['--dir',directory,'--chain-id',str(vector['chain_id']),
                    '--mine',vector['mine'],'--modulus',vector['modulus'],'--squarings',str(vector['squarings']),
                    '--rounds',str(vector['rounds']),'--epoch','1','--seed',vector['seed'],
                    '--recipient',vector['recipient'],'--spacing','64','--digit-bits','8']
                computed=subprocess.run([str(self.computer),'run',*arguments],capture_output=True,text=True,check=True)
                result=next(json.loads(line) for line in computed.stdout.splitlines() if json.loads(line)['step']=='result')
                self.assertEqual(result['commitment'],vector['commitment'])
                report='500:0x'+'a7'*32+':1000000003:505'
                proved=subprocess.run([str(self.computer),'prove',*arguments,'--commit-deadline','1000000000',
                    '--settled-blocks','2','--boundary-report',report,'--boundary-report',report],
                    capture_output=True,text=True,check=True)
                steps={step['step']:step for step in map(json.loads,proved.stdout.splitlines())}
                self.assertEqual(steps['release']['y'],vector['result'])
                self.assertEqual(steps['proof']['pi'],vector['proof'])
                self.assertEqual(steps['prime']['hint'],vector['hint'])
                observed.append(vector['commitment'])
        self.assertNotEqual(*observed)

    def test_wrong_chain_deployment_recipient_and_epoch_cannot_reuse_a_valid_configured_proof(self):
        vector=json.loads((ROOT/'vectors/copper-local.json').read_text())
        c=load(ROOT/'configurations/copper-local.json')
        mine=mining.Mine(c['chain_id'],bytes.fromhex(vector['mine'][2:]),int(c['modulus'],16),
            c['squarings'],c['primality_rounds'],c['epoch_budget'])
        records=mining.Records(mine,1)
        records.record_direct(bytes.fromhex(vector['commitment'][2:]))
        recipient=bytes.fromhex(vector['recipient'][2:]);seed=bytes.fromhex(vector['seed'][2:])
        proof_args=(bytes.fromhex(vector['result'][2:]),bytes.fromhex(vector['proof'][2:]),vector['hint'],0,bytes(20))
        accepted=mining.check_proof(mine,1,seed,records,recipient,*proof_args)
        self.assertEqual(accepted.commitment,bytes.fromhex(vector['commitment'][2:]))
        for changed,epoch,owner in [(replace(mine,chain_id=31337),1,recipient),
            (replace(mine,address=bytes.fromhex('44'*20)),1,recipient),
            (mine,2,recipient),(mine,1,bytes.fromhex('55'*20))]:
            with self.subTest(chain=changed.chain_id,contract=changed.address.hex(),epoch=epoch,recipient=owner.hex()):
                with self.assertRaises(mining.Refused):
                    mining.check_proof(changed,epoch,seed,records,owner,*proof_args)
