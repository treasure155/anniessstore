import { call } from '../api';
import { exportCsv, nairaPlain } from '../lib/csv';
import { $, emptyState, errText, esc } from '../lib/dom';
import { dateLabel, dateTimeLabel, isoDate, money, parseLocal, qty } from '../lib/format';
import { icon } from '../lib/icons';
import { printTable } from '../lib/print-docs';
import { mixedLabel, plural } from '../lib/units';
import { store } from '../store';
import type { ItemSaleLine, ProductRuns, ProductSales, Receipt, StockRun } from '../types';
import { openReceipt } from './receipts';
import type { ViewCtx } from './shell';

/** Which sales are on screen: one stock lot (by its index in the list) or a date range. */
type Pick = { run: number } | { from: string; to: string };

const ADDED: Record<string, string> = { opening: 'Opening stock', stock_in: 'Received', purchase: 'Purchase', adjustment: 'Counted more' };
const margin = (sales: number, profit: number) => (sales > 0 ? `${Math.round((profit / sales) * 100)}%` : '—');
const bad = (k: number) => (k < 0 ? 'bad-text' : '');

function days(a: string, b: string | null): string {
  const ms = (b ? parseLocal(b) : new Date()).getTime() - parseLocal(a).getTime();
  const d = Math.max(0, Math.round(ms / 86_400_000));
  return d === 0 ? 'same day' : `${d} day${d === 1 ? '' : 's'}`;
}

/**
 * Sales history of one product: every sale from the day its stock came in until
 * it ran out, with the cost of what was sold and the profit. Opened from a
 * receipt ("Sales history of these items") or from Inventory.
 */
