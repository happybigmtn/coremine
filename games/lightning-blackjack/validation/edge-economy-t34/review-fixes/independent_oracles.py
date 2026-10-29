"""Independent Decimal directed bound and semantic-only fixture migration audit."""
from pathlib import Path
from decimal import Decimal as D, getcontext, ROUND_CEILING, ROUND_FLOOR
from collections import OrderedDict
import hashlib,json
getcontext().prec=100
base=Path(__file__).resolve().parent
q=(((-D('0.005')).exp()+D('0.0025').exp())/2).ln()*D(10)**18
minimum=int(q.to_integral_value(rounding=ROUND_CEILING))
maximum=int(q.to_integral_value(rounding=ROUND_FLOOR))+10
assert (minimum,maximum)==(-1242968766479430,-1242968766479421)
underbound=minimum-1
assert D(underbound)<q and abs(D(underbound)/D(10)**18-q/D(10)**18)<D('1e-15')
mutant=-1242968766479439
assert mutant<minimum and abs(D(mutant)/D(10)**18-q/D(10)**18)<D('1e-15')
print('Decimal100 exact K*1e18:',q)
print('directed-up inclusive integer bounds:',minimum,maximum)
print('old symmetric tolerance wrongly accepts:',underbound,'and mutation',mutant)
digest=lambda x:hashlib.sha256(json.dumps(x,separators=(',',':'),ensure_ascii=False).encode()).hexdigest()
old_policy=OrderedDict(name='EDGE-1',profile='testnet',kappa=1,fresh_shoe_decks=8,craps_window_rolls=1)
new_policy=OrderedDict(old_policy,lightning_carry_life_epochs=7)
old_hash,new_hash=digest(old_policy),digest(new_policy)
assert old_hash=='13e8ae4d974cf96d44fa64374acb44cd11088bf7d6597e37eea07e1793405a49'
print('global policy hash:',old_hash,'->',new_hash)
old=[json.loads(x) for x in (base/'legacy-american-roulette-tracer.jsonl').read_text().splitlines()]
new=[json.loads(x) for x in Path('tests/fixtures/economy/american-roulette-tracer.jsonl').read_text().splitlines()]
assert len(old)==len(new) and old[0]==new[0]
changes=[]
for index,(before,after) in enumerate(zip(old[1:],new[1:]),1):
 assert before['event_id']==after['event_id']
 assert before['payload_hash']==digest(before['event'])
 assert after['payload_hash']==digest(after['event'])
 expected=json.loads(json.dumps(before))
 event=expected['event']
 if event['type']=='policy_activated':
  assert event['policy_hash']==old_hash;event['policy_hash']=new_hash
 if event['type']=='accepted':
  quote=event['quote'];terms=quote['terms']
  assert quote['id']==digest(terms) and terms['policy_hash']==old_hash
  terms['policy_hash']=new_hash;quote['id']=digest(terms)
  assert 'carry_life_epochs' not in terms
 expected['payload_hash']=digest(event)
 assert expected==after,('non-derived semantic change',index)
 if before!=after:changes.append(index)
 # Restore original policy metadata and prove the original event's payload/quote identity.
 restored=json.loads(json.dumps(after));e=restored['event']
 if e['type']=='policy_activated':e['policy_hash']=old_hash
 if e['type']=='accepted':e['quote']['terms']['policy_hash']=old_hash;e['quote']['id']=digest(e['quote']['terms'])
 restored['payload_hash']=digest(e)
 assert restored==before
print('fixture:',len(new)-1,'events; changed sequences',changes)
print('Only global policy, dependent quote IDs, and dependent payload hashes changed; all semantics identical.')
print('Old logs remain authentic under original identities; current policy verification deliberately requires re-quote.')
