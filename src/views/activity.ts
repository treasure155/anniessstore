import { call } from '../api';
import { exportCsv } from '../lib/csv';
import { $, debounce, emptyState, errText, esc } from '../lib/dom';
import { dateTimeLabel, isoDate } from '../lib/format';
import { icon } from '../lib/icons';
import { printTable } from '../lib/print-docs';
import type { ActivityPage, ActivityRow } from '../types';
import type { ViewCtx } from './shell';

/** Friendly names for each part of the business that the log covers. */
const AREAS: Record<string, string> = {
  item: 'Items & prices', stock: 'Stock changes', receipt: 'Voided receipts', return: 'Returns', payment: 'Payments taken later',
  pickup: 'Pickup status', customer: 'Customers', staff: 'Staff', settings: 'Settings', category: 'Categories',
  'payment method': 'Payment methods', expense: 'Expenses', supplier: 'Suppliers', recipe: 'Recipes', 'held receipt': 'Held receipts',
  import: 'Excel imports', security: 'Sign-in & security', licence: 'Licence',
};
const areaLabel = (a: string) => AREAS[a] ?? a.charAt(0).toUpperCase() + a.slice(1);
const TONE: Record<string, string> = { deleted: 'bad', voided: 'bad', archived: 'warn', corrected: 'warn', 'authorized decrease': 'warn', returned: 'warn', edited: 'info', added: 'ok', activated: 'ok' };

const PAGE = 100;
const f = { from: '', to: '', area: '', user: '', q: '', offset: 0 };

