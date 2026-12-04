/** Printed lists: the low-stock (reorder) list, and table pages for the summary and activity log. */
import { esc, modal } from './dom';
import { printHtml } from './receipt';
import { mixedLabel } from './units';
import { store } from '../store';
import type { Product } from '../types';

const today = () => new Date().toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'long', year: 'numeric' });
const stamp = () => new Date().toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' });

/** A4 page with a heading and one table. `rows` are already-escaped HTML cells. */
export function printTable(title: string, subtitle: string, headers: string[], rows: string[][], opts: { numeric?: number[]; note?: string } = {}) {
  const num = new Set(opts.numeric ?? []);
  const html = `<article class="doc-print">
    <header><div><h1>${esc(title)}</h1><p>${esc(store.settings.business_name || '')}${subtitle ? ` · ${esc(subtitle)}` : ''}</p></div><small>Printed ${esc(stamp())}</small></header>
    <table><thead><tr>${headers.map((h, i) => `<th class="${num.has(i) ? 'num' : ''}">${esc(h)}</th>`).join('')}</tr></thead>
    <tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<td class="${num.has(i) ? 'num' : ''}">${c}</td>`).join('')}</tr>`).join('')}</tbody></table>
    ${opts.note ? `<p class="doc-note">${esc(opts.note)}</p>` : ''}
  </article>`;
  return printHtml(html, '@page { size: A4; margin: 14mm 12mm; }');
}

/** Items at or below their reorder level, the shortest first. */
export function lowStockItems(products: Product[] = store.products): Product[] {
  return products
    .filter((p) => p.active && p.track_stock && p.stock_qty <= p.reorder_level)
    .sort((a, b) => (a.stock_qty - a.reorder_level) - (b.stock_qty - b.reorder_level) || a.name.localeCompare(b.name));
}

/** Asks A4 or receipt paper, then prints the reorder list. */
export async function printLowStock() {
  if (!store.products.length) { try { await store.loadProducts(); } catch { /* print what is cached */ } }
  const items = lowStockItems();
  const roll = store.settings.receipt_width_mm && store.settings.receipt_width_mm !== 'a4' ? store.settings.receipt_width_mm : '80';
  const m = modal({ title: 'Print the low-stock list', subtitle: `${items.length} ${items.length === 1 ? 'item is' : 'items are'} at or below the reorder level`, size: 'sm', body: `
    <div class="stack">
      <p class="muted small">Take it to the market or send it to your supplier. The last column is left blank for the quantity you order.</p>
      <div class="btn-row">
        <button type="button" class="btn btn-primary" data-paper="a4">A4 sheet</button>
        <button type="button" class="btn btn-ghost" data-paper="roll">Receipt printer (${esc(roll)} mm)</button>
      </div>
    </div>` });
  m.el.querySelectorAll<HTMLButtonElement>('[data-paper]').forEach((b) => b.addEventListener('click', async () => {
    m.close();
    if (b.dataset.paper === 'a4') {
      await printTable('Low-stock list', today(), ['Item', 'Category', 'In stock', 'Reorder at', 'Short by', 'Order'],
        items.map((p) => [
          `<b>${esc(p.name)}</b>${p.brand || p.variant || p.size ? `<small>${esc([p.brand, p.variant, p.size].filter(Boolean).join(' · '))}</small>` : ''}`,
          esc(p.category_name || ''),
          p.stock_qty <= 0 ? '<b>Out of stock</b>' : esc(mixedLabel(p.stock_qty, p)),
          esc(mixedLabel(p.reorder_level, p)),
          esc(mixedLabel(Math.max(0, p.reorder_level - p.stock_qty), p)),
          '<span class="doc-blank"></span>',
        ]), { numeric: [2, 3, 4], note: items.length ? '' : 'Nothing is running low today.' });
    } else {
      const lines = items.map((p) => `<div class="slip-line"><div class="slip-name">${esc(p.name)}</div><div class="slip-calc"><span>${p.stock_qty <= 0 ? 'OUT' : `Left ${esc(mixedLabel(p.stock_qty, p))}`}</span><b>Reorder ${esc(mixedLabel(p.reorder_level, p))}</b></div></div>`).join('');
      await printHtml(`<article class="slip slip-${roll}"><header class="slip-head"><h3>${esc(store.settings.business_name || 'Low-stock list')}</h3><p>Low-stock list · ${esc(stamp())}</p></header>${lines || '<p>Nothing is running low.</p>'}<footer class="slip-foot">${items.length} item${items.length === 1 ? '' : 's'}</footer></article>`, undefined, Number(roll) || 80);
    }
  }));
}
