import { printLowStock } from '../lib/print-docs';
import { call } from '../api';
import { exportCsv, nairaPlain } from '../lib/csv';
import { $, $$, confirmDialog, debounce, emptyState, errText, esc, formValues, modal, toast, withBusy } from '../lib/dom';
import { dateLabel, isoDate, money, nairaInput, qty, relativeDay, toKobo } from '../lib/format';
import { icon } from '../lib/icons';
import { store } from '../store';
import type { Batch, CatalogueItem, ImportPreview, ImportResult, Kind, Movement, Product, ProductUnit, RecipeLine, SimilarItem } from '../types';
import { mixedLabel, plural, purchaseUnit, q6, unitById, unitsOf } from '../lib/units';
import { barcodeSvg } from '../lib/barcode';
import { printHtml } from '../lib/receipt';
import type { ViewCtx } from './shell';

const KIND_LABEL: Record<Kind, string> = { product: 'For sale', service: 'Service', material: 'Internal use' };
const MOVE_LABEL: Record<string, string> = { opening: 'Opening stock', stock_in: 'Received', stock_out: 'Removed', adjustment: 'Count correction', sale: 'Sold', void_reversal: 'Returned (void)', return: 'Returned by customer', purchase: 'Purchase', recipe: 'Used in recipe', flock_issue: 'Issued to flock' };

type Tab = 'items' | 'expiry' | 'categories' | 'catalogue' | 'history';
let tab: Tab = 'items';
const f = { search: '', category: '', kind: '', low: false, archived: false };

export async function render(ctx: ViewCtx) {
  if (ctx.params.low) { f.low = true; tab = 'items'; }
  if (ctx.params.tab) tab = ctx.params.tab as Tab;
  ctx.header('Inventory', `${store.label('items')}, services and the stock you keep.`, `
    <button class="btn btn-ghost" data-export>${icon('download', 16)} Excel</button>
    <button class="btn btn-ghost" data-labels>${icon('label', 16)} Print labels</button>
    <button class="btn btn-ghost" data-print-low>${icon('print', 16)} Print low stock</button>
    <button class="btn btn-primary" data-new>${icon('plus', 16)} Add ${esc(store.label('item').toLowerCase())}</button>`);
  ctx.main.innerHTML = `
    <div class="tabs" role="tablist">
      ${(['items', 'expiry', 'categories', 'catalogue', 'history'] as Tab[]).map((t) => `<button role="tab" class="tab ${tab === t ? 'is-on' : ''}" aria-selected="${tab === t}" data-tab="${t}">${{ items: store.label('items'), expiry: 'Expiry dates', categories: 'Categories', catalogue: 'Catalogue', history: 'Stock history' }[t]}</button>`).join('')}
    </div>
    <div data-pane></div>`;
  const pane = $('[data-pane]', ctx.main)!;

  const show = async () => {
    $$('[data-tab]', ctx.main).forEach((b) => { b.classList.toggle('is-on', b.dataset.tab === tab); b.setAttribute('aria-selected', String(b.dataset.tab === tab)); });
    if (tab === 'items') await itemsPane(pane);
    if (tab === 'expiry') await expiryPane(pane);
    if (tab === 'categories') await categoriesPane(pane);
    if (tab === 'catalogue') await cataloguePane(pane);
    if (tab === 'history') await historyPane(pane);
  };
  ctx.main.addEventListener('click', (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>('[data-tab]');
    if (b) { tab = b.dataset.tab as Tab; show().catch((x) => toast(errText(x), 'error')); }
  });
  $('[data-new]')!.addEventListener('click', () => itemForm(null, () => show()));
  $('[data-labels]')!.addEventListener('click', async () => { await store.loadProducts(); labelsDialog(); });
  $('[data-export]')!.addEventListener('click', () => excelDialog(() => show()));
  $('[data-print-low]')?.addEventListener('click', () => printLowStock());
  await Promise.all([store.loadCategories(), store.loadTemplates()]);
  await show();
}

// ---------------------------------------------------------------- items

async function itemsPane(pane: HTMLElement) {
  await store.loadProducts(true);
  pane.innerHTML = `
    <div class="figures" data-figures></div>
    <div class="toolbar">
      <div class="search-field grow">${icon('search', 16)}<input type="search" data-f="search" value="${esc(f.search)}" placeholder="Name, code or barcode" aria-label="Search inventory"></div>
      <select data-f="category" aria-label="Category"><option value="">All categories</option>${store.categories.map((c) => `<option value="${c.id}" ${f.category === String(c.id) ? 'selected' : ''}>${esc(c.name)}</option>`).join('')}<option value="none" ${f.category === 'none' ? 'selected' : ''}>Uncategorised</option></select>
      <select data-f="kind" aria-label="Type"><option value="">All types</option>${(Object.keys(KIND_LABEL) as Kind[]).map((k) => `<option value="${k}" ${f.kind === k ? 'selected' : ''}>${KIND_LABEL[k]}</option>`).join('')}</select>
      <label class="check inline"><input type="checkbox" data-f="low" ${f.low ? 'checked' : ''}><span>Running low</span></label>
      <label class="check inline"><input type="checkbox" data-f="archived" ${f.archived ? 'checked' : ''}><span>Show archived</span></label>
    </div>
    <section class="panel flush" data-list></section>`;
  const list = $('[data-list]', pane)!;

  const draw = () => {
    const q = f.search.trim().toLowerCase();
    const rows = store.products.filter((p) =>
      (f.archived || p.active) &&
      (!q || p.name.toLowerCase().includes(q) || p.brand.toLowerCase().includes(q) || p.variant.toLowerCase().includes(q) || p.sku.toLowerCase().includes(q) || p.barcode.toLowerCase().includes(q) || p.units.some((u) => u.barcode.toLowerCase().includes(q))) &&
      (!f.category || (f.category === 'none' ? !p.category_id : String(p.category_id) === f.category)) &&
      (!f.kind || p.kind === f.kind) &&
      (!f.low || (p.track_stock && p.stock_qty <= p.reorder_level)));
    const active = store.products.filter((p) => p.active);
    const tracked = active.filter((p) => p.track_stock);
    const atCost = tracked.reduce((a, p) => a + Math.round(Math.max(0, p.stock_qty) * p.cost_price_kobo), 0);
    const atPrice = tracked.filter((p) => p.kind === 'product').reduce((a, p) => a + Math.round(Math.max(0, p.stock_qty) * p.selling_price_kobo), 0);
    const low = tracked.filter((p) => p.stock_qty <= p.reorder_level).length;
    $('[data-figures]', pane)!.innerHTML = `
      <div><span>${esc(store.label('items'))} and services</span><b>${active.length}</b></div>
      <div><span>Stock value at cost</span><b>${money(atCost)}</b></div>
      <div><span>Stock value at selling price</span><b>${money(atPrice)}</b></div>
      <div><span>Running low</span><b class="${low ? 'warn-text' : ''}">${low}</b></div>`;
    list.innerHTML = rows.length ? `<div class="table-scroll"><table class="table">
      <thead><tr><th>${esc(store.label('item'))}</th><th>Category</th><th>Type</th><th class="num">Selling price</th><th class="num">Cost</th><th class="num">In stock</th><th class="actions-col"><span class="sr-only">Actions</span></th></tr></thead>
      <tbody>${rows.map((p) => {
        const low = p.track_stock && p.stock_qty <= p.reorder_level;
        return `<tr class="${p.active ? '' : 'is-archived'}">
          <td><b>${esc(p.name)}</b>${[p.brand, p.variant, p.size].some(Boolean) ? ` <small class="muted">${esc([p.brand, p.variant, p.size].filter(Boolean).join(' · '))}</small>` : ''}${p.has_recipe ? ' <span class="pill pill-info">Recipe</span>' : ''}${p.track_expiry ? ' <span class="pill pill-mute">Expiry</span>' : ''}<small class="muted block">${esc(p.sku)}${p.barcode ? ` · ${esc(p.barcode)}` : ''}${p.active ? '' : ' · Archived'}</small></td>
          <td>${esc(p.category_name || '—')}</td>
          <td><span class="kind kind-${p.kind}">${KIND_LABEL[p.kind]}</span></td>
          <td class="num">${p.kind === 'material' ? '<span class="muted">—</span>' : money(p.selling_price_kobo)}<small class="muted block">per ${esc(p.unit)}</small>${p.kind !== 'material' ? (() => { const us = unitsOf(p).filter((u) => u.id !== null); return us.slice(0, 2).map((u) => `<small class="muted block">${esc(u.name)} (${qty(u.factor)}): ${money(u.price)}</small>`).join('') + (us.length > 2 ? `<small class="muted block">+${us.length - 2} more unit${us.length === 3 ? '' : 's'}</small>` : ''); })() : ''}${p.wholesale_price_kobo ? `<small class="muted block">${qty(p.wholesale_min_qty)}+ at ${money(p.wholesale_price_kobo)}</small>` : ''}</td>
          <td class="num">${money(p.has_recipe ? p.recipe_cost_kobo : p.cost_price_kobo)}${p.has_recipe ? '<small class="muted block">from recipe</small>' : ''}</td>
          <td class="num">${p.track_stock ? `<b class="${p.stock_qty <= 0 ? 'bad-text' : low ? 'warn-text' : ''}">${esc(mixedLabel(p.stock_qty, p))}</b>${p.units.length ? `<small class="muted block">${esc(plural(p.stock_qty, p.unit))}</small>` : ''}${low ? `<small class="block warn-text">Reorder at ${esc(mixedLabel(p.reorder_level, p))}</small>` : ''}` : '<span class="muted">Not tracked</span>'}</td>
          <td class="actions-col">
            ${p.kind !== 'material' && p.active && (store.flag('feature_recipes') || p.has_recipe) ? `<button class="btn btn-ghost btn-sm" data-recipe="${p.id}">Recipe</button>` : ''}
            ${p.track_stock && p.active ? `<button class="btn btn-ghost btn-sm" data-stock="${p.id}">${icon('stock', 15)} Stock</button>` : ''}
            <button class="icon-btn" data-edit="${p.id}" aria-label="Edit ${esc(p.name)}">${icon('edit', 16)}</button>
          </td></tr>`;
      }).join('')}</tbody></table></div>`
      : store.products.length ? emptyState('Nothing matches', 'Clear the filters or try another search.')
      : emptyState(`No ${store.label('items').toLowerCase()} yet`, 'Add what you sell and the stock you keep. You can also load sample items for your business type in Settings.', `<button class="btn btn-primary" data-new-inline>${icon('plus', 16)} Add ${esc(store.label('item').toLowerCase())}</button>`);
  };
  draw();

  const redraw = debounce(draw, 120);
  pane.oninput = (e) => {
    const el = (e.target as HTMLElement).closest<HTMLInputElement>('[data-f]');
    if (!el) return;
    const k = el.dataset.f as keyof typeof f;
    (f as Record<string, unknown>)[k] = el.type === 'checkbox' ? el.checked : el.value;
    redraw();
  };
  pane.onclick = (e) => {
    const t = e.target as HTMLElement;
    const reload = async () => { await store.loadProducts(true); draw(); };
    const edit = t.closest<HTMLElement>('[data-edit]');
    if (edit) itemForm(store.products.find((p) => p.id === Number(edit.dataset.edit))!, reload);
    const st = t.closest<HTMLElement>('[data-stock]');
    if (st) stockForm(store.products.find((p) => p.id === Number(st.dataset.stock))!, reload);
    const rc = t.closest<HTMLElement>('[data-recipe]');
    if (rc) recipeForm(store.products.find((p) => p.id === Number(rc.dataset.recipe))!, reload);
    if (t.closest('[data-new-inline]')) itemForm(null, reload);
  };
}

