import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const root = new URL('../', import.meta.url);
const { version } = JSON.parse(readFileSync(new URL('package.json', root), 'utf8'));
const result = execFileSync(process.execPath, [new URL('dist/cli.js', root).pathname, '--version'], {
  cwd: root, encoding: 'utf8', timeout: 15000,
});
assert.equal(result.trim(), version, 'Built CLI must load its runtime dependencies and report its version');
console.log(`Runtime startup verified: Lens ${version}`);
