"""One owned-bank reverted creation; generic journal plumbing, not proof failure economics."""
import json,sys
from pathlib import Path
from coremine.local_demo import CostJournal
from scripts.perp_miner_local_chain import LocalChain,LocalTransactionError
capture=Path(sys.argv[1]);journal_path=capture/'failed-creation-cost.jsonl'
request={'data':'0x60006000fd','gas':hex(100_000)}
with LocalChain(hardfork='cancun') as chain:
    sender=chain.accounts[0]
    before=int(chain.rpc('eth_getBalance',[sender,'latest']),16)
    nonce_before=int(chain.rpc('eth_getTransactionCount',[sender,'latest']),16)
    try:
        with CostJournal(journal_path,'owned synthetic reverted creation') as journal:
            journal.context('deploy',cycle=None)
            chain.transaction_observer=journal.observe
            chain.send(request)
    except LocalTransactionError as failure:
        assert isinstance(failure,RuntimeError)
        assert str(failure)==f'Local transaction was refused: {request}'
        receipt=chain.rpc('eth_getTransactionReceipt',[failure.transaction_hash])
        assert receipt==failure.receipt and receipt['status']=='0x0'
        transaction=chain.transaction(failure.transaction_hash)
        assert receipt['transactionHash']==transaction['hash']==failure.transaction_hash
        assert transaction['input']==request['data']
        after=int(chain.rpc('eth_getBalance',[sender,'latest']),16)
        nonce_after=int(chain.rpc('eth_getTransactionCount',[sender,'latest']),16)
        fee=int(receipt['gasUsed'],16)*int(receipt['effectiveGasPrice'],16)
        assert before-after==fee and nonce_after==nonce_before+1
        rows=[json.loads(line) for line in journal_path.read_text().splitlines()]
        assert [row['kind'] for row in rows]==['run_started','intent','submitted','mined','transaction_details','run_aborted']
        assert rows[2]['transaction_hash']==failure.transaction_hash
        assert rows[3]['receipt']==receipt and rows[3]['status']=='failed' and rows[3]['category']=='failure'
        assert rows[3]['fee_wei']==str(fee) and rows[4]['transaction']==transaction
        assert rows[-1]['receipt']==receipt and rows[-1]['transaction_hash']==failure.transaction_hash
        assert all(rows[4][field] is None for field in ('native_deposit_wei','native_refund_wei'))
        assert journal_path.stat().st_mode&0o777==0o600
        assert len(chain.transactions_from(sender))==1
        print(json.dumps({'scope':'one owned reverted creation/journal abort only','receipt':receipt,'transaction':transaction,
            'error_type':type(failure).__name__,'message':str(failure),'fee_wei':str(fee),'payer_before_wei':str(before),
            'payer_after_wei':str(after),'nonce_before':nonce_before,'nonce_after':nonce_after,'journal_records':len(rows)},indent=2))
    else:
        raise AssertionError('Reverting init code must produce a mined refusal, never success')
