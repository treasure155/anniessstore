/**
 * Edit Held Password: first-time setup (Owner, once), the "forgot it" reset
 * with a TechAlpha Hub code, and the held receipt audit list.
 * Every check happens in the backend; this file only collects input.
 */
import { auth, call } from '../api';
import { $, errText, esc, formValues, modal, toast, withBusy } from '../lib/dom';
import { icon } from '../lib/icons';
import { qty } from '../lib/format';
import { shareWhatsApp } from '../lib/whatsapp';
import { VENDOR } from '../lib/vendor';
import { store } from '../store';
import type { HeldAuditRow, HeldPasswordStatus } from '../types';

export const heldStatus = () => call<HeldPasswordStatus>('held_password_status');

const passwordFields = (first: string) => `
  <label class="field"><span>${first}</span><input name="password" type="password" minlength="8" required autocomplete="new-password"><small>At least 8 characters, and different from your sign-in password.</small></label>
  <label class="field"><span>Type it again</span><input name="confirm" type="password" minlength="8" required autocomplete="new-password"></label>`;

function check(v: Record<string, string>): string {
  if ((v.password ?? '').length < 8) return 'Use at least 8 characters.';
  if (v.password !== v.confirm) return 'The two passwords do not match.';
  return '';
}

/**
 * Shown to the Owner at sign-in until the password exists. It cannot be
 * dismissed: holding receipts stays locked for everyone until it is set.
 */
export function forceHeldPasswordSetup(): Promise<void> {
  return new Promise((resolve) => {
    const m = modal({ title: 'Create the Edit Held Password', size: 'sm', locked: true, body: `<form class="stack" novalidate autocomplete="off">
      <div class="callout callout-warn">${icon('lock', 18)}<div><b>New in version 3.6: protected held receipts</b><span>Once a receipt is held, its quantities can go up but cannot be reduced or removed without this password. Until you create it, sales work normally but nobody can hold a receipt.</span></div></div>
      <p class="muted small">You set this password once. It cannot be changed from the app. If it is ever forgotten, TechAlpha Hub can issue a one-time reset code for this ${'device'} only.</p>
      ${passwordFields('Edit Held Password')}
      <p class="form-error" role="alert" data-err></p>
      <div class="form-actions"><button class="btn btn-primary">${icon('lock', 16)} Save the password</button></div></form>` });
    const form = m.el.querySelector('form')!;
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      const v = formValues(form);
      const err = $('[data-err]', form)!;
      err.textContent = check(v);
      if (err.textContent) return;
      withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
        try { await call('set_held_password', { password: v.password, confirm: v.confirm }); }
        catch (x) { err.textContent = errText(x); return; }
        toast('Edit Held Password saved. Holding receipts is now on.');
        m.close(); resolve();
      });
    });
  });
}

const ACTION: Record<string, string> = {
  created: 'Held', saved: 'Saved', increase: 'Increased', decrease: 'Reduced', authorized_decrease: 'Reduced with password', deleted: 'Deleted with password',
  completed: 'Completed (paid)', note: 'Note', price_change: 'Price changed', discount_change: 'Discount changed', customer_change: 'Customer changed', label_change: 'Renamed',
};

