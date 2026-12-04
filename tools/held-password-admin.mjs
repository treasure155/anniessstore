#!/usr/bin/env node
// TechAlpha Hub only: make an Edit Held Password reset code for one customer.
//
//   npm run held-password -- issue HR-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XX [--days 2] [--note "Iya Bisi Supermarket"]
//   npm run held-password -- list
//
// The customer's app shows the HR- request code (Settings → Security & recovery →
// Edit Held Password → Forgot it). The HOLD- code made here works only on that
// computer or phone, only for that request, only once, and only until it expires.
// It is signed with the licence private key in ~/.estock-keys, which never leaves
// this computer; the app checks it with the public key built into it.
import { existsSync, readFileSync, appendFileSync, mkdirSync } from 'node:fs';
import { createHash, createPrivateKey, sign } from 'node:crypto';
import { join } from 'node:path';
import { KEY_DIR, LICENSE_PRIVATE, b32encode, b32decode, dayNumber, dayToDate } from './common.mjs';

const RESET_FORMAT = 0x53;
const LOG = join(KEY_DIR, 'held-password-reset-codes.csv');
const [cmd, ...args] = process.argv.slice(2);
const flag = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };
const group = (s, n) => s.match(new RegExp(`.{1,${n}}`, 'g')).join('-');
const fail = (msg) => { console.error(`✘ ${msg}`); process.exit(1); };

if (cmd === 'list') {
  if (!existsSync(LOG)) { console.log('No reset codes issued yet.'); process.exit(0); }
  console.log(readFileSync(LOG, 'utf8'));
  process.exit(0);
}
if (cmd !== 'issue' || !args[0] || args[0].startsWith('--')) {
  console.log('Usage:\n  npm run held-password -- issue HR-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XX [--days 2] [--note "Business name"]\n  npm run held-password -- list');
  process.exit(1);
}
if (!existsSync(LICENSE_PRIVATE)) fail(`No signing key at ${LICENSE_PRIVATE}. Use the computer that has your ~/.estock-keys folder.`);

const cleaned = args[0].toUpperCase().replace(/^HR/, '').replace(/[^0-9A-Z]/g, '');
let raw;
try { raw = b32decode(cleaned); } catch (e) { fail(`Request code: ${e.message}`); }
if (raw.length !== 16) fail('That request code is the wrong length. Ask the customer to copy the whole HR- code.');
const install = raw.slice(0, 10), nonce = raw.slice(10, 15);
const check = createHash('sha256').update(Buffer.concat([install, nonce])).digest()[0];
if (raw[15] !== check) fail('That request code has a typing mistake (check letter does not match). Ask the customer to copy and paste it.');

const days = flag('--days') ? Number(flag('--days')) : 2;
if (!Number.isInteger(days) || days < 1 || days > 7) fail('--days must be a whole number from 1 to 7');
const note = (flag('--note') || '').replace(/[\r\n,]/g, ' ').trim();
const today = dayNumber(new Date());
const payload = Buffer.alloc(20);
payload[0] = RESET_FORMAT;
Buffer.from(install).copy(payload, 1);
Buffer.from(nonce).copy(payload, 11);
payload.writeUInt16BE(today, 16);
payload.writeUInt16BE(today + days, 18);
const signature = sign(null, payload, createPrivateKey(readFileSync(LICENSE_PRIVATE)));
const code = 'HOLD-' + group(b32encode(Buffer.concat([payload, signature])), 8);
const installId = group(b32encode(install), 4);

mkdirSync(KEY_DIR, { recursive: true });
if (!existsSync(LOG)) appendFileSync(LOG, 'issued,install_id,valid_until,note,request_code,reset_code\n');
appendFileSync(LOG, `${dayToDate(today)},${installId},${dayToDate(today + days)},${note},${args[0].toUpperCase()},${code}\n`);

console.log(`\nInstall ID:   ${installId}${note ? `   (${note})` : ''}`);
console.log(`Valid until:  ${dayToDate(today + days)} (one use only)\n`);
console.log(code);
console.log('\nSend the whole HOLD- code above to the customer. They paste it in');
console.log('Settings → Security & recovery → Edit Held Password → Enter reset code,');
console.log('then set a new Edit Held Password. The old password stops working.');
console.log(`Saved in ${LOG}`);
