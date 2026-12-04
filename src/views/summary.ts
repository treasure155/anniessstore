import { call } from '../api';
import { exportCsv, nairaPlain } from '../lib/csv';
import { $, emptyState, errText, esc } from '../lib/dom';
import { dateLabel, money, qty } from '../lib/format';
import { icon } from '../lib/icons';
import { printTable } from '../lib/print-docs';
import { store } from '../store';
import type { BusinessSummary, ItemPerformance, NamedTotal, PeriodRow, PeriodTotals } from '../types';
import type { ViewCtx } from './shell';

const margin = (t: PeriodTotals) => (t.sales_kobo > 0 ? Math.round((t.profit_kobo / t.sales_kobo) * 100) : 0);
const bad = (k: number) => (k < 0 ? 'is-bad' : '');

/** All-time summary: everything the business has sold, earned and spent since its first sale. */
export async function render(ctx: ViewCtx) {
  ctx.header('All-time summary', 'Every sale, profit and expense since you started, plus what is on your shelves now.', `
    <button class="btn btn-ghost" data-print>${icon('print', 16)} Print</button>
    <button class="btn btn-ghost" data-export>${icon('download', 16)} Export</button>`);
  ctx.main.innerHTML = '<div class="loading"><span></span><span></span><span></span></div>';
  let d: BusinessSummary;
  try { d = await call<BusinessSummary>('business_summary'); }
  catch (e) { ctx.main.innerHTML = emptyState('The summary could not load', errText(e)); return; }
  const a = d.all_time;
  const perDay = Math.round(a.sales_kobo / Math.max(1, d.days_trading));

  const periodTable = (rows: PeriodRow[], first: string) => rows.length ? `<div class="table-scroll"><table class="table table-click">
    <thead><tr><th>${first}</th><th class="num">Receipts</th><th class="num">Sales</th><th class="num">Profit</th><th class="num">Expenses</th><th class="num">Net profit</th><th class="num">Margin</th></tr></thead>
    <tbody>${rows.map((r) => `<tr data-range="${r.from}|${r.to}" tabindex="0" title="Open in Reports"><td><b>${esc(r.label)}</b></td><td class="num">${r.totals.receipts}</td><td class="num">${money(r.totals.sales_kobo)}</td>
      <td class="num ${bad(r.totals.profit_kobo)}">${money(r.totals.profit_kobo)}</td><td class="num">${money(r.totals.expenses_kobo)}</td>
      <td class="num"><b class="${r.totals.net_profit_kobo < 0 ? 'bad-text' : ''}">${money(r.totals.net_profit_kobo)}</b></td><td class="num">${margin(r.totals)}%</td></tr>`).join('')}</tbody></table></div>`
    : '<p class="muted pad">No sales yet.</p>';
  const itemTable = (rows: ItemPerformance[]) => rows.length ? `<div class="table-scroll"><table class="table">
    <thead><tr><th>${esc(store.label('item'))}</th><th class="num">Sold</th><th class="num">Sales</th><th class="num">Profit</th></tr></thead>
    <tbody>${rows.map((i) => `<tr><td>${esc(i.name)}</td><td class="num">${qty(i.quantity)} <small class="muted">${esc(i.unit)}</small></td><td class="num">${money(i.revenue_kobo)}</td><td class="num"><b class="${i.profit_kobo < 0 ? 'bad-text' : ''}">${money(i.profit_kobo)}</b></td></tr>`).join('')}</tbody></table></div>`
    : '<p class="muted pad">Nothing sold yet.</p>';
  const share = (rows: NamedTotal[], title: string, sub: string) => {
    const total = rows.reduce((s, x) => s + x.total_kobo, 0) || 1;
    return `<section class="panel"><header class="panel-head"><div><h2>${title}</h2><p class="muted small">${sub}</p></div></header>
      ${rows.length ? `<ul class="share-list">${rows.map((x) => `<li><div class="share-top"><span>${esc(x.name)}</span><b>${money(x.total_kobo)}</b></div><div class="share-bar"><span style="width:${Math.max(1, (x.total_kobo / total) * 100)}%"></span></div><small class="muted">${x.count} ${x.count === 1 ? 'entry' : 'entries'} · ${Math.round((x.total_kobo / total) * 100)}%</small></li>`).join('')}</ul>` : '<p class="muted pad">Nothing yet.</p>'}</section>`;
  };

  ctx.main.innerHTML = `
    <p class="period-line">${d.first_sale ? `Since ${esc(dateLabel(d.first_sale))} · ${d.days_trading} day${d.days_trading === 1 ? '' : 's'} of trading` : 'No sales recorded yet'}</p>
    <section class="ledger ledger-5" aria-label="All time">
      <div class="ledger-cell ledger-lead"><span class="ledger-label">All-time sales</span><strong class="figure">${money(a.sales_kobo)}</strong><span class="ledger-note">${a.receipts} receipt${a.receipts === 1 ? '' : 's'}${d.voided ? ` · ${d.voided} voided` : ''} · about ${money(perDay, { whole: true })} a day</span></div>
      <div class="ledger-cell"><span class="ledger-label">Gross profit</span><strong class="figure ${bad(a.profit_kobo)}">${money(a.profit_kobo)}</strong><span class="ledger-note">${margin(a)}% margin after ${money(a.cost_kobo, { whole: true })} cost</span></div>
      <div class="ledger-cell"><span class="ledger-label">Expenses</span><strong class="figure">${money(a.expenses_kobo)}</strong><span class="ledger-note">${d.by_expense.length} categor${d.by_expense.length === 1 ? 'y' : 'ies'}</span></div>
      <div class="ledger-cell"><span class="ledger-label">Net profit</span><strong class="figure ${bad(a.net_profit_kobo)}">${money(a.net_profit_kobo)}</strong><span class="ledger-note">Gross profit minus expenses</span></div>
      <div class="ledger-cell"><span class="ledger-label">Money received</span><strong class="figure">${money(d.collected_kobo)}</strong><span class="ledger-note">${a.discount_kobo ? `${money(a.discount_kobo, { whole: true })} given as discount` : 'No discounts given'}${a.returns_kobo ? ` · ${money(a.returns_kobo, { whole: true })} returned` : ''}</span></div>
    </section>

    <section class="ledger" aria-label="Now">
      <button class="ledger-cell ledger-link" data-go="receipts" data-status="owing"><span class="ledger-label">Customers owe you</span><strong class="figure ${d.outstanding_kobo ? 'is-warn' : ''}">${money(d.outstanding_kobo)}</strong><span class="ledger-note">${d.owing_receipts} unpaid or part-paid receipt${d.owing_receipts === 1 ? '' : 's'}</span></button>
      <button class="ledger-cell ledger-link" data-go="purchases"><span class="ledger-label">You owe suppliers</span><strong class="figure ${d.supplier_owed_kobo ? 'is-warn' : ''}">${money(d.supplier_owed_kobo)}</strong><span class="ledger-note">${money(d.purchases_kobo, { whole: true })} bought in all</span></button>
      <button class="ledger-cell ledger-link" data-go="inventory" data-low="1"><span class="ledger-label">Stock on the shelf</span><strong class="figure">${money(d.stock_cost_kobo)}</strong><span class="ledger-note">At cost · ${money(d.stock_retail_kobo, { whole: true })} at selling price</span></button>
      <div class="ledger-cell"><span class="ledger-label">Your business</span><strong class="figure">${d.items}</strong><span class="ledger-note">${esc(store.label('items').toLowerCase())} · ${d.customers} ${esc(store.label('customer').toLowerCase())}s · ${d.staff} staff${d.low_stock ? ` · ${d.low_stock} running low` : ''}</span></div>
    </section>

    <section class="figure-strip" aria-label="This year and month">
      <div><span>This year</span><b>${money(d.this_year.sales_kobo)}</b><small>Profit ${money(d.this_year.profit_kobo, { whole: true })} · net ${money(d.this_year.net_profit_kobo, { whole: true })}</small></div>
      <div><span>This month</span><b>${money(d.this_month.sales_kobo)}</b><small>Profit ${money(d.this_month.profit_kobo, { whole: true })} · net ${money(d.this_month.net_profit_kobo, { whole: true })}</small></div>
      ${d.best_month ? `<div><span>Best month</span><b>${esc(d.best_month.label)}</b><small>${money(d.best_month.totals.sales_kobo, { whole: true })} in sales</small></div>` : ''}
    </section>

    <section class="panel flush"><header class="panel-head pad"><div><h2>Year by year</h2><p class="muted small">Tap a row to open it in Reports.</p></div></header>${periodTable(d.by_year, 'Year')}</section>
    <section class="panel flush"><header class="panel-head pad"><div><h2>Month by month</h2><p class="muted small">The last ${d.by_month.length} month${d.by_month.length === 1 ? '' : 's'}.</p></div></header>${periodTable(d.by_month, 'Month')}</section>

    <div class="report-grid">
      <section class="panel flush"><header class="panel-head pad"><div><h2>Best sellers</h2><p class="muted small">By sales, all time</p></div></header>${itemTable(d.top_items)}</section>
      <section class="panel flush"><header class="panel-head pad"><div><h2>Most profitable</h2><p class="muted small">By profit, all time</p></div></header>${itemTable(d.top_profit_items)}</section>
      ${share(d.top_customers, `Top ${esc(store.label('customer').toLowerCase())}s`, 'Named customers only')}
      ${share(d.by_method, 'Money received by method', 'All payments ever taken')}
      ${share(d.by_cashier, 'Sales by staff', 'Receipts issued per person')}
      ${d.by_expense.length ? share(d.by_expense, 'Expenses by category', 'Everything spent so far') : ''}
    </div>`;

  const openRange = (el: HTMLElement) => { const [from, to] = el.dataset.range!.split('|'); ctx.go('reports', { from, to }); };
  ctx.main.onclick = (e) => {
    const t = e.target as HTMLElement;
    const row = t.closest<HTMLElement>('[data-range]');
    if (row) { openRange(row); return; }
    const go = t.closest<HTMLElement>('[data-go]');
    if (go) ctx.go(go.dataset.go!, { status: go.dataset.status, low: go.dataset.low });
  };
  ctx.main.onkeydown = (e) => { const row = (e.target as HTMLElement).closest<HTMLElement>('[data-range]'); if (row && e.key === 'Enter') openRange(row); };

  const rowsFor = (rows: PeriodRow[]) => rows.map((r) => [esc(r.label), String(r.totals.receipts), money(r.totals.sales_kobo), money(r.totals.profit_kobo), money(r.totals.expenses_kobo), money(r.totals.net_profit_kobo)]);
  $('[data-print]')!.addEventListener('click', () => printTable('All-time summary',
    `Since ${d.first_sale ? dateLabel(d.first_sale) : 'the start'} · sales ${money(a.sales_kobo)} · profit ${money(a.profit_kobo)} · expenses ${money(a.expenses_kobo)} · net profit ${money(a.net_profit_kobo)}`,
    ['Period', 'Receipts', 'Sales', 'Profit', 'Expenses', 'Net profit'], [...rowsFor(d.by_year), ...rowsFor(d.by_month)], { numeric: [1, 2, 3, 4, 5] }));
  $('[data-export]')!.addEventListener('click', () => exportCsv('all-time-summary.csv', ['Period', 'From', 'To', 'Receipts', 'Sales', 'Cost', 'Profit', 'Expenses', 'Net profit'],
    [{ label: 'All time', from: d.first_sale, to: '', totals: a }, ...d.by_year, ...d.by_month].map((r) => [r.label, r.from, r.to, r.totals.receipts, nairaPlain(r.totals.sales_kobo), nairaPlain(r.totals.cost_kobo), nairaPlain(r.totals.profit_kobo), nairaPlain(r.totals.expenses_kobo), nairaPlain(r.totals.net_profit_kobo)])));
}