/** The Edit Held Password block inside Settings → Security & recovery. */
export async function heldPasswordSection(box: HTMLElement) {
  const isOwner = auth.session?.role === 'owner';
  const st = await heldStatus();
  const audit = await call<HeldAuditRow[]>('list_held_sale_audit', { limit: 200 }).catch(() => [] as HeldAuditRow[]);
  const important = audit.filter((a) => a.action === 'authorized_decrease' || a.action === 'deleted');
  box.innerHTML = `<section class="sub-panel stack">
      <div><h3>${icon('lock', 17)} Edit Held Password</h3><p class="muted small">Needed to reduce or remove anything on a held receipt, or to delete one. Increases never need it.</p></div>
      <table class="table status-table"><tbody>
        <tr><th>Status</th><td>${st.configured ? '<span class="pill pill-ok">Set</span>' : '<span class="pill pill-bad">Not set: holding receipts is locked</span>'}</td><td class="muted small">${st.configured && st.set_at ? `Set on ${esc(st.set_at)}` : ''}${st.locked_minutes > 0 ? ` <b class="bad-text">Locked for ${st.locked_minutes} more minute(s) after wrong attempts.</b>` : ''}</td></tr>
      </tbody></table>
      ${!isOwner ? '<p class="muted small">Only the Owner can create or reset this password.</p>'
        : !st.configured ? `<button type="button" class="btn btn-primary" data-hp-set>${icon('lock', 16)} Create the Edit Held Password</button>`
        : `<p class="muted small">There is no change button, by design. If the password is forgotten, request a reset code from TechAlpha Hub.</p><div class="row-actions"><button type="button" class="btn btn-ghost" data-hp-forgot>${icon('key', 16)} Forgot the Edit Held Password${st.pending_request ? ' (request open)' : ''}</button></div>`}
    </section>
    <section class="stack">
      <h3>Held receipt changes</h3>
      <p class="muted small">Every reduction or deletion made with the Edit Held Password is kept here with the reason. ${important.length} so far.</p>
      ${audit.length ? `<div class="table-scroll"><table class="table table-compact audit-list"><thead><tr><th>When</th><th>Receipt</th><th>Item</th><th>Change</th><th>Cashier</th><th>Reason</th></tr></thead><tbody>
        ${audit.map((a) => `<tr><td>${esc(a.created_at)}</td><td>${esc(a.receipt_label)}${a.receipt_no ? `<small class="muted">${esc(a.receipt_no)}</small>` : ''}</td>
          <td>${esc(a.product_name || '—')}${a.product_id ? `<small class="muted">held ${qty(a.original_qty)} ${esc(a.unit_label)}</small>` : ''}</td>
          <td><span class="pill ${a.action === 'authorized_decrease' || a.action === 'deleted' ? 'pill-bad' : 'pill-mute'}">${esc(ACTION[a.action] ?? a.action)}</span>${a.product_id && a.action !== 'created' ? `<small class="muted">${qty(a.previous_qty)} → ${qty(a.new_qty)}</small>` : ''}</td>
          <td>${esc(a.username)}${a.authorized_by ? `<small class="muted">authorized</small>` : ''}</td><td>${esc(a.note || a.change_detail || '')}</td></tr>`).join('')}
      </tbody></table></div>` : '<p class="muted small">No held receipts yet.</p>'}
    </section>`;
  $('[data-hp-set]', box)?.addEventListener('click', () => forceHeldPasswordSetup().then(() => heldPasswordSection(box)));
  $('[data-hp-forgot]', box)?.addEventListener('click', () => resetDialog(() => heldPasswordSection(box)));
}

/** Request code → TechAlpha Hub → HOLD- code → new password. */
async function resetDialog(done: () => void, renew = false) {
  let req: { code: string; install_id: string; expires: string };
  try { req = await call('held_reset_request', { renew }); } catch (x) { toast(errText(x), 'error'); return; }
  const biz = store.settings.business_name || '';
  const msg = `Hello ${VENDOR.name}, I need an Edit Held Password reset code for Annies Cosmetics.\nBusiness: ${biz}\nInstall ID: ${req.install_id}\nRequest code: ${req.code}`;
  const m = modal({ title: 'Reset the Edit Held Password', size: 'md', body: `<div class="stack">
    <ol class="steps-list">
      <li><b>Send this request code to TechAlpha Hub.</b> It only works for this ${'device'} and stays open until ${esc(req.expires)}.
        <div class="code-box" data-code>${esc(req.code)}</div>
        <div class="row-actions"><button type="button" class="btn btn-primary btn-sm" data-wa>${icon('chat', 15)} Send on WhatsApp</button><button type="button" class="btn btn-ghost btn-sm" data-copy>Copy</button><button type="button" class="link-btn" data-renew>Make a new request code</button></div></li>
      <li><b>Paste the reset code you receive</b> (it starts with HOLD-). It works once, on this ${'device'}, and expires after a few days.</li>
    </ol>
    <form class="stack" novalidate autocomplete="off">
      <label class="field"><span>Reset code</span><textarea name="code" rows="3" class="code-input" required spellcheck="false" placeholder="HOLD-…"></textarea></label>
      ${passwordFields('New Edit Held Password')}
      <p class="form-error" role="alert" data-err></p>
      <div class="form-actions"><button type="button" class="btn btn-ghost" data-close>Later</button><button class="btn btn-primary">Reset the password</button></div>
    </form></div>` });
  $('[data-wa]', m.el)!.addEventListener('click', () => shareWhatsApp(VENDOR.whatsapp, msg));
  $('[data-copy]', m.el)!.addEventListener('click', () => navigator.clipboard?.writeText(req.code).then(() => toast('Request code copied'), () => toast('Select the code and copy it', 'info')));
  $('[data-renew]', m.el)!.addEventListener('click', () => { m.close(); resetDialog(done, true); });
  const form = m.el.querySelector('form')!;
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const v = formValues(form);
    const err = $('[data-err]', form)!;
    err.textContent = v.code?.trim() ? check(v) : 'Paste the reset code from TechAlpha Hub.';
    if (err.textContent) return;
    withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
      try { await call('held_reset_apply', { code: v.code, password: v.password, confirm: v.confirm }); }
      catch (x) { err.textContent = errText(x); return; }
      toast('Edit Held Password reset. The old password no longer works.');
      m.close(); done();
    });
  });
}