function nextSku(): string {
  const prefix = (store.settings.receipt_prefix || 'ITM').slice(0, 3).toUpperCase();
  const nums = store.products.map((p) => p.sku.match(new RegExp(`^${prefix}-(\\d+)$`, 'i'))?.[1]).filter(Boolean).map(Number);
  return `${prefix}-${String((nums.length ? Math.max(...nums) : 0) + 1).padStart(3, '0')}`;
}

/** Add/edit form. `prefill.barcode` is used when an unknown barcode is scanned at the till. */
export async function itemForm(p: Product | null, done: (id?: number) => void | Promise<void>, prefill: { barcode?: string } = {}) {
  const isNew = !p;
  const item: Product = p ?? { id: 0, sku: nextSku(), barcode: prefill.barcode ?? '', name: '', brand: '', variant: '', size: '', category_id: null, category_name: '', kind: 'product' as Kind, unit: 'piece', selling_price_kobo: 0, cost_price_kobo: 0, track_stock: true, stock_qty: 0, reorder_level: 0, description: '', active: true,
    pack_unit: '', pack_size: 0, pack_price_kobo: 0, wholesale_price_kobo: 0, wholesale_min_qty: 0, track_expiry: false, has_recipe: false, recipe_cost_kobo: 0, units: [], stock_label: '' };
  const catalogue = await call<CatalogueItem[]>('list_catalogue').catch(() => [] as CatalogueItem[]);
  const cur = esc(store.settings.currency_symbol || '₦');
  const unitRow = (u: Partial<ProductUnit> = {}) => `<tr data-urow data-uid="${u.id ?? ''}">
      <td><input data-u="name" maxlength="24" value="${esc(u.name ?? '')}" placeholder="e.g. carton" aria-label="Unit name"></td>
      <td><input data-u="factor" inputmode="decimal" value="${u.factor ? qty(u.factor) : ''}" placeholder="e.g. 40" aria-label="How many base units"></td>
      <td><span class="input-affix"><span class="affix">${cur}</span><input data-u="price" inputmode="decimal" value="${u.price_kobo ? nairaInput(u.price_kobo) : ''}" placeholder="Auto" aria-label="Selling price"></span></td>
      <td><span class="input-affix"><span class="affix">${cur}</span><input data-u="wprice" inputmode="decimal" value="${u.wholesale_price_kobo ? nairaInput(u.wholesale_price_kobo) : ''}" aria-label="Wholesale price"></span></td>
      <td><input data-u="wmin" inputmode="decimal" value="${u.wholesale_min_qty ? qty(u.wholesale_min_qty) : ''}" aria-label="Wholesale from quantity"></td>
      <td><input data-u="barcode" maxlength="64" value="${esc(u.barcode ?? '')}" spellcheck="false" aria-label="Unit barcode"></td>
      <td class="center"><input type="radio" name="purchase_unit" data-u="purchase" ${u.is_purchase ? 'checked' : ''} aria-label="Bought in this unit"></td>
      <td><button type="button" class="icon-btn" data-urm aria-label="Remove unit">${icon('trash', 15)}</button></td></tr>`;
  const m = modal({ title: isNew ? `Add ${store.label('item').toLowerCase()}` : `Edit ${item.name}`, size: 'lg', body: `<form class="stack" novalidate autocomplete="off">
    <div class="field"><span>What is it?</span>
      <div class="seg seg-wide" role="radiogroup" aria-label="Type">
        ${(Object.keys(KIND_LABEL) as Kind[]).map((k) => `<label><input type="radio" name="kind" value="${k}" ${item.kind === k ? 'checked' : ''}><span><b>${KIND_LABEL[k]}</b><small>${{ product: 'Goods, meals, birds or produce you sell', service: 'Work you charge for, no stock', material: 'Stock you use but do not sell' }[k]}</small></span></label>`).join('')}
      </div>
    </div>
    <div class="grid-3">
      <label class="field span-2"><span>Name</span><input name="name" required maxlength="120" value="${esc(item.name)}" autofocus list="catalogue-list" placeholder="${isNew ? 'Type to pick from the product catalogue, or enter your own' : ''}"><datalist id="catalogue-list">${catalogue.map((c) => `<option value="${esc(c.name)}">${esc(c.category)}</option>`).join('')}</datalist><small data-cathint></small></label>
      <label class="field"><span>Code (SKU)</span><input name="sku" required maxlength="40" value="${esc(item.sku)}" spellcheck="false"></label>
    </div>
    <div class="grid-3">
      <label class="field"><span>Brand <em class="muted">(optional)</em></span><input name="brand" maxlength="60" value="${esc(item.brand)}" placeholder="e.g. Mama Gold"></label>
      <label class="field"><span>Variant <em class="muted">(optional)</em></span><input name="variant" maxlength="60" value="${esc(item.variant)}" placeholder="e.g. Chocolate, Long grain"></label>
      <label class="field"><span>Size <em class="muted">(optional)</em></span><input name="size" maxlength="40" value="${esc(item.size)}" placeholder="e.g. 50kg, 400g"></label>
    </div>
    <div class="grid-3">
      <label class="field"><span>Category</span><select name="category_id"><option value="">No category</option>${store.categories.map((c) => `<option value="${c.id}" ${item.category_id === c.id ? 'selected' : ''}>${esc(c.name)}</option>`).join('')}</select></label>
      <label class="field"><span>Base stock unit</span><input name="unit" required maxlength="24" list="unit-list" value="${esc(item.unit)}"><datalist id="unit-list">${store.units().map((u) => `<option value="${esc(u)}">`).join('')}</datalist><small>The smallest unit you sell or count (piece, cup, kg). Stock is kept in this unit.</small></label>
      <label class="field"><span>Barcode <em class="muted">(optional)</em></span><input name="barcode" maxlength="64" value="${esc(item.barcode)}" placeholder="Scan into this box" spellcheck="false"></label>
    </div>
    <div class="grid-3">
      <label class="field" data-sell><span data-sell-label>Selling price per ${esc(item.unit)}</span><span class="input-affix"><span class="affix">${cur}</span><input name="selling_price" inputmode="decimal" value="${nairaInput(item.selling_price_kobo)}"></span></label>
      <label class="field"><span data-cost-label>Cost price per ${esc(item.unit)}</span><span class="input-affix"><span class="affix">${cur}</span><input name="cost_price" inputmode="decimal" value="${nairaInput(item.cost_price_kobo)}"></span><small>What you pay or spend per unit. Used for profit.</small></label>
      <div class="field" data-margin><span>Margin</span><output class="margin-out"></output></div>
    </div>
    <details class="subtle-details" data-packbox ${item.units.length || item.wholesale_price_kobo ? 'open' : ''}>
      <summary>Selling units and wholesale prices <em class="muted">(cartons, bags, custards…)</em></summary>
      <p class="muted small">Add each bigger unit and how many <b data-baseword>${esc(item.unit)}</b> are in it. Stock is reduced automatically whichever unit is sold. Leave a price empty to use the base price × quantity. Tick the unit you buy stock in.</p>
      <div class="table-scroll"><table class="table table-compact units-table">
        <thead><tr><th>Unit</th><th>How many <span data-baseword>${esc(item.unit)}</span></th><th>Selling price</th><th>Wholesale price</th><th>Wholesale from</th><th>Barcode</th><th>Bought in</th><th><span class="sr-only">Remove</span></th></tr></thead>
        <tbody data-units>${item.units.map((u) => unitRow(u)).join('')}</tbody></table></div>
      <div class="row-actions"><button type="button" class="btn btn-ghost btn-sm" data-uadd>${icon('plus', 15)} Add a unit</button><button type="button" class="btn btn-ghost btn-sm" data-rice ${isNew ? '' : 'hidden'}>Use rice units (bag, custard, cup)</button><span class="muted small" data-uconv></span></div>
      <div class="unit-chips" role="group" aria-label="Quick add a unit"><span class="muted small">Quick add:</span>${['carton', 'half carton', 'roll', 'half roll', 'pack', 'half pack', 'dozen', 'crate'].map((n) => `<button type="button" class="chip" data-uquick="${n}">+ ${n}</button>`).join('')}</div>
      <p class="muted small">Half carton, half roll and half pack are worked out from the carton, roll or pack size (40 pieces in a carton → half carton = 20). Type your own number to change it.</p>
      <div class="grid-3">
        <label class="field"><span>Wholesale price per <span data-baseword>${esc(item.unit)}</span></span><span class="input-affix"><span class="affix">${cur}</span><input name="wholesale_price" inputmode="decimal" value="${nairaInput(item.wholesale_price_kobo)}"></span></label>
        <label class="field"><span>From quantity</span><input name="wholesale_min" inputmode="decimal" value="${item.wholesale_min_qty ? qty(item.wholesale_min_qty) : ''}" placeholder="e.g. 12"></label>
        <p class="muted small field-note">The till switches to the wholesale price when a buyer takes that many or more of the same unit.</p>
      </div>
    </details>
    <fieldset class="subtle stack" data-stockbox>
      <label class="check"><input type="checkbox" name="track_stock" ${item.track_stock ? 'checked' : ''}><span><b>Track stock for this ${esc(store.label('item').toLowerCase())}</b><br><small class="muted">Sales reduce the count. Turn off for things you never run out of.</small></span></label>
      <div class="grid-3" data-stockfields>
        ${isNew ? `<label class="field"><span>Opening stock</span><span class="input-affix"><input name="stock_qty" inputmode="decimal" value="0"><select name="stock_unit" class="affix-select" aria-label="Opening stock unit" data-unitsel></select></span><small data-opening></small></label>` : `<div class="field"><span>In stock now</span><output>${esc(mixedLabel(item.stock_qty, item))}</output><small>Change it with the Stock button.</small></div>`}
        <label class="field"><span>Reorder level</span><span class="input-affix"><input name="reorder_level" inputmode="decimal" value="${qty(item.reorder_level)}"><select name="reorder_unit" class="affix-select" aria-label="Reorder level unit" data-unitsel></select></span><small>Warn me when stock falls to this.</small></label>
      </div>
      <label class="check" data-expirybox><input type="checkbox" name="track_expiry" ${item.track_expiry ? 'checked' : ''}><span><b>Track expiry dates</b><br><small class="muted">Record batch and expiry date when stock arrives. The oldest batch is sold first, and you are warned before it expires.</small></span></label>
    </fieldset>
    <label class="field"><span>Description <em class="muted">(optional)</em></span><textarea name="description" rows="2" maxlength="500">${esc(item.description)}</textarea></label>
    ${isNew ? `<label class="check" data-addcat hidden><input type="checkbox" name="add_catalogue" checked><span>Add this name to the product catalogue <small class="muted">— so it can be picked next time</small></span></label>` : ''}
    ${!isNew ? `<label class="check"><input type="checkbox" name="active" ${item.active ? 'checked' : ''}><span>Active <small class="muted">— archived items are hidden from the till but kept on old receipts</small></span></label>` : ''}
    <p class="form-error" role="alert" data-err></p>
    <div class="form-actions">
      ${!isNew ? `<button type="button" class="btn btn-ghost btn-danger-text push-left" data-remove>${icon('trash', 16)} Delete</button>` : ''}
      <button type="button" class="btn btn-ghost" data-close>Cancel</button>
      ${isNew ? '<button type="submit" class="btn btn-ghost" data-again>Save and add another</button>' : ''}
      <button type="submit" class="btn btn-primary">Save</button>
    </div></form>` });
  const form = m.el.querySelector('form')!;
  const el = <T extends HTMLElement = HTMLInputElement>(n: string) => form.elements.namedItem(n) as unknown as T;
  const tbody = $('[data-units]', form)!;
  const num = (v: string) => Number(String(v ?? '').replace(',', '.'));

  /** Units as typed (rows without a name are ignored). */
  const readUnits = (): ProductUnit[] => $$<HTMLTableRowElement>('[data-urow]', tbody).map((r) => {
    const g = (k: string) => ($<HTMLInputElement>(`[data-u="${k}"]`, r)!);
    return { id: r.dataset.uid ? Number(r.dataset.uid) : null, name: g('name').value.trim(), factor: num(g('factor').value), price_kobo: toKobo(g('price').value), wholesale_price_kobo: toKobo(g('wprice').value), wholesale_min_qty: num(g('wmin').value) || 0, barcode: g('barcode').value.trim(), is_purchase: g('purchase').checked };
  }).filter((u) => u.name);
  /** "half carton" follows the carton, "quarter bag" the bag, until its own number is typed. */
  const parentOf = (name: string): [string, number] | null => {
    const m = name.trim().toLowerCase().match(/^(half|quarter)\s+(.+)$/);
    return m ? [m[2].trim(), m[1] === 'half' ? 2 : 4] : null;
  };
  const syncDerived = () => {
    const rows = $$<HTMLTableRowElement>('[data-urow]', tbody);
    const sizeOf = (n: string) => {
      if (n === el('unit').value.trim().toLowerCase()) return 1;
      const r = rows.find((x) => $<HTMLInputElement>('[data-u="name"]', x)!.value.trim().toLowerCase() === n);
      return r ? Number($<HTMLInputElement>('[data-u="factor"]', r)!.value.replace(',', '.')) || 0 : 0;
    };
    for (const r of rows) {
      if (r.dataset.manual === '1') continue;
      const p = parentOf($<HTMLInputElement>('[data-u="name"]', r)!.value);
      if (!p) continue;
      const size = sizeOf(p[0]);
      if (size > 0) $<HTMLInputElement>('[data-u="factor"]', r)!.value = qty(q6(size / p[1]));
    }
  };
  tbody.addEventListener('input', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.dataset.u === 'factor') { const r = t.closest<HTMLElement>('[data-urow]')!; if (parentOf($<HTMLInputElement>('[data-u="name"]', r)!.value)) r.dataset.manual = t.value ? '1' : ''; }
    syncDerived();
  }, true);
  const fillUnitSelects = () => {
    const base = el('unit').value.trim() || 'unit';
    const us = readUnits().filter((u) => u.factor > 0);
    $$<HTMLSelectElement>('[data-unitsel]', form).forEach((sel) => {
      const keep = sel.value;
      sel.innerHTML = `<option value="b">${esc(base)}</option>${us.map((u, i) => `<option value="${i}">${esc(u.name)}</option>`).join('')}`;
      // Opening stock follows the "Bought in" unit (cartons, bags) until it is chosen by hand.
      const buy = us.findIndex((u) => u.is_purchase);
      if (sel.name === 'stock_unit' && sel.dataset.touched !== '1' && buy >= 0) sel.value = String(buy);
      else sel.value = [...sel.options].some((o) => o.value === keep) ? keep : 'b';
    });
  };
  const factorOf = (selName: string) => {
    const v = (el<HTMLSelectElement>(selName))?.value ?? 'b';
    if (v === 'b') return { factor: 1, name: el('unit').value.trim() };
    const u = readUnits().filter((x) => x.factor > 0)[Number(v)];
    return u ? { factor: u.factor, name: u.name } : { factor: 1, name: el('unit').value.trim() };
  };
  // An existing reorder level is shown in the purchase unit when it divides evenly.
  const sync = () => {
    const kind = (form.querySelector('input[name=kind]:checked') as HTMLInputElement).value as Kind;
    const base = el('unit').value.trim() || 'unit';
    $('[data-sell]', form)!.hidden = kind === 'material';
    $('[data-margin]', form)!.hidden = kind === 'material';
    $('[data-stockbox]', form)!.hidden = kind === 'service';
    const track = el('track_stock').checked;
    $('[data-stockfields]', form)!.hidden = !track;
    $('[data-expirybox]', form)!.hidden = !track;
    $('[data-packbox]', form)!.hidden = kind === 'service';
    $$('[data-baseword]', form).forEach((x) => { x.textContent = base; });
    $('[data-sell-label]', form)!.textContent = `Selling price per ${base}`;
    $('[data-cost-label]', form)!.textContent = `Cost price per ${base}`;
    const sp = toKobo(el('selling_price').value);
    const cp = toKobo(el('cost_price').value);
    $('.margin-out', form)!.textContent = sp && cp ? `${money(sp - cp)} (${Math.round(((sp - cp) / sp) * 100)}%)` : '—';
    const us = readUnits().filter((u) => u.factor > 0);
    $('[data-uconv]', form)!.textContent = us.map((u) => `1 ${u.name} = ${plural(u.factor, base)}${sp ? ` · ${money(u.price_kobo || Math.round(sp * u.factor), { whole: true })}${u.price_kobo ? '' : ' (auto)'}` : ''}`).join('\n');
    const op = $('[data-opening]', form);
    if (op) { const f2 = factorOf('stock_unit'); const n = num(el('stock_qty').value) || 0; op.textContent = n && f2.factor !== 1 ? `= ${plural(q6(n * f2.factor), base)}` : ''; }
    const name = el('name').value.trim().toLowerCase();
    const hit = catalogue.find((c) => c.name.toLowerCase() === name);
    $('[data-cathint]', form)!.textContent = hit ? `From the catalogue: ${hit.category}${hit.preset === 'rice' ? ' · rice units available below' : ''}` : '';
    const ac = $('[data-addcat]', form); if (ac) ac.hidden = !name || !!hit;
  };
  fillUnitSelects();
  if (!isNew) {
    const big = purchaseUnit(item); const idx = readUnits().filter((u) => u.factor > 0).findIndex((u) => u.id === big?.id);
    if (big && idx >= 0 && item.reorder_level > 0 && Math.abs(item.reorder_level / big.factor - Math.round(item.reorder_level / big.factor)) < 1e-9) {
      el<HTMLSelectElement>('reorder_unit').value = String(idx); el('reorder_level').value = qty(item.reorder_level / big.factor);
    }
  }
  sync();
  form.addEventListener('input', (e) => { if ((e.target as HTMLElement).closest('[data-u], [name=unit]')) fillUnitSelects(); sync(); });
  form.addEventListener('change', (e) => { const t = e.target as HTMLElement; if (t.matches('[data-unitsel]')) t.dataset.touched = '1'; if (t.matches('[data-u="purchase"]')) { fillUnitSelects(); sync(); } });
  form.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.name !== 'name' || !isNew) return;
    const hit = catalogue.find((c) => c.name.toLowerCase() === t.value.trim().toLowerCase());
    if (!hit) return;
    // Picking from the catalogue fills the category when a matching one exists.
    const cat = store.categories.find((c) => c.name.toLowerCase() === hit.category.toLowerCase());
    if (cat && !el<HTMLSelectElement>('category_id').value) el<HTMLSelectElement>('category_id').value = String(cat.id);
    if (hit.preset === 'rice' && !readUnits().length) applyRice();
  });
  const applyRice = async () => {
    const [base, units] = await call<[string, ProductUnit[]]>('unit_preset', { name: 'rice' });
    el('unit').value = base;
    tbody.innerHTML = units.map((u) => unitRow(u)).join('');
    ($('[data-packbox]', form) as HTMLDetailsElement).open = true;
    fillUnitSelects();
    // Rice is counted in bags when it arrives.
    const bag = readUnits().filter((u) => u.factor > 0).findIndex((u) => u.is_purchase);
    const sel = el<HTMLSelectElement>('stock_unit'); if (sel && bag >= 0) sel.value = String(bag);
    sync();
    toast('Rice units added: 1 bag = 12 custards = 228 cups. Set the prices.');
  };
  $('[data-rice]', form)?.addEventListener('click', () => { applyRice().catch((x) => toast(errText(x), 'error')); });
  form.addEventListener('click', (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>('[data-uquick]');
    if (!b) return;
    const name = b.dataset.uquick!;
    if (readUnits().some((u) => u.name.toLowerCase() === name)) { toast(`${name} is already in the list`, 'info'); return; }
    tbody.insertAdjacentHTML('beforeend', unitRow({ name, factor: name === 'dozen' ? 12 : undefined, is_purchase: !readUnits().length && !parentOf(name) }));
    ($('[data-packbox]', form) as HTMLDetailsElement).open = true;
    syncDerived(); fillUnitSelects(); sync();
    const last = $$<HTMLTableRowElement>('[data-urow]', tbody).pop()!;
    const f = $<HTMLInputElement>('[data-u="factor"]', last)!;
    (f.value ? $<HTMLInputElement>('[data-u="price"]', last)! : f).focus();
  });
  $('[data-uadd]', form)!.addEventListener('click', () => { tbody.insertAdjacentHTML('beforeend', unitRow({ is_purchase: !readUnits().length })); $<HTMLInputElement>('[data-urow]:last-child [data-u="name"]', tbody)?.focus(); });
  tbody.addEventListener('click', (e) => { const b = (e.target as HTMLElement).closest('[data-urm]'); if (b) { b.closest('tr')!.remove(); fillUnitSelects(); sync(); } });

  let again = false;
  $('[data-again]', form)?.addEventListener('click', () => { again = true; });
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const v = formValues(form);
    const err = $('[data-err]', form)!;
    err.textContent = '';
    const kind = v.kind as Kind;
    if (!v.name.trim()) { err.textContent = 'Enter a name.'; return; }
    const sell = kind === 'material' ? 0 : toKobo(v.selling_price);
    if (kind !== 'material' && sell <= 0) { err.textContent = 'Enter a selling price.'; return; }
    const units = kind === 'service' ? [] : readUnits();
    const bad = units.find((u) => !(u.factor > 0) || Math.abs(u.factor - 1) < 1e-9);
    if (bad) { err.textContent = `Enter how many ${v.unit.trim()} are in one ${bad.name} (more than 0, not 1).`; return; }
    const names = units.map((u) => u.name.toLowerCase());
    if (new Set(names).size !== names.length || names.includes(v.unit.trim().toLowerCase())) { err.textContent = 'Each unit needs a different name from the others and from the base unit.'; return; }
    if (units.some((u) => u.wholesale_price_kobo && !(u.wholesale_min_qty > 0))) { err.textContent = 'Enter the quantity from which each wholesale price applies.'; return; }
    if (units.length && !units.some((u) => u.is_purchase)) units.reduce((a, u) => (u.factor > a.factor ? u : a)).is_purchase = true;
    const opening = isNew ? factorOf('stock_unit') : { factor: 1, name: '' };
    const openQty = isNew ? num(v.stock_qty || '0') : 0;
    const reorder = factorOf('reorder_unit');
    const input = {
      id: isNew ? null : item.id, sku: v.sku.trim(), barcode: v.barcode.trim(), name: v.name.trim(), brand: v.brand.trim(), variant: v.variant.trim(), size: v.size.trim(), category_id: v.category_id ? Number(v.category_id) : null,
      kind, unit: v.unit.trim(), selling_price_kobo: sell, cost_price_kobo: toKobo(v.cost_price), track_stock: kind !== 'service' && v.track_stock === '1',
      stock_qty: isNew ? q6(openQty * opening.factor) : item.stock_qty, reorder_level: q6(num(v.reorder_level || '0') * reorder.factor), description: v.description ?? '', active: isNew ? true : v.active === '1',
      units, opening_note: isNew && openQty > 0 && opening.factor !== 1 ? `Opening stock: ${plural(openQty, opening.name)}` : '',
      wholesale_price_kobo: toKobo(v.wholesale_price), wholesale_min_qty: num(v.wholesale_min || '0') || 0,
      track_expiry: kind !== 'service' && v.track_stock === '1' && v.track_expiry === '1', allow_similar: false,
    };
    if (input.wholesale_price_kobo && !(input.wholesale_min_qty > 0)) { err.textContent = 'Enter the quantity from which the wholesale price applies.'; return; }
    if (!Number.isFinite(input.stock_qty) || input.stock_qty < 0 || !Number.isFinite(input.reorder_level) || input.reorder_level < 0) { err.textContent = 'Stock numbers must be zero or more.'; return; }
    const btn = again ? $<HTMLButtonElement>('[data-again]', form) : $<HTMLButtonElement>('.btn-primary', form);
    withBusy(btn, async () => {
      let id: number | null = null;
      for (;;) {
        try { id = await call<number>('save_product', { input }); break; }
        catch (x) {
          const msg = errText(x);
          const dup = msg.match(/^DUPLICATE:(\d+):(.*)$/s);
          if (dup) {
            err.innerHTML = `${esc(dup[2])} <button type="button" class="link-btn" data-open-dup="${dup[1]}">Open it</button>`;
            again = false; return;
          }
          if (msg.startsWith('SIMILAR:')) {
            const list = JSON.parse(msg.slice(8)) as SimilarItem[];
            const ok = await confirmDialog({ title: 'A similar item already exists', message: `${list.map((s) => [s.name, s.brand, s.variant, s.size].filter(Boolean).join(' · ') + (s.active ? '' : ' (archived)')).join('\n')}\n\nIs “${input.name}” a different item (another brand, size or variant)?`, confirm: 'Yes, add it' });
            if (ok === null) { err.textContent = 'Not saved. Open the existing item instead, or change the brand, variant or size.'; again = false; return; }
            input.allow_similar = true; continue;
          }
          err.textContent = msg; again = false; return;
        }
      }
      if (isNew && v.add_catalogue === '1' && !catalogue.some((c) => c.name.toLowerCase() === input.name.toLowerCase())) {
        const cat = store.categories.find((c) => c.id === input.category_id)?.name ?? '';
        await call('save_catalogue_item', { id: null, name: input.name, category: cat }).catch(() => undefined);
      }
      toast(`${input.name} saved`);
      m.close();
      await done(id ?? undefined);
      if (again) { await store.loadProducts(true); itemForm(null, done); }
    });
  });
  form.addEventListener('click', (e) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>('[data-open-dup]');
    if (!b) return;
    const other = store.products.find((x) => x.id === Number(b.dataset.openDup));
    m.close();
    if (other) itemForm(other, done);
  });
  $('[data-remove]', form)?.addEventListener('click', async () => {
    if (await confirmDialog({ title: `Delete ${item.name}?`, message: 'If it has been sold before, it is archived instead so old receipts stay correct.', confirm: 'Delete', danger: true }) === null) return;
    try {
      const how = await call<string>('remove_product', { productId: item.id });
      toast(how === 'archived' ? `${item.name} archived` : `${item.name} deleted`);
      m.close(); done();
    } catch (x) { toast(errText(x), 'error'); }
  });
}

