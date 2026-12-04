// Shared helpers for the admin tools. These run on the admin's computer only.
import { homedir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
export const KEY_DIR = process.env.ESTOCK_KEY_DIR || join(homedir(), '.estock-keys');
export const LICENSE_PRIVATE = join(KEY_DIR, 'license-private.pem');
export const UPDATER_KEY = join(KEY_DIR, 'updater.key');
export const UPDATER_PASSWORD = join(KEY_DIR, 'updater-password.txt');
export const ISSUED_LOG = join(KEY_DIR, 'issued-licences.csv');
export const PUBLIC_KEY_FILE = join(ROOT, 'src-tauri', 'license_public_key.txt');
export const TAURI_CONF = join(ROOT, 'src-tauri', 'tauri.conf.json');
/** The public repo that holds this app's source, builds and releases. */
export const REPO = 'treasure155/anniessstore';

// Crockford base32, identical to src-tauri/src/license.rs.
const ALPHABET = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
export function b32encode(bytes) {
  let out = '', buf = 0, bits = 0;
  for (const b of bytes) {
    buf = (buf << 8) | b; bits += 8;
    while (bits >= 5) { bits -= 5; out += ALPHABET[(buf >> bits) & 31]; }
    buf &= (1 << bits) - 1;
  }
  if (bits > 0) out += ALPHABET[(buf << (5 - bits)) & 31];
  return out;
}
export function b32decode(s) {
  let buf = 0, bits = 0; const out = [];
  for (let c of s.toUpperCase()) {
    if (c === 'O') c = '0'; if (c === 'I' || c === 'L') c = '1';
    const v = ALPHABET.indexOf(c);
    if (v < 0) throw new Error(`Character "${c}" is not allowed`);
    buf = (buf << 5) | v; bits += 5;
    if (bits >= 8) { bits -= 8; out.push((buf >> bits) & 255); buf &= (1 << bits) - 1; }
  }
  return Uint8Array.from(out);
}
export const EPOCH_2024 = Date.UTC(2024, 0, 1);
export const DAY_MS = 86_400_000;
export const dayNumber = (date) => Math.floor((date.getTime() - EPOCH_2024) / DAY_MS);
export const dayToDate = (n) => new Date(EPOCH_2024 + n * DAY_MS).toISOString().slice(0, 10);
