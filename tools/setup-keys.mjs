#!/usr/bin/env node
// One-time setup on the admin's Mac for Annies Cosmetics:  npm run setup-keys
//   1. uses the update signing key in ~/.estock-keys (made for eStock; created here if missing),
//   2. writes its PUBLIC half into src-tauri/tauri.conf.json,
//   3. saves the private key and its password as GitHub secrets on treasure155/anniessstore
//      (needs the GitHub CLI `gh`, signed in).
// Safe to run again. The private key never leaves ~/.estock-keys except into GitHub's encrypted secrets.
import { existsSync, mkdirSync, readFileSync, writeFileSync, chmodSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { KEY_DIR, UPDATER_KEY, UPDATER_PASSWORD, TAURI_CONF, ROOT, REPO } from './common.mjs';

const say = (m) => console.log(m);
mkdirSync(KEY_DIR, { recursive: true, mode: 0o700 });

if (!existsSync(UPDATER_KEY)) {
  const password = randomBytes(18).toString('base64url');
  writeFileSync(UPDATER_PASSWORD, password, { mode: 0o600 });
  const r = spawnSync('npx', ['tauri', 'signer', 'generate', '--ci', '-w', UPDATER_KEY, '-p', password], { cwd: ROOT, stdio: 'inherit', shell: process.platform === 'win32' });
  if (r.status !== 0) { console.error('✘ Could not create the update signing key. Run `npm install` first.'); process.exit(1); }
  say(`✔ Created update signing key: ${UPDATER_KEY}`);
} else say(`• Using the existing update signing key: ${UPDATER_KEY}`);
try { chmodSync(UPDATER_KEY, 0o600); } catch { /* Windows */ }

const conf = JSON.parse(readFileSync(TAURI_CONF, 'utf8'));
conf.plugins ??= {}; conf.plugins.updater ??= {};
conf.plugins.updater.pubkey = readFileSync(UPDATER_KEY + '.pub', 'utf8').trim();
writeFileSync(TAURI_CONF, JSON.stringify(conf, null, 2) + '\n');
say('✔ Update public key is in src-tauri/tauri.conf.json');

const gh = spawnSync('gh', ['auth', 'status'], { stdio: 'ignore', cwd: ROOT, shell: process.platform === 'win32' });
if (gh.status === 0) {
  const set = (name, value) => spawnSync('gh', ['secret', 'set', name, '-R', REPO], { input: value, cwd: ROOT, stdio: ['pipe', 'inherit', 'inherit'], shell: process.platform === 'win32' }).status === 0;
  const ok = set('TAURI_SIGNING_PRIVATE_KEY', readFileSync(UPDATER_KEY, 'utf8')) && set('TAURI_SIGNING_PRIVATE_KEY_PASSWORD', readFileSync(UPDATER_PASSWORD, 'utf8'));
  say(ok ? `✔ Saved the two update secrets to ${REPO}` : '✘ Could not save the GitHub secrets (see the message above)');
} else {
  say(`\n! GitHub CLI not signed in (run: gh auth login). Or add these on GitHub → ${REPO} → Settings → Secrets and variables → Actions:`);
  say(`  TAURI_SIGNING_PRIVATE_KEY           = contents of ${UPDATER_KEY}`);
  say(`  TAURI_SIGNING_PRIVATE_KEY_PASSWORD  = contents of ${UPDATER_PASSWORD}`);
}
say(`\nNever put ${KEY_DIR} in the project or on GitHub.`);