const REASONS: Array<[string, string]> = [['damaged', 'Damaged'], ['expired', 'Expired'], ['used', 'Used internally'], ['missing', 'Stolen or missing'], ['correction', 'Correction'], ['other', 'Other']];

function stockForm(p: Product, done: () => void) {
  const cur = esc(store.settings.currency_symbol || '₦');
  const list = unitsOf(p);
  const big = purchaseUnit(p);
  const hints = store.settings.business_type === 'broiler_farm' ? ['Mortality', 'Used on farm', 'Damaged', 'Given out'] :
    store.settings.business_type === 'eatery' ? ['Used in kitchen', 'Spoilt', 'Staff meal', 'Damaged'] :
    store.settings.business_type === 'dry_cleaning' ? ['Used in cleaning', 'Damaged', 'Expired'] : ['Damaged', 'Expired', 'Used internally', 'Stolen or missing'];
  const m = modal({ title: `Stock: ${p.name}`, subtitle: `${mixedLabel(p.stock_qty, p)} in stock now`, size: 'md', body: `<form class="stack">
    <div class="seg seg-wide" role="radiogroup" aria-label="Stock action">
      <label><input type="radio" name="mode" value="stock_in" checked><span><b>Receive</b><small>New stock arrived</small></span></label>
      <label><input type="radio" name="mode" value="stock_out"><span><b>Remove</b><small>Damaged, used or lost</small></span></label>
      <label><input type="radio" name="mode" value="count"><span><b>Count</b><small>Set the exact amount</small></span></label>
    </div>
    <div class="grid-2">
      <label class="field"><span data-qlabel>Quantity received</span><span class="input-affix"><input name="quantity" inputmode="decimal" required autofocus>${list.length > 1 ? `<select name="unit_id" class="affix-select" aria-label="Unit">${list.map((u) => `<option value="${u.id ?? ''}" ${u.id === (big?.id ?? null) ? 'selected' : ''}>${esc(u.name)}${u.factor !== 1 ? ` (${qty(u.factor)})` : ''}</option>`).join('')}</select>` : `<span class="affix">${esc(p.unit)}</span>`}</span></label>
      <label class="field" data-costbox><span data-clabel>Cost per ${esc(p.unit)} <em class="muted">(optional)</em></span><span class="input-affix"><span class="affix">${cur}</span><input name="unit_cost" inputmode="decimal" placeholder="${nairaInput(p.cost_price_kobo)}"></span><small>Updates the average cost.</small></label>
      <label class="field" data-reasonbox hidden><span>Reason</span><select name="reason">${REASONS.map(([k, l]) => `<option value="${k}">${l}</option>`).join('')}</select></label>
    </div>
    ${p.track_expiry ? `<div class="grid-2" data-batchbox><label class="field"><span>Batch / lot no. <em class="muted">(optional)</em></span><input name="batch_no" maxlength="40"></label><label class="field"><span>Expiry date</span><input type="date" name="expiry_date" min="${isoDate(new Date())}"></label></div>` : ''}
    <label class="field"><span data-nlabel>Note <em class="muted">(optional)</em></span><input name="note" maxlength="200" list="reason-list" placeholder="e.g. supplier invoice no."><datalist id="reason-list">${hints.map((r) => `<option value="${esc(r)}">`).join('')}</datalist></label>
    <p class="muted small" data-preview></p>
    <p class="form-error" role="alert" data-err></p>
    <div class="form-actions"><button type="button" class="btn btn-ghost" data-close>Cancel</button><button class="btn btn-primary">Save stock change</button></div>
  </form>` });
  const form = m.el.querySelector('form')!;
  const chosen = () => { const sel = form.elements.namedItem('unit_id') as HTMLSelectElement | null; return unitById(p, sel && sel.value ? Number(sel.value) : null); };
  const sync = () => {
    const mode = (form.querySelector('input[name=mode]:checked') as HTMLInputElement).value;
    const u = chosen();
    const q = q6(Number((form.elements.namedItem('quantity') as HTMLInputElement).value.replace(',', '.') || 0) * u.factor);
    $('[data-clabel]', form)!.innerHTML = `Cost per ${esc(u.name)} <em class="muted">(optional)</em>`;
    const bb = $('[data-batchbox]', form); if (bb) bb.hidden = mode !== 'stock_in';
    $('[data-qlabel]', form)!.textContent = { stock_in: 'Quantity received', stock_out: 'Quantity removed', count: 'Quantity counted' }[mode]!;
    $('[data-costbox]', form)!.hidden = mode !== 'stock_in';
    $('[data-reasonbox]', form)!.hidden = mode !== 'stock_out';
    $('[data-nlabel]', form)!.innerHTML = mode === 'stock_out' ? 'Details' : 'Note <em class="muted">(optional)</em>';
    (form.elements.namedItem('note') as HTMLInputElement).placeholder = mode === 'stock_out' ? hints.join(', ') : 'e.g. supplier invoice no.';
    const after = mode === 'stock_in' ? p.stock_qty + q : mode === 'stock_out' ? p.stock_qty - q : q;
    $('[data-preview]', form)!.textContent = q || mode === 'count' ? `${u.factor !== 1 ? `${plural(q, p.unit)}. ` : ''}Stock after this: ${mixedLabel(q6(after), p)}` : '';
  };
  sync();
  form.addEventListener('input', sync);
  form.addEventListener('change', sync);
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const v = formValues(form);
    const err = $('[data-err]', form)!;
    const u = chosen();
    const reasonLabel = REASONS.find(([k]) => k === v.reason)?.[1] ?? '';
    const note = v.mode === 'stock_out' && !v.note.trim() ? reasonLabel : v.note;
    withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
      try {
        const q = await call<number>('adjust_stock', { input: { product_id: p.id, mode: v.mode, quantity: Number(v.quantity.replace(',', '.')), unit_cost_kobo: v.unit_cost ? toKobo(v.unit_cost) : null, note,
          unit_id: u.id, reason: v.mode === 'stock_out' ? v.reason : '', batch_no: v.batch_no ?? '', expiry_date: v.mode === 'stock_in' ? (v.expiry_date ?? '') : '' } });
        toast(`${p.name}: ${mixedLabel(q, p)} in stock`);
        m.close(); done();
      } catch (x) { err.textContent = errText(x); }
    });
  });
}

