// assertPrivateOut(dir): capture output (entry URLs with session tokens, response bodies) must never land
// where git would track it. Inside a work tree the directory must be gitignored; outside any repository
// (a scratch directory) it is accepted. Throws before anything is written.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const nearestExisting = (p) => { while (!fs.existsSync(p)) p = path.dirname(p); return p; };

export function assertPrivateOut(dir) {
  const abs = path.resolve(dir);
  let top;
  try {
    top = execFileSync('git', ['-C', nearestExisting(abs), 'rev-parse', '--show-toplevel'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch { return; } // not in a repository
  try {
    execFileSync('git', ['-C', top, 'check-ignore', '-q', path.join(abs, 'session.json')], { stdio: 'ignore' });
  } catch {
    process.stderr.write(`refusing ${abs}: inside ${top} and not gitignored (captures are private; use research/evidence/games-craps-rea/)\n`);
    throw new Error(`output directory not gitignored: ${abs}`);
  }
}
