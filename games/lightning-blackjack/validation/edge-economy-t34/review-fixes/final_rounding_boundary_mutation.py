"""Bias the public fractional cumulant to the nearest incorrect directed bound; strict directed bound must fail."""
from pathlib import Path
import hashlib,os,subprocess
base=Path(__file__).resolve().parent
source=Path('crates/edge-math/src/law.rs')
original=source.read_text()
start=original.index('    pub fn cumulant_fixed_up(')
end=original.index('\n    fn cumulant_with(',start)
body=original[start:end]
needle='''                .map(Fixed::raw)
        })'''
assert body.count(needle)==1
changed=body.replace(needle,'''                .map(Fixed::raw)
        })
        .and_then(|value| value.checked_sub(Fixed::from_raw(2)))''')
command=['cargo','test','-p','edge-math','--test','law','fractional_gain_cumulant_preserves_sub_atomic_potential','--','--exact']
env=dict(os.environ,CARGO_TARGET_DIR=str(Path.cwd()/'target-local'),CARGO_BUILD_JOBS='2')
try:
 source.write_text(original[:start]+changed+original[end:])
 with (base/'final-rounding-boundary-mutation-red.log').open('w') as out:
  result=subprocess.run(command,env=env,stdout=out,stderr=subprocess.STDOUT)
 (base/'final-rounding-boundary-mutation-red.exit').write_text(str(result.returncode)+'\n')
 text=(base/'final-rounding-boundary-mutation-red.log').read_text()
 assert result.returncode!=0 and 'directed-up cumulant: -1242968766479431' in text,text
 print('Mutation rejected by the directed-up assertion; cargo exit',result.returncode)
finally:
 source.write_text(original)
 assert source.read_text()==original
 print('Original law implementation restored; sha256',hashlib.sha256(source.read_bytes()).hexdigest())