// ---------------------------------------------------------------- Excel

function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).replace(/^data:[^,]*,/, ''));
    r.onerror = () => reject(new Error('Could not read the file'));
    r.readAsDataURL(file);
  });
}

function excelDialog(done: () => void) {
  const m = modal({ title: 'Excel import and export', size: 'md', body: `<div class="stack">
    <div class="excel-actions">
      <button type="button" class="btn btn-ghost" data-x="template">${icon('download', 16)} Download import template</button>
      <button type="button" class="btn btn-ghost" data-x="pricelist">${icon('download', 16)} Download supermarket price list</button>
      <button type="button" class="btn btn-ghost" data-x="export">${icon('download', 16)} Export products to Excel</button>
      <button type="button" class="btn btn-ghost" data-x="csv">${icon('download', 16)} Export simple CSV</button>
    </div>
    <label class="btn btn-primary file-btn">${icon('upload', 16)} Choose an Excel file to import<input type="file" accept=".xlsx,.xls,.ods,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" data-file hidden></label>
    <p class="muted small">Two layouts can be imported: the <b>import template</b> (one row per selling unit; rows with the same product key belong to one item), or the <b>supermarket price list</b> (rice brands with prices per cup, custard and bag; other products with prices per piece, roll, pack, carton and half carton, and how many pieces are in each; chicken and fish by the kg). You see every row before anything is saved, rows without a selling price are listed and left out, and stock already in the app is never overwritten.</p>
    <div data-preview></div>
  </div>` });
  const box = $('[data-preview]', m.el)!;
  m.el.addEventListener('click', async (e) => {
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-x]');
    if (!b) return;
    if (b.dataset.x === 'csv') { await exportInventoryCsv(); return; }
    withBusy(b, async () => {
      try { const path = await call<string>({ template: 'excel_template', pricelist: 'excel_price_list' }[b.dataset.x as 'template' | 'pricelist'] ?? 'export_products_xlsx'); toast(`Saved to ${path}`); }
      catch (x) { toast(errText(x), 'error'); }
    });
  });
  $<HTMLInputElement>('[data-file]', m.el)!.addEventListener('change', async (e) => {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    if (file.size > 10 * 1024 * 1024) { toast('That file is larger than 10 MB', 'error'); return; }
    box.innerHTML = '<p class="muted">Checking the file…</p>';
    let data: string; let pv: ImportPreview;
    try { data = await fileToBase64(file); pv = await call<ImportPreview>('preview_product_import', { dataBase64: data }); }
    catch (x) { box.innerHTML = `<p class="form-error">${esc(errText(x))}</p>`; return; }
    const st = { new: 'New', existing: 'Already exists', error: 'Has errors' } as const;
    box.innerHTML = `<div class="figures figures-3"><div><span>New items</span><b>${pv.new_count}</b></div><div><span>Already in the app</span><b>${pv.existing_count}</b></div><div><span>With errors</span><b class="${pv.error_count ? 'bad-text' : ''}">${pv.error_count}</b></div></div>
      <div class="table-scroll import-preview"><table class="table table-compact"><thead><tr><th>Rows</th><th>Item</th><th>Units</th><th class="num">Opening stock</th><th>Status</th></tr></thead><tbody>
      ${pv.items.map((i) => `<tr class="${i.status === 'error' ? 'is-bad' : ''}"><td>${i.rows.join(', ')}</td><td><b>${esc(i.name || i.key)}</b>${i.brand ? `<small class="muted block">${esc([i.brand, i.variant, i.size].filter(Boolean).join(' · '))}</small>` : ''}</td>
        <td>${esc(i.base_unit)}${i.units.map((u) => `<small class="muted block">1 ${esc(u.name)} = ${esc(plural(u.factor, i.base_unit))}${u.price_kobo ? ` · ${money(u.price_kobo)}` : ''}</small>`).join('')}</td>
        <td class="num">${esc(i.opening_label || '—')}</td>
        <td><span class="pill ${i.status === 'error' ? 'pill-bad' : i.status === 'existing' ? 'pill-mute' : 'pill-ok'}">${st[i.status]}</span>${i.existing_name ? `<small class="muted block">${esc(i.existing_name)}</small>` : ''}${[...i.errors.map((x) => `<small class="block bad-text">${esc(x)}</small>`), ...i.warnings.map((x) => `<small class="block warn-text">${esc(x)}</small>`)].join('')}</td></tr>`).join('')}
      </tbody></table></div>
      <form class="stack" data-import>
        <label class="field"><span>Items that already exist</span><select name="existing">
          <option value="skip">Skip them</option><option value="details">Update names, prices and details</option><option value="units">Add missing selling units only</option><option value="both">Update details and add missing units</option></select>
          <small>Stock already in the app is never changed by an import. Use Stock or Purchases for that.</small></label>
        <label class="check"><input type="checkbox" name="opening_stock" checked><span>Record the opening stock for new items</span></label>
        <p class="form-error" role="alert" data-err></p>
        <div class="form-actions"><button type="button" class="btn btn-ghost" data-close>Cancel</button><button class="btn btn-primary" ${pv.new_count + pv.existing_count ? '' : 'disabled'}>Import ${pv.new_count + pv.existing_count} item(s)</button></div>
      </form>`;
    const form = $<HTMLFormElement>('[data-import]', box)!;
    form.addEventListener('submit', (ev) => {
      ev.preventDefault();
      const v = formValues(form);
      withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
        try {
          const r = await call<ImportResult>('import_products', { dataBase64: data, options: { existing: v.existing, opening_stock: v.opening_stock === '1', file_name: file.name } });
          toast(`Imported: ${r.created} new, ${r.updated} updated, ${r.skipped} skipped${r.with_errors ? `, ${r.with_errors} with errors left out` : ''}`);
          m.close(); done();
        } catch (x) { $('[data-err]', form)!.textContent = errText(x); }
      });
    });
  });
}