export async function render(ctx: ViewCtx) {
  const productId = Number(ctx.params.product) || 0;
  await store.loadProducts().catch(() => undefined);
  const products = store.products.filter((p) => p.kind !== 'material').sort((a, b) => a.name.localeCompare(b.name));
  ctx.header('Item sales history', 'Every sale of one item from the day its stock came in until it ran out, with cost and profit.', `
    <button class="btn btn-ghost" data-print>${icon('print', 16)} Print</button>
    <button class="btn btn-ghost" data-export>${icon('download', 16)} Export</button>`);
  ctx.main.innerHTML = `<div class="toolbar item-sales-tools">
      <label class="field grow"><span>${esc(store.label('item'))}</span><select data-product aria-label="Choose the item">
        <option value="">Choose an item…</option>${products.map((p) => `<option value="${p.id}" ${p.id === productId ? 'selected' : ''}>${esc(p.name)}${p.variant ? ` · ${esc(p.variant)}` : ''}${p.size ? ` · ${esc(p.size)}` : ''}</option>`).join('')}
      </select></label>
    </div>
    <div data-body></div>`;
  $('[data-product]', ctx.main)!.addEventListener('change', (e) => ctx.go('item-sales', { product: Number((e.target as HTMLSelectElement).value) || undefined }));
  const body = $('[data-body]', ctx.main)!;
  if (!productId) { body.innerHTML = emptyState('Choose an item', 'Pick an item above to see each lot of stock it had, everything it sold and the profit it made.'); wireOutputs(null, null, null); return; }

  body.innerHTML = '<div class="loading"><span></span><span></span><span></span></div>';
  let d: ProductRuns;
  try { d = await call<ProductRuns>('product_stock_runs', { productId }); }
  catch (e) { body.innerHTML = emptyState('This history could not load', errText(e)); return; }
  const prod = store.products.find((p) => p.id === productId);
  const unit = d.product.unit;
  const q = (n: number) => (prod && prod.units.length ? mixedLabel(n, prod) : plural(n, unit));

  const today = isoDate(new Date());
  const monthAgo = isoDate(new Date(Date.now() - 29 * 86_400_000));
  let pick: Pick = d.runs.length ? { run: Number.isInteger(Number(ctx.params.run)) && d.runs[Number(ctx.params.run)] ? Number(ctx.params.run) : 0 } : { from: monthAgo, to: today };
  let current: ProductSales | null = null;

  const runTitle = (r: StockRun) => r.carried_in > 0 && !r.additions.length ? 'Stock from before' : `${q(r.added_qty + r.carried_in)} added`;
  const runStatus = (r: StockRun) => r.finished ? `<span class="pill pill-muted">Finished</span>` : `<span class="pill pill-ok">In stock now</span>`;
  const runCard = (r: StockRun, i: number) => `<button type="button" class="lot-card ${'run' in pick && pick.run === i ? 'is-on' : ''}" data-run="${i}">
      <span class="lot-top">${runStatus(r)}<small>${esc(dateLabel(r.started_at))}${r.ended_at ? ` → ${esc(dateLabel(r.ended_at))}` : ' → now'}</small></span>
      <b>${esc(runTitle(r))}</b>
      <span class="lot-figs"><span>Sold ${esc(q(r.totals.qty_sold))}</span><span>Profit <b class="${bad(r.totals.profit_kobo)}">${money(r.totals.profit_kobo, { whole: true })}</b></span></span>
    </button>`;

  const drawLots = () => {
    $('[data-lots]', body)!.innerHTML = d.runs.map(runCard).join('') + `<button type="button" class="lot-card lot-dates ${'from' in pick ? 'is-on' : ''}" data-dates>
      <span class="lot-top"><span class="pill pill-info">Dates</span></span><b>Choose dates</b><span class="lot-figs"><span>Any period you like</span></span></button>`;
  };

  body.classList.add('stack');
  body.innerHTML = `
    ${d.product.track_stock ? '' : `<div class="callout"><div><b>Stock is not counted for this item</b><span>Choose dates to see its sales. Stock lots appear for items whose stock is tracked.</span></div></div>`}
    <section class="panel">
      <header class="panel-head"><div><h2>${esc(d.product.name)}</h2><p class="muted small">${d.runs.length ? `${d.runs.length} lot${d.runs.length === 1 ? '' : 's'} of stock · ${esc(q(d.product.stock_qty))} on the shelf now` : 'No stock history yet'}. Pick a lot to see everything it sold.</p></div></header>
      <div class="lot-row" data-lots></div>
    </section>
    <div class="stack" data-detail></div>`;
  drawLots();
  const detail = $('[data-detail]', body)!;

  const lineRow = (l: ItemSaleLine) => `<tr data-receipt="${l.receipt_id}" tabindex="0" title="Open receipt">
      <td>${esc(dateTimeLabel(l.created_at))}</td><td><b>${esc(l.receipt_no)}</b>${l.customer_name ? `<small class="muted block">${esc(l.customer_name)}</small>` : ''}</td>
      <td class="num">${qty(l.quantity)} <small class="muted">${esc(l.sold_as)}</small>${l.returned_qty ? `<small class="muted block">${qty(l.returned_qty)} returned</small>` : ''}</td>
      <td class="num">${money(l.unit_price_kobo)}</td><td class="num">${money(l.sales_kobo)}</td><td class="num">${money(l.cost_kobo)}</td>
      <td class="num"><b class="${bad(l.profit_kobo)}">${money(l.profit_kobo)}</b></td><td>${esc(l.cashier_name || '—')}</td></tr>`;

  const show = async () => {
    drawLots();
    const run = 'run' in pick ? d.runs[pick.run] : null;
    const datesBox = 'from' in pick ? `<div class="toolbar"><label class="date-field"><span>From</span><input type="date" data-from value="${pick.from}" max="${today}"></label>
        <label class="date-field"><span>To</span><input type="date" data-to value="${pick.to}" max="${today}"></label></div>` : '';
    detail.innerHTML = `${datesBox}<div class="loading"><span></span><span></span><span></span></div>`;
    try {
      current = run
        ? await call<ProductSales>('product_sales', { productId, fromMovement: run.start_movement_id, toMovement: run.end_movement_id })
        : await call<ProductSales>('product_sales', { productId, from: (pick as { from: string }).from, to: (pick as { to: string }).to });
    } catch (e) { detail.innerHTML = datesBox + emptyState('Sales could not load', errText(e)); wireDates(); return; }
    const t = current.totals;
    const period = run ? `${dateTimeLabel(run.started_at)} → ${run.ended_at ? dateTimeLabel(run.ended_at) : 'now'} (${days(run.started_at, run.ended_at)})` : `${dateLabel((pick as { from: string }).from)} → ${dateLabel((pick as { to: string }).to)}`;
    detail.innerHTML = `${datesBox}
      <p class="period-line">${esc(period)}${run ? ` · ${run.finished ? 'this stock has finished' : `${esc(q(run.left_qty))} still left`}` : ''}</p>
      <section class="ledger ledger-5" aria-label="Totals">
        ${run ? `<div class="ledger-cell"><span class="ledger-label">Stock added</span><strong class="figure">${esc(q(run.added_qty + run.carried_in))}</strong><span class="ledger-note">${run.additions.length ? `${run.additions.length} time${run.additions.length === 1 ? '' : 's'}` : 'Already on the shelf'}${run.other_out ? ` · ${esc(q(run.other_out))} removed (damaged, used…)` : ''}</span></div>`
          : `<div class="ledger-cell"><span class="ledger-label">Receipts</span><strong class="figure">${t.receipts}</strong><span class="ledger-note">Not voided</span></div>`}
        <div class="ledger-cell"><span class="ledger-label">Sold</span><strong class="figure">${esc(q(t.qty_sold))}</strong><span class="ledger-note">${t.receipts} receipt${t.receipts === 1 ? '' : 's'}, after returns</span></div>
        <div class="ledger-cell ledger-lead"><span class="ledger-label">Total sales</span><strong class="figure">${money(t.sales_kobo)}</strong><span class="ledger-note">What customers were charged</span></div>
        <div class="ledger-cell"><span class="ledger-label">Cost price</span><strong class="figure">${money(t.cost_kobo)}</strong><span class="ledger-note">Cost of what was sold</span></div>
        <div class="ledger-cell"><span class="ledger-label">Profit</span><strong class="figure ${t.profit_kobo < 0 ? 'is-bad' : ''}">${money(t.profit_kobo)}</strong><span class="ledger-note">${margin(t.sales_kobo, t.profit_kobo)} margin</span></div>
      </section>
      ${run && run.additions.length ? `<section class="panel"><header class="panel-head"><div><h2>Stock added</h2></div></header>
        <ul class="history">${run.additions.map((a) => `<li><span>${esc(ADDED[a.movement_type] ?? a.movement_type)}: <b>${esc(a.unit_label && a.unit_qty ? `${qty(a.unit_qty)} ${a.unit_label}` : q(a.qty))}</b>${a.unit_label && a.unit_qty ? ` <small class="muted">(${esc(q(a.qty))})</small>` : ''}
          <small class="muted block">${esc(dateTimeLabel(a.at))}${a.user_name ? ` by ${esc(a.user_name)}` : ''}${a.note ? ` · ${esc(a.note)}` : ''}</small></span>${a.unit_cost_kobo ? `<b>${money(a.unit_cost_kobo)} <small class="muted">per ${esc(unit)}</small></b>` : ''}</li>`).join('')}</ul></section>` : ''}
      <section class="panel flush">
        <header class="panel-head"><div><h2>Sales</h2><p class="muted small">${current.lines.length ? 'Newest first. Click a row to open the receipt.' : ''}</p></div></header>
        ${current.lines.length ? `<div class="table-scroll"><table class="table table-click">
          <thead><tr><th>When</th><th>Receipt</th><th class="num">Quantity</th><th class="num">Price</th><th class="num">Sales</th><th class="num">Cost</th><th class="num">Profit</th><th>Sold by</th></tr></thead>
          <tbody>${current.lines.map(lineRow).join('')}</tbody>
          <tfoot><tr><th colspan="2">Total</th><th class="num">${esc(q(t.qty_sold))}</th><th></th><th class="num">${money(t.sales_kobo)}</th><th class="num">${money(t.cost_kobo)}</th><th class="num">${money(t.profit_kobo)}</th><th></th></tr></tfoot>
        </table></div>` : emptyState('No sales here', run ? 'Nothing was sold from this lot yet.' : 'Nothing was sold on these dates.')}
      </section>`;
    wireDates();
  };

  const wireDates = () => {
    const from = $<HTMLInputElement>('[data-from]', detail);
    const to = $<HTMLInputElement>('[data-to]', detail);
    const change = () => { pick = { from: from!.value || monthAgo, to: to!.value || today }; void show(); };
    from?.addEventListener('change', change);
    to?.addEventListener('change', change);
  };

  body.addEventListener('click', async (e) => {
    const t = e.target as HTMLElement;
    const lot = t.closest<HTMLElement>('[data-run]');
    if (lot) { pick = { run: Number(lot.dataset.run) }; void show(); return; }
    if (t.closest('[data-dates]')) { if (!('from' in pick)) { pick = { from: monthAgo, to: today }; void show(); } return; }
    const row = t.closest<HTMLElement>('[data-receipt]');
    if (row) { try { openReceipt(await call<Receipt>('get_receipt', { receiptId: Number(row.dataset.receipt) }), () => void show(), ctx.go); } catch { /* receipt gone */ } }
  });
  body.addEventListener('keydown', (e) => { if ((e as KeyboardEvent).key === 'Enter' && (e.target as HTMLElement).matches('[data-receipt]')) (e.target as HTMLElement).click(); });

  wireOutputs(d, () => current, () => pick);
  await show();

  function wireOutputs(data: ProductRuns | null, getSales: (() => ProductSales | null) | null, getPick: (() => Pick) | null) {
    const label = () => {
      if (!data || !getPick) return '';
      const p = getPick();
      if ('run' in p) { const r = data.runs[p.run]; return `${dateTimeLabel(r.started_at)} → ${r.ended_at ? dateTimeLabel(r.ended_at) : 'now'}`; }
      return `${dateLabel(p.from)} → ${dateLabel(p.to)}`;
    };
    $('[data-print]')!.onclick = () => {
      const s = getSales?.(); if (!data || !s) return;
      const t = s.totals;
      printTable(`Sales history: ${data.product.name}`, label(), ['When', 'Receipt', 'Quantity', 'Price', 'Sales', 'Cost', 'Profit'],
        s.lines.map((l) => [esc(dateTimeLabel(l.created_at)), esc(l.receipt_no), `${qty(l.quantity)} ${esc(l.sold_as)}`, money(l.unit_price_kobo), money(l.sales_kobo), money(l.cost_kobo), money(l.profit_kobo)])
          .concat([['<b>Total</b>', `${t.receipts} receipts`, `<b>${esc(plural(t.qty_sold, data.product.unit))}</b>`, '', `<b>${money(t.sales_kobo)}</b>`, `<b>${money(t.cost_kobo)}</b>`, `<b>${money(t.profit_kobo)}</b>`]]),
        { numeric: [2, 3, 4, 5, 6] });
    };
    $('[data-export]')!.onclick = () => {
      const s = getSales?.(); if (!data || !s) return;
      exportCsv(`sales-${data.product.name.replace(/[^a-z0-9]+/gi, '-').toLowerCase()}-${isoDate(new Date())}.csv`,
        ['When', 'Receipt', 'Customer', 'Quantity', 'Sold as', `Quantity (${data.product.unit})`, 'Price', 'Sales', 'Cost', 'Profit', 'Sold by'],
        s.lines.map((l) => [dateTimeLabel(l.created_at), l.receipt_no, l.customer_name, String(l.quantity), l.sold_as, String(l.base_qty), nairaPlain(l.unit_price_kobo), nairaPlain(l.sales_kobo), nairaPlain(l.cost_kobo), nairaPlain(l.profit_kobo), l.cashier_name]));
    };
  }
}
