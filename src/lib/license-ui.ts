import { call } from '../api';
import type { LicenseStatus } from '../types';
import { $, errText, esc, modal, toast, withBusy } from './dom';
import { dateLabel } from './format';
import { icon } from './icons';
import { buyLink, keyRequestText, VENDOR } from './vendor';
import { shareWhatsApp } from './whatsapp';
import { openExternal } from './platform';

export interface OnlineLicence { outcome: 'activated' | 'current' | 'none' | 'offline'; message: string; status: LicenseStatus }

/** Asks the TechAlpha Hub website for a licence paid for this computer and activates it. */
export async function fetchOnline(): Promise<OnlineLicence | null> {
  try {
    const r = await call<OnlineLicence>('fetch_online_license');
    if (r.outcome === 'activated') current = r.status;
    return r;
  } catch { return null; }
}

let current: LicenseStatus | null = null;
export const licence = {
  get status() { return current; },
  async refresh(): Promise<LicenseStatus | null> {
    try { current = await call<LicenseStatus>('license_status'); } catch { current = null; }
    return current;
  },
};

const idBlock = (s: LicenseStatus) => `<div class="install-id">
  <span class="field-label">This computer's Install ID</span>
  <div class="install-id-row"><code data-iid>${esc(s.install_id)}</code><button type="button" class="btn btn-ghost btn-sm" data-copy>${icon('check', 15)} Copy</button></div>
  <small class="muted">Send this ID to ${esc(VENDOR.name)}. They will send back a licence key made for this computer only.</small>
</div>`;

/**
 * How to get a licence:
 *  1. Pay online (card, transfer or USSD through Flutterwave on the TechAlpha Hub website).
 *     The app collects the key by itself as soon as the payment is confirmed.
 *  2. Pay by contacting TechAlpha Hub on WhatsApp or email. They issue the key on the website,
 *     and "Get my licence" (or the next start-up) brings it in, no typing needed.
 */
export const vendorBlock = () => `<div class="vendor-box">
  <div class="vendor-head"><b>Pay online and activate instantly</b><span>Card, bank transfer or USSD</span></div>
  <div class="plan-row">${VENDOR.plans.map((p) => `<button type="button" class="plan-btn" data-buy="${p.id}"><b>${esc(p.price)}</b><span>${esc(p.label)}</span></button>`).join('')}</div>
  <div class="online-wait" data-wait hidden>
    <span class="spinner" aria-hidden="true"></span>
    <div><b>Waiting for your payment…</b><small>Finish paying in the browser. This screen activates by itself when the payment is confirmed.</small></div>
  </div>
  <div class="vendor-actions">
    <button type="button" class="btn btn-ghost btn-sm" data-fetch-online>${icon('download', 15)} I have paid · get my licence</button>
  </div>
  <p class="small" data-online-msg role="status"></p>
  <hr class="vendor-sep">
  <div class="vendor-head"><b>Or pay ${esc(VENDOR.name)} directly</b><span>${VENDOR.prices.map(esc).join(' · ')}</span></div>
  <div class="vendor-actions">
    <button type="button" class="btn btn-ghost btn-sm" data-req-wa>${icon('chat', 15)} Request on WhatsApp</button>
    <button type="button" class="btn btn-ghost btn-sm" data-req-mail>${icon('mail', 15)} Email us</button>
  </div>
  <small class="muted">WhatsApp ${esc(VENDOR.phoneDisplay)} · ${esc(VENDOR.email)}. After paying, tap <b>I have paid · get my licence</b> or type the key below.</small>
</div>`;