async function exportInventoryCsv() {
  await store.loadProducts(true);
  exportCsv(`inventory-${isoDate(new Date())}.csv`, ['Code', 'Barcode', 'Name', 'Brand', 'Variant', 'Size', 'Category', 'Type', 'Unit', 'Selling price', 'Cost price', 'Tracks stock', 'In stock', 'In stock (units)', 'Reorder level', 'Stock value (cost)', 'Active'],
    store.products.map((p) => [p.sku, p.barcode, p.name, p.brand, p.variant, p.size, p.category_name, KIND_LABEL[p.kind], p.unit, nairaPlain(p.selling_price_kobo), nairaPlain(p.cost_price_kobo), p.track_stock ? 'Yes' : 'No', p.stock_qty, p.track_stock ? mixedLabel(p.stock_qty, p) : '', p.reorder_level, nairaPlain(Math.round(p.stock_qty * p.cost_price_kobo)), p.active ? 'Yes' : 'No']));
}

// ---------------------------------------------------------------- catalogue

async function cataloguePane(pane: HTMLElement) {
  const items = await call<CatalogueItem[]>('list_catalogue', { includeHidden: true });
  let q = '';
  pane.innerHTML = `<section class="panel">
    <header class="panel-head"><div><h2>Product catalogue</h2><p class="muted small">Names to pick from when adding an item. Picking a name does not add stock; you still set units, prices and stock. Correct a spelling or hide names you never sell.</p></div></header>
    <form class="inline-form" data-cadd>
      <input name="name" maxlength="120" required placeholder="New name, e.g. Ofada Rice 50kg" aria-label="New catalogue name">
      <input name="category" maxlength="60" list="cat-cats" placeholder="Category" aria-label="Category"><datalist id="cat-cats">${[...new Set(items.map((i) => i.category))].map((c) => `<option value="${esc(c)}">`).join('')}</datalist>
      <button class="btn btn-primary">${icon('plus', 16)} Add</button>
    </form>
    <div class="toolbar"><div class="search-field grow">${icon('search', 16)}<input type="search" data-cq placeholder="Search ${items.length} names" aria-label="Search the catalogue"></div></div>
    <div data-clist></div></section>`;
  const draw = () => {
    const rows = items.filter((i) => !q || i.name.toLowerCase().includes(q) || i.category.toLowerCase().includes(q));
    $('[data-clist]', pane)!.innerHTML = rows.length ? `<div class="table-scroll"><table class="table table-compact"><thead><tr><th>Name</th><th>Category</th><th>Shown</th><th class="num">In your items</th><th><span class="sr-only">Save</span></th></tr></thead><tbody>
      ${rows.map((i) => `<tr data-cid="${i.id}"><td><input value="${esc(i.name)}" maxlength="120" data-cn aria-label="Name"></td><td><input value="${esc(i.category)}" maxlength="60" list="cat-cats" data-cc aria-label="Category"></td>
        <td><input type="checkbox" data-ca ${i.active ? 'checked' : ''} aria-label="Show when adding items"></td><td class="num">${i.in_use || ''}</td><td><button class="btn btn-ghost btn-sm" data-csave>Save</button></td></tr>`).join('')}</tbody></table></div>`
      : emptyState('No names match', 'Try another search, or add the name above.');
  };
  draw();
  $<HTMLInputElement>('[data-cq]', pane)!.addEventListener('input', debounce((e: Event) => { q = (e.target as HTMLInputElement).value.trim().toLowerCase(); draw(); }, 120));
  $<HTMLFormElement>('[data-cadd]', pane)!.addEventListener('submit', (e) => {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement; const v = formValues(form);
    withBusy(form.querySelector('button'), async () => {
      try { await call('save_catalogue_item', { id: null, name: v.name, category: v.category ?? '' }); toast('Added to the catalogue'); await cataloguePane(pane); }
      catch (x) { toast(errText(x), 'error'); }
    });
  });
  pane.onclick = (e) => {
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-csave]');
    if (!b) return;
    const tr = b.closest<HTMLElement>('tr')!;
    withBusy(b, async () => {
      try {
        await call('save_catalogue_item', { id: Number(tr.dataset.cid), name: $<HTMLInputElement>('[data-cn]', tr)!.value, category: $<HTMLInputElement>('[data-cc]', tr)!.value, active: $<HTMLInputElement>('[data-ca]', tr)!.checked });
        toast('Saved');
      } catch (x) { toast(errText(x), 'error'); }
    });
  };
}