export async function render(ctx: ViewCtx) {
  ctx.header('Activity log', 'Every edit, change and correction: who did it, when, and what it was before.', `
    <button class="btn btn-ghost" data-print>${icon('print', 16)} Print</button>
    <button class="btn btn-ghost" data-export>${icon('download', 16)} Export</button>`);
  if (typeof ctx.params.area === 'string') f.area = ctx.params.area;
  ctx.main.innerHTML = `<div class="toolbar activity-tools">
      <label class="search-field">${icon('search', 16)}<input type="search" data-q placeholder="Search items, receipts, names…" value="${esc(f.q)}" aria-label="Search the activity log"></label>
      <select data-area aria-label="What changed"><option value="">Everything</option></select>
      <select data-user aria-label="Who"><option value="">Everyone</option></select>
      <label class="date-field"><span>From</span><input type="date" data-from value="${f.from}" max="${isoDate(new Date())}"></label>
      <label class="date-field"><span>To</span><input type="date" data-to value="${f.to}" max="${isoDate(new Date())}"></label>
    </div>
    <p class="muted small" data-count></p>
    <div data-list></div>
    <div class="center pad" data-more hidden><button class="btn btn-ghost" data-load-more>Show more</button></div>`;
  const list = $('[data-list]', ctx.main)!;
  let rows: ActivityRow[] = [];
  let page: ActivityPage | null = null;

  const fillSelects = (p: ActivityPage) => {
    const area = $<HTMLSelectElement>('[data-area]', ctx.main)!;
    const user = $<HTMLSelectElement>('[data-user]', ctx.main)!;
    if (area.options.length === 1) area.insertAdjacentHTML('beforeend', p.areas.map(([a, n]) => `<option value="${esc(a)}">${esc(areaLabel(a))} (${n})</option>`).join(''));
    if (user.options.length === 1) user.insertAdjacentHTML('beforeend', p.users.map((u) => `<option value="${esc(u)}">${esc(u)}</option>`).join(''));
    area.value = f.area; user.value = f.user;
  };

  const rowHtml = (r: ActivityRow) => `<li class="act-row">
    <div class="act-when"><b>${esc(dateTimeLabel(r.created_at))}</b><small>${esc(r.user_name || 'System')}</small></div>
    <div class="act-body">
      <div class="act-top"><span class="act-area">${esc(areaLabel(r.area))}</span><span class="pill pill-${TONE[r.action] ?? 'muted'}">${esc(r.action)}</span>${r.entity_name ? `<b class="act-name">${esc(r.entity_name)}</b>` : ''}</div>
      ${r.summary ? `<p class="act-summary">${esc(r.summary)}</p>` : ''}
      ${r.changes.length ? `<table class="act-changes"><tbody>${r.changes.map((c) => `<tr><th>${esc(c.field)}</th><td><s>${esc(c.from || '(empty)')}</s></td><td>${icon('chevron', 14)}</td><td><b>${esc(c.to || '(empty)')}</b></td></tr>`).join('')}</tbody></table>` : ''}
    </div></li>`;

  const load = async (append = false) => {
    if (!append) { f.offset = 0; list.innerHTML = '<div class="loading"><span></span><span></span><span></span></div>'; }
    try { page = await call<ActivityPage>('list_activity', { filter: { from: f.from, to: f.to, area: f.area, user: f.user, q: f.q, limit: PAGE, offset: f.offset } }); }
    catch (e) { list.innerHTML = emptyState('The activity log could not load', errText(e)); return; }
    fillSelects(page);
    rows = append ? rows.concat(page.rows) : page.rows;
    $('[data-count]', ctx.main)!.textContent = page.total ? `${page.total} entr${page.total === 1 ? 'y' : 'ies'}${rows.length < page.total ? `, showing the newest ${rows.length}` : ''}` : '';
    list.innerHTML = rows.length ? `<ul class="act-list">${rows.map(rowHtml).join('')}</ul>`
      : emptyState('Nothing found', f.q || f.area || f.user || f.from || f.to ? 'Try clearing a filter above.' : 'Edits, price changes, stock corrections, voids and other changes will appear here.');
    $<HTMLElement>('[data-more]', ctx.main)!.hidden = rows.length >= page.total;
  };
  await load();

  const reload = () => { f.from = ($<HTMLInputElement>('[data-from]', ctx.main)!).value; f.to = ($<HTMLInputElement>('[data-to]', ctx.main)!).value; f.area = ($<HTMLSelectElement>('[data-area]', ctx.main)!).value; f.user = ($<HTMLSelectElement>('[data-user]', ctx.main)!).value; void load(); };
  ctx.main.addEventListener('change', (e) => { if ((e.target as HTMLElement).matches('[data-from],[data-to],[data-area],[data-user]')) reload(); });
  $('[data-q]', ctx.main)!.addEventListener('input', debounce((e: Event) => { f.q = (e.target as HTMLInputElement).value; void load(); }, 250));
  $('[data-load-more]', ctx.main)!.addEventListener('click', () => { f.offset = rows.length; void load(true); });

  const flat = (r: ActivityRow) => [dateTimeLabel(r.created_at), r.user_name, areaLabel(r.area), r.action, r.entity_name, [r.summary, ...r.changes.map((c) => `${c.field}: ${c.from || '(empty)'} → ${c.to || '(empty)'}`)].filter(Boolean).join(' · ')];
  $('[data-print]')!.addEventListener('click', () => printTable('Activity log',
    [f.from || f.to ? `${f.from || 'start'} to ${f.to || 'today'}` : 'All dates', f.area ? areaLabel(f.area) : '', f.user].filter(Boolean).join(' · '),
    ['When', 'Who', 'What', 'Action', 'Name', 'Details'], rows.map((r) => flat(r).map((c) => esc(c)))));
  $('[data-export]')!.addEventListener('click', async () => {
    // Export everything that matches the filters, not just the rows on screen.
    const all = await call<ActivityPage>('list_activity', { filter: { from: f.from, to: f.to, area: f.area, user: f.user, q: f.q, limit: 500, offset: 0 } }).catch(() => page);
    exportCsv(`activity-log-${isoDate(new Date())}.csv`, ['When', 'Who', 'What', 'Action', 'Name', 'Details'], (all?.rows ?? rows).map(flat));
  });
}