export function wireVendor(root: HTMLElement, installId: string, onActivated?: (s: LicenseStatus) => void) {
  const business = async () => {
    try { return (await call<{ business_name: string }>('branding')).business_name || ''; } catch { return ''; }
  };
  const msg = $('[data-online-msg]', root);
  const wait = $<HTMLElement>('[data-wait]', root);
  let timer: number | undefined;
  let tries = 0;
  const say = (text: string, ok = false) => { if (msg) { msg.textContent = text; msg.className = `small ${ok ? 'ok-text' : 'muted'}`; } };
  const done = (r: OnlineLicence) => {
    if (timer) clearInterval(timer);
    if (wait) wait.hidden = true;
    say(r.message, true);
    toast(r.message);
    onActivated?.(r.status);
  };
  const check = async (manual: boolean) => {
    if (!root.isConnected) { if (timer) clearInterval(timer); return; }
    const r = await fetchOnline();
    if (!r) { if (manual) say('Could not check right now. Try again in a moment.'); return; }
    if (r.outcome === 'activated') return done(r);
    if (manual) say(r.outcome === 'current' ? r.message : r.outcome === 'offline' ? r.message : `${r.message} If you have just paid, wait a minute and tap again.`);
  };
  root.querySelectorAll<HTMLButtonElement>('[data-buy]').forEach((b) => b.addEventListener('click', async () => {
    let version = '';
    try { version = await (await import('@tauri-apps/api/app')).getVersion(); } catch { /* not in the app */ }
    const opened = await openExternal(buyLink(installId, b.dataset.buy!, await business(), version));
    if (!opened) return;
    if (wait) wait.hidden = false;
    say('');
    // Check every 8 seconds for 20 minutes; the button below checks at once.
    tries = 0;
    if (timer) clearInterval(timer);
    timer = window.setInterval(() => { tries += 1; if (tries > 150) { clearInterval(timer); if (wait) wait.hidden = true; say('Still waiting? Tap "I have paid · get my licence" after paying.'); return; } void check(false); }, 8000);
  }));
  $<HTMLButtonElement>('[data-fetch-online]', root)?.addEventListener('click', (e) => withBusy(e.currentTarget as HTMLButtonElement, () => check(true)));
  $('[data-req-wa]', root)?.addEventListener('click', async () => shareWhatsApp(VENDOR.whatsapp, keyRequestText(installId, await business())));
  $('[data-req-mail]', root)?.addEventListener('click', async () => {
    const url = `mailto:${VENDOR.email}?subject=${encodeURIComponent(`Annies Cosmetics licence key: ${installId}`)}&body=${encodeURIComponent(keyRequestText(installId, await business()))}`;
    await openExternal(url);
  });
}

const keyForm = (s: LicenseStatus) => `<form class="stack" data-activate>
  ${idBlock(s)}
  ${vendorBlock()}
  <label class="field"><span>Or type a licence key</span><textarea name="key" rows="3" required spellcheck="false" autocapitalize="characters" placeholder="ESTK-XXXXXXXX-XXXXXXXX-…" class="mono-input"></textarea></label>
  ${s.can_activate ? '' : '<p class="form-error">This copy was built without the provider\'s public key and cannot be activated. Install the official version.</p>'}
  <p class="form-error" role="alert" data-err></p>
  <button class="btn btn-primary btn-lg btn-block" ${s.can_activate ? '' : 'disabled'}>${icon('key', 18)} Activate</button>
</form>`;

function wire(root: HTMLElement, done: (s: LicenseStatus) => void) {
  wireVendor(root, $('[data-iid]', root)?.textContent ?? '', done);
  $('[data-copy]', root)?.addEventListener('click', async () => {
    const id = $('[data-iid]', root)!.textContent ?? '';
    try { await navigator.clipboard.writeText(id); toast('Install ID copied'); }
    catch { const r = document.createRange(); r.selectNodeContents($('[data-iid]', root)!); getSelection()?.removeAllRanges(); getSelection()?.addRange(r); toast('Press Ctrl+C (or Cmd+C) to copy', 'info'); }
  });
  const form = $<HTMLFormElement>('[data-activate]', root)!;
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const err = $('[data-err]', form)!;
    err.textContent = '';
    withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
      try {
        const s = await call<LicenseStatus>('activate_license', { key: (form.elements.namedItem('key') as HTMLTextAreaElement).value });
        current = s;
        toast(s.expires_on ? `Activated until ${dateLabel(s.expires_on)}` : 'Annies Cosmetics is activated. Thank you!');
        done(s);
      } catch (x) { err.textContent = errText(x); }
    });
  });
}

/** Full-page lock shown when the trial or a licence has ended. Data is kept safe; nothing is deleted. */
export function renderLicenceScreen(root: HTMLElement, s: LicenseStatus, onActivated: () => void) {
  root.innerHTML = `<main class="auth">
    <aside class="auth-side">
      <div class="auth-side-top"><img class="auth-logo" src="/logo-mark.png" alt=""><span>Annies Cosmetics</span></div>
      <div class="auth-side-copy"><h1>Activate to keep selling</h1><p>Your sales, stock and customers are safe on this computer. Enter a licence key to carry on where you stopped.</p></div>
      <div></div>
    </aside>
    <section class="auth-main"><div class="auth-form stack">
      <div><h2>${s.state === 'expired' && s.expires_on ? 'Your licence has ended' : 'Your free trial has ended'}</h2><p class="muted">${esc(s.message)}</p></div>
      ${keyForm(s)}
    </div></section></main>`;
  wire(root, () => onActivated());
}

/** Activation dialog used from Settings and the trial banner. */
export function activationDialog(s: LicenseStatus, after?: (s: LicenseStatus) => void) {
  const m = modal({ title: 'Activate Annies Cosmetics', subtitle: s.state === 'trial' ? `${s.trial_days_left} day${s.trial_days_left === 1 ? '' : 's'} of the free trial left` : '', size: 'md', body: keyForm(s) });
  wire(m.el, (next) => { m.close(); after?.(next); });
}