// ---------------------------------------------------------------- recipes

/** Ingredients used for ONE unit of a meal or service. Selling it takes these out of stock. */
async function recipeForm(p: Product, done: () => void) {
  const lines = await call<RecipeLine[]>('get_recipe', { productId: p.id });
  const materials = store.products.filter((x) => x.active && x.id !== p.id && x.kind !== 'service').sort((a, b) => a.name.localeCompare(b.name));
  const m = modal({ title: `Recipe: ${p.name}`, subtitle: `What goes into one ${p.unit}`, size: 'md', body: `<form class="stack">
    <p class="muted small">Each sale of ${esc(p.name)} takes these ingredients out of stock, and its cost becomes the cost of the ingredients. Leave the list empty to remove the recipe.</p>
    ${p.track_stock ? `<p class="callout callout-info small">${icon('alert', 16)}<span>${esc(p.name)} also keeps its own stock count. For meals cooked to order, edit the item and untick <b>Track stock</b>, so only the ingredients are counted.</span></p>` : ''}
    <div data-rlines></div>
    <div><button type="button" class="btn btn-ghost btn-sm" data-radd>${icon('plus', 15)} Add ingredient</button></div>
    <div class="sum-row"><span>Ingredient cost per ${esc(p.unit)}</span><b data-rcost></b></div>
    <p class="muted small" data-rmargin></p>
    <p class="form-error" role="alert" data-err></p>
    <div class="form-actions"><button type="button" class="btn btn-ghost" data-close>Cancel</button><button class="btn btn-primary">Save recipe</button></div></form>` });
  const form = m.el.querySelector('form')!;
  const rows: Array<{ id: number; q: number }> = lines.map((l) => ({ id: l.material_id, q: l.quantity }));
  const box = $('[data-rlines]', form)!;
  const cost = () => rows.reduce((a, r) => a + Math.round((materials.find((x) => x.id === r.id)?.cost_price_kobo ?? 0) * r.q), 0);
  const sums = () => {
    const c = cost();
    $('[data-rcost]', form)!.textContent = money(c);
    $('[data-rmargin]', form)!.textContent = c && p.selling_price_kobo ? `Sells at ${money(p.selling_price_kobo)}, leaving ${money(p.selling_price_kobo - c)} (${Math.round(((p.selling_price_kobo - c) / p.selling_price_kobo) * 100)}%) before other costs.` : '';
  };
  const draw = () => {
    box.innerHTML = rows.map((r, i) => {
      const mat = materials.find((x) => x.id === r.id);
      return `<div class="rline" data-i="${i}"><select data-k="id" aria-label="Ingredient"><option value="">Choose…</option>${materials.map((x) => `<option value="${x.id}" ${x.id === r.id ? 'selected' : ''}>${esc(x.name)}</option>`).join('')}</select>
        <span class="input-affix"><input data-k="q" inputmode="decimal" value="${r.q || ''}" aria-label="Quantity"><span class="affix">${esc(mat?.unit ?? '')}</span></span>
        <button type="button" class="icon-btn" data-rdrop="${i}" aria-label="Remove ingredient">${icon('close', 15)}</button></div>`;
    }).join('') || '<p class="muted small">No ingredients yet.</p>';
    sums();
  };
  draw();
  box.addEventListener('change', (e) => { const el = e.target as HTMLSelectElement; const i = Number(el.closest<HTMLElement>('[data-i]')?.dataset.i); if (el.dataset.k === 'id') { rows[i].id = Number(el.value); draw(); } });
  box.addEventListener('input', (e) => { const el = e.target as HTMLInputElement; const i = Number(el.closest<HTMLElement>('[data-i]')?.dataset.i); if (el.dataset.k === 'q') { rows[i].q = Number(el.value.replace(',', '.')) || 0; sums(); } });
  box.addEventListener('click', (e) => { const d = (e.target as HTMLElement).closest<HTMLElement>('[data-rdrop]'); if (d) { rows.splice(Number(d.dataset.rdrop), 1); draw(); } });
  $('[data-radd]', form)!.addEventListener('click', () => { rows.push({ id: 0, q: 0 }); draw(); });
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const used = rows.filter((r) => r.id);
    if (used.some((r) => !(r.q > 0))) { $('[data-err]', form)!.textContent = 'Every ingredient needs a quantity.'; return; }
    withBusy($<HTMLButtonElement>('.btn-primary', form), async () => {
      try { await call('save_recipe', { productId: p.id, lines: used.map((r) => ({ material_id: r.id, quantity: r.q })) }); }
      catch (x) { $('[data-err]', form)!.textContent = errText(x); return; }
      toast(used.length ? 'Recipe saved' : 'Recipe removed'); m.close(); done();
    });
  });
}

