"""Run review-fix qualification serially in the ticket's private Cargo target."""
from pathlib import Path
import json
import os
import subprocess
import time

base = Path(__file__).resolve().parent
env = dict(os.environ, CARGO_TARGET_DIR=str(Path.cwd() / 'target-local'), CARGO_BUILD_JOBS='2')
commands = [
 ('edge-math-restored-green', ['cargo','test','-p','edge-math']),
 ('member-clippy-green', ['cargo','clippy','-p','edge-math','--all-targets','--','-D','warnings']),
 ('root-clippy-green', ['cargo','clippy','--all-targets','--','-D','warnings']),
 ('root-tests-green', ['cargo','test']),
 ('fmt-check', ['cargo','fmt','--all','--','--check']),
 ('economic-guard', ['scripts/economic-guard']),
 ('economy-doc', ['scripts/check-economy-doc']),
 ('client-doc', ['scripts/check-client-doc']),
 ('par-sheets', ['python3','research/economics/par_sheets.py','--check']),
]
(base/'qualification-commands.json').write_text(json.dumps(commands, indent=2)+'\n')
results=[]
for name, command in commands:
 start=time.time()
 print('START',name,flush=True)
 with (base/f'{name}.log').open('w') as output:
  result=subprocess.run(command,env=env,stdout=output,stderr=subprocess.STDOUT)
 (base/f'{name}.exit').write_text(str(result.returncode)+'\n')
 results.append({'name':name,'exit':result.returncode,'seconds':round(time.time()-start,2)})
 (base/'qualification-results.json').write_text(json.dumps(results,indent=2)+'\n')
 print('END',name,result.returncode,flush=True)
raise SystemExit(any(row['exit'] for row in results))