// ---------------------------------------------------------------- expiry

async function expiryPane(pane: HTMLElement) {
  const warn = Number(store.settings.expiry_warn_days || 30);
  let within: number | null = warn;
  pane.innerHTML = `<div class="toolbar"><div class="chips" role="group" aria-label="Show">
      <button class="chip is-on" data-within="${warn}">Expired or due in ${warn} days</button><button class="chip" data-within="90">Next 90 days</button><button class="chip" data-within="all">All batches</button></div></div>
    <section class="panel flush" data-batches></section>`;
  const load = async () => {
    const rows = await call<Batch[]>('list_batches', { productId: null, withinDays: within });
    $('[data-batches]', pane)!.innerHTML = rows.length ? `<div class="table-scroll"><table class="table"><thead><tr><th>${esc(store.label('item'))}</th><th>Batch</th><th>Expiry date</th><th class="num">Left</th><th class="actions-col"></th></tr></thead><tbody>
      ${rows.map((b) => `<tr><td><b>${esc(b.product_name)}</b></td><td>${esc(b.batch_no || '—')}</td><td>${esc(dateLabel(b.expiry_date))} ${b.days_left < 0 ? `<span class="pill pill-bad">Expired ${-b.days_left} day${b.days_left === -1 ? '' : 's'} ago</span>` : b.days_left <= warn ? `<span class="pill pill-warn">${b.days_left === 0 ? 'Today' : `${b.days_left} day${b.days_left === 1 ? '' : 's'} left`}</span>` : `<span class="muted small">${b.days_left} days</span>`}</td>
        <td class="num">${qty(b.quantity_left)} <small class="muted">${esc(b.unit)}</small></td>
        <td class="actions-col">${b.days_left < 0 ? `<button class="btn btn-ghost btn-sm btn-danger-text" data-writeoff="${b.id}">Remove from stock</button>` : ''}</td></tr>`).join('')}</tbody></table></div>`
      : emptyState('Nothing expiring', 'Turn on “Track expiry dates” for an item, then record the expiry date when stock arrives.');
    pane.onclick = async (e) => {
      const t = e.target as HTMLElement;
      const ch = t.closest<HTMLElement>('[data-within]');
      if (ch) { within = ch.dataset.within === 'all' ? null : Number(ch.dataset.within); pane.querySelectorAll('[data-within]').forEach((c) => c.classList.toggle('is-on', c === ch)); load(); return; }
      const w = t.closest<HTMLElement>('[data-writeoff]');
      if (!w) return;
      const b = rows.find((x) => x.id === Number(w.dataset.writeoff))!;
      if (await confirmDialog({ title: `Remove expired ${b.product_name}?`, message: `${qty(b.quantity_left)} ${b.unit} from batch ${b.batch_no || '(no number)'} will be taken out of stock as expired.`, confirm: 'Remove from stock', danger: true }) === null) return;
      try {
        await call('adjust_stock', { input: { product_id: b.product_id, mode: 'stock_out', quantity: b.quantity_left, unit_cost_kobo: null, note: `Expired (batch ${b.batch_no || b.expiry_date})`, batch_id: b.id } });
        toast('Expired stock removed'); load();
      } catch (x) { toast(errText(x), 'error'); }
    };
  };
  await load();
}

// ---------------------------------------------------------------- labels

function labelsDialog() {
  const items = store.products.filter((p) => p.active && p.kind !== 'material').sort((a, b) => a.name.localeCompare(b.name));
  const copies = new Map<number, number>();
  const m = modal({ title: 'Print labels', subtitle: 'Price labels with barcodes for shelves and products', size: 'lg', body: `<div class="stack">
    <div class="toolbar tight"><div class="search-field grow">${icon('search', 16)}<input type="search" data-lq placeholder="Find ${esc(store.label('items').toLowerCase())}"></div>
      <label class="field inline-field"><span>Label size</span><select data-size><option value="a4">A4 sheet, 24 per page (63.5 × 33.9 mm)</option><option value="roll">Label printer roll (50 × 30 mm)</option></select></label></div>
    <div class="label-pick" data-list></div>
    <p class="muted small">Items without a barcode get an in-store code starting with 20, which any scanner reads. Their barcode is saved so the till recognises it.</p>
    <div class="form-actions"><span class="push-left muted" data-count>0 labels</span><button type="button" class="btn btn-ghost" data-close>Cancel</button><button class="btn btn-primary" data-go>${icon('print', 16)} Print labels</button></div></div>` });
  const list = $('[data-list]', m.el)!;
  const draw = (q = '') => {
    const ql = q.toLowerCase();
    list.innerHTML = items.filter((p) => !ql || p.name.toLowerCase().includes(ql) || p.sku.toLowerCase().includes(ql)).slice(0, 300).map((p) => `<label class="label-row"><span><b>${esc(p.name)}</b><small class="muted block">${esc(p.barcode || 'No barcode yet')} · ${money(p.selling_price_kobo)}</small></span>
      <input type="number" min="0" max="500" class="w-num" data-copies="${p.id}" value="${copies.get(p.id) ?? 0}" aria-label="Number of labels for ${esc(p.name)}"></label>`).join('') || '<p class="muted">No match.</p>';
  };
  const count = () => { const n = [...copies.values()].reduce((a, b) => a + b, 0); $('[data-count]', m.el)!.textContent = `${n} label${n === 1 ? '' : 's'}`; };
  draw();
  $('[data-lq]', m.el)!.addEventListener('input', debounce((e: Event) => draw((e.target as HTMLInputElement).value), 150));
  list.addEventListener('input', (e) => { const el = e.target as HTMLInputElement; if (el.dataset.copies) { copies.set(Number(el.dataset.copies), Math.max(0, Math.min(500, Math.round(Number(el.value) || 0)))); count(); } });
  $<HTMLButtonElement>('[data-go]', m.el)!.addEventListener('click', (e) => withBusy(e.currentTarget as HTMLButtonElement, async () => {
    const chosen = [...copies.entries()].filter(([, n]) => n > 0);
    if (!chosen.length) { toast('Enter how many labels you need for at least one item', 'error'); return; }
    const codes = new Map(await call<Array<[number, string]>>('generate_barcodes', { productIds: chosen.map(([id]) => id) }));
    await store.loadProducts();
    const roll = ($('[data-size]', m.el) as HTMLSelectElement).value === 'roll';
    const biz = esc(store.settings.business_name || '');
    const one = (p: Product) => `<div class="plabel ${roll ? 'plabel-roll' : ''}"><span class="plabel-biz">${biz}</span><b class="plabel-name">${esc(p.name)}</b><span class="plabel-price">${money(p.selling_price_kobo)}<small>/${esc(p.unit)}</small></span>${barcodeSvg(codes.get(p.id) || p.barcode, { widthMm: roll ? 44 : 52, heightMm: roll ? 9 : 10 })}</div>`;
    const html = chosen.flatMap(([id, n]) => { const p = store.products.find((x) => x.id === id)!; return Array.from({ length: n }, () => one(p)); }).join('');
    await printHtml(`<div class="label-sheet ${roll ? 'is-roll' : ''}">${html}</div>`, roll ? '@page { size: 50mm 30mm; margin: 0; }' : '@page { size: A4; margin: 12.9mm 7.2mm; }');
  }));
}

// ---------------------------------------------------------------- categories

async function categoriesPane(pane: HTMLElement) {
  await store.loadCategories();
  pane.innerHTML = `<section class="panel narrow">
    <header class="panel-head"><div><h2>Categories</h2><p class="muted small">Group ${esc(store.label('items').toLowerCase())} on the till and in reports. Lower numbers show first.</p></div></header>
    <form class="inline-form" data-add>
      <input name="name" maxlength="60" required placeholder="New category name" aria-label="New category name">
      <input name="sort" type="number" min="0" max="9999" value="${store.categories.length + 1}" aria-label="Order" class="w-num">
      <button class="btn btn-primary">${icon('plus', 16)} Add</button>
    </form>
    ${store.categories.length ? `<ul class="cat-list">${store.categories.map((c) => `<li data-id="${c.id}">
      <input value="${esc(c.name)}" maxlength="60" data-name aria-label="Category name">
      <input type="number" class="w-num" value="${c.sort_order}" data-sort aria-label="Order">
      <span class="muted small">${c.item_count} ${c.item_count === 1 ? 'item' : 'items'}</span>
      <button class="btn btn-ghost btn-sm" data-save>Save</button>
      <button class="icon-btn" data-del aria-label="Delete ${esc(c.name)}">${icon('trash', 16)}</button>
    </li>`).join('')}</ul>` : '<p class="muted pad">No categories yet.</p>'}
  </section>`;
  $<HTMLFormElement>('[data-add]', pane)!.addEventListener('submit', (e) => {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement;
    const v = formValues(form);
    withBusy(form.querySelector('button'), async () => { await call('save_category', { id: null, name: v.name, sortOrder: Number(v.sort) || 0 }); toast('Category added'); await categoriesPane(pane); });
  });
  pane.onclick = async (e) => {
    const t = e.target as HTMLElement;
    const li = t.closest<HTMLElement>('li[data-id]');
    if (!li) return;
    const id = Number(li.dataset.id);
    if (t.closest('[data-save]')) withBusy(t.closest('button'), async () => {
      await call('save_category', { id, name: ($('[data-name]', li) as HTMLInputElement).value, sortOrder: Number(($('[data-sort]', li) as HTMLInputElement).value) || 0 });
      toast('Category saved'); await categoriesPane(pane);
    });
    if (t.closest('[data-del]')) {
      if (await confirmDialog({ title: 'Delete this category?', message: 'Items in it are kept and become uncategorised.', confirm: 'Delete category', danger: true }) === null) return;
      try { await call('delete_category', { id }); toast('Category deleted'); await categoriesPane(pane); } catch (x) { toast(errText(x), 'error'); }
    }
  };
}

// ---------------------------------------------------------------- history

async function historyPane(pane: HTMLElement) {
  const today = new Date();
  const from = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 30);
  pane.innerHTML = `<div class="toolbar">
      <select data-h="product" aria-label="${esc(store.label('item'))}"><option value="">All ${esc(store.label('items').toLowerCase())}</option>${store.products.filter((p) => p.track_stock).map((p) => `<option value="${p.id}">${esc(p.name)}</option>`).join('')}</select>
      <label class="date-field"><span>From</span><input type="date" data-h="from" value="${isoDate(from)}"></label>
      <label class="date-field"><span>To</span><input type="date" data-h="to" value="${isoDate(today)}"></label>
      <button class="btn btn-ghost" data-hexport>${icon('download', 16)} Export</button>
    </div><section class="panel flush" data-hist></section>`;
  let rows: Movement[] = [];
  const load = async () => {
    const val = (k: string) => ($(`[data-h="${k}"]`, pane) as HTMLInputElement).value;
    rows = await call<Movement[]>('list_movements', { productId: val('product') ? Number(val('product')) : null, from: val('from'), to: val('to') });
    $('[data-hist]', pane)!.innerHTML = rows.length ? `<div class="table-scroll"><table class="table">
      <thead><tr><th>When</th><th>${esc(store.label('item'))}</th><th>Change</th><th class="num">Quantity</th><th>Reason / note</th><th>By</th></tr></thead>
      <tbody>${rows.map((r) => `<tr><td>${esc(relativeDay(r.created_at))}</td><td>${esc(r.product_name)}</td><td><span class="move move-${r.quantity_delta >= 0 ? 'in' : 'out'}">${esc(MOVE_LABEL[r.movement_type] ?? r.movement_type)}</span></td>
        <td class="num"><b class="${r.quantity_delta >= 0 ? 'ok-text' : ''}">${r.quantity_delta >= 0 ? '+' : '−'}${qty(Math.abs(r.quantity_delta))}</b> <small class="muted">${esc(r.unit)}</small>${r.unit_label && r.unit_label !== r.unit ? `<small class="muted block">${qty(r.unit_qty)} ${esc(r.unit_label)}</small>` : ''}</td>
        <td>${r.reason && r.reason !== 'sale' && r.reason !== 'received' ? `<span class="pill pill-mute">${esc(REASONS.find(([k]) => k === r.reason)?.[1] ?? r.reason)}</span> ` : ''}${esc(r.note)}${r.receipt_no ? ` <small class="muted">${esc(r.receipt_no)}</small>` : ''}</td><td>${esc(r.user_name || '—')}</td></tr>`).join('')}</tbody></table></div>`
      : emptyState('No stock changes', 'Nothing was received, sold or adjusted in this period.');
  };
  await load();
  pane.onchange = (e) => { if ((e.target as HTMLElement).closest('[data-h]')) load().catch((x) => toast(errText(x), 'error')); };
  pane.onclick = (e) => {
    if (!(e.target as HTMLElement).closest('[data-hexport]')) return;
    exportCsv(`stock-history-${isoDate(new Date())}.csv`, ['Date', 'Item', 'Change', 'Quantity', 'Unit', 'Entered as', 'Unit cost', 'Reason', 'Note', 'Receipt', 'By'],
      rows.map((r) => [r.created_at, r.product_name, MOVE_LABEL[r.movement_type] ?? r.movement_type, r.quantity_delta, r.unit, r.unit_label ? `${qty(r.unit_qty)} ${r.unit_label}` : '', nairaPlain(r.unit_cost_kobo), r.reason, r.note, r.receipt_no, r.user_name]));
  };
}
