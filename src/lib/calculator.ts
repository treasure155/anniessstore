import { icon } from './icons';
import { copyText } from './clipboard';
import { esc, toast } from './dom';

/* ------------------------------------------------------------------ maths */

type Tok = { t: 'num'; v: number } | { t: 'op'; v: '+' | '-' | '*' | '/' } | { t: 'pct' } | { t: '(' } | { t: ')' };

/** Rounds away binary noise (0.1 + 0.2 = 0.3), keeping up to 10 decimal places. */
const tidy = (n: number) => Math.round(n * 1e10) / 1e10;

function tokenize(src: string): Tok[] {
  const s = src.replace(/,/g, '').replace(/[×xX]/g, '*').replace(/÷/g, '/').replace(/−/g, '-');
  const out: Tok[] = [];
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (c === ' ') { i++; continue; }
    if (/[0-9.]/.test(c)) {
      let j = i;
      while (j < s.length && /[0-9.]/.test(s[j])) j++;
      const raw = s.slice(i, j);
      if ((raw.match(/\./g) || []).length > 1) throw new Error('Too many decimal points');
      out.push({ t: 'num', v: raw === '.' ? 0 : Number(raw) });
      i = j; continue;
    }
    if ('+-*/'.includes(c)) { out.push({ t: 'op', v: c as '+' }); i++; continue; }
    if (c === '%') { out.push({ t: 'pct' }); i++; continue; }
    if (c === '(' || c === ')') { out.push({ t: c }); i++; continue; }
    throw new Error(`Unexpected "${c}"`);
  }
  return out;
}

/**
 * Evaluates a calculator expression without eval(). Precedence: brackets, × ÷, then + −.
 * Percent works the way shop calculators do:
 *   200 + 10%  = 220   (adds 10% of 200)      200 − 10% = 180
 *   200 × 10%  = 20    (10% of 200)           50%       = 0.5
 */
export function evaluate(src: string): number {
  const toks = tokenize(src);
  let pos = 0;
  const peek = () => toks[pos];

  // factor := ('-' | '+') factor | number '%'? | '(' expr ')' '%'?
  function factor(): number {
    const tk = peek();
    if (!tk) throw new Error('Incomplete');
    if (tk.t === 'op' && (tk.v === '-' || tk.v === '+')) { pos++; const v = factor(); return tk.v === '-' ? -v : v; }
    let v: number;
    if (tk.t === 'num') { pos++; v = tk.v; }
    else if (tk.t === '(') {
      pos++; v = expr();
      if (peek()?.t !== ')') throw new Error('Missing )');
      pos++;
    } else throw new Error('Incomplete');
    return v;
  }
  // A "%" after a factor marks it as a percentage; the caller decides what it is a percent of.
  function pctFactor(): { v: number; pct: boolean } {
    const v = factor();
    if (peek()?.t === 'pct') { pos++; return { v, pct: true }; }
    return { v, pct: false };
  }
  function term(): number {
    const first = pctFactor();
    let acc = first.pct ? first.v / 100 : first.v;
    for (;;) {
      const tk = peek();
      if (!tk || tk.t !== 'op' || (tk.v !== '*' && tk.v !== '/')) return acc;
      pos++;
      const r = pctFactor();
      const rv = r.pct ? r.v / 100 : r.v;
      if (tk.v === '*') acc *= rv;
      else { if (rv === 0) throw new Error('Cannot divide by zero'); acc /= rv; }
    }
  }
  function expr(): number {
    let acc = term();
    for (;;) {
      const tk = peek();
      if (!tk || tk.t !== 'op' || (tk.v !== '+' && tk.v !== '-')) return acc;
      pos++;
      // "a + b%" means a plus b percent of a.
      const save = pos;
      const r = pctFactor();
      const next = peek();
      if (r.pct && (!next || next.t === ')' || (next.t === 'op' && (next.v === '+' || next.v === '-')))) {
        const part = acc * (r.v / 100);
        acc = tk.v === '+' ? acc + part : acc - part;
        continue;
      }
      pos = save;
      const rv = term();
      acc = tk.v === '+' ? acc + rv : acc - rv;
    }
  }

  if (!toks.length) return 0;
  const v = expr();
  if (pos < toks.length) throw new Error(peek()?.t === ')' ? 'Missing (' : 'Incomplete');
  if (!Number.isFinite(v)) throw new Error('Number too large');
  return tidy(v);
}

const fmt = new Intl.NumberFormat('en-NG', { maximumFractionDigits: 10 });
/** 1234567.5 → "1,234,567.5" */
export const formatResult = (n: number) => (n < 0 ? '−' : '') + fmt.format(Math.abs(n));
/** Shows the typed expression with thousands separators and proper signs. */
const pretty = (s: string) => s
  .replace(/\d+(\.\d*)?/g, (m) => { const [a, b] = m.split('.'); return fmt.format(Number(a)) + (b !== undefined ? `.${b}` : ''); })
  .replace(/\*/g, ' × ').replace(/\//g, ' ÷ ').replace(/\+/g, ' + ').replace(/(?<=[\d%)]) ?-/g, ' − ')
  .replace(/\s+/g, ' ').trim();

/* ------------------------------------------------------------------ panel */

const HISTORY_KEY = 'estock.calc.history';
const loadHistory = (): Array<{ e: string; r: number }> => { try { return JSON.parse(localStorage.getItem(HISTORY_KEY) || '[]').slice(0, 12); } catch { return []; } };
const saveHistory = (h: Array<{ e: string; r: number }>) => { try { localStorage.setItem(HISTORY_KEY, JSON.stringify(h.slice(0, 12))); } catch { /* storage unavailable */ } };

const KEYS: Array<[label: string, value: string, cls?: string]> = [
  ['C', 'clear', 'k-fn'], ['⌫', 'back', 'k-fn'], ['%', '%', 'k-fn'], ['÷', '/', 'k-op'],
  ['7', '7'], ['8', '8'], ['9', '9'], ['×', '*', 'k-op'],
  ['4', '4'], ['5', '5'], ['6', '6'], ['−', '-', 'k-op'],
  ['1', '1'], ['2', '2'], ['3', '3'], ['+', '+', 'k-op'],
  ['00', '00'], ['0', '0'], ['.', '.'], ['=', '=', 'k-eq'],
];

let panel: HTMLElement | null = null;
let target: HTMLInputElement | null = null;

const isTypingField = (el: Element | null): el is HTMLInputElement =>
  !!el && el instanceof HTMLInputElement && ['text', 'number', 'search', 'tel', ''].includes(el.type) && !el.readOnly && !el.disabled;

/** Opens (or closes) the calculator. It floats over any page so it can be used mid-sale. */
export function toggleCalculator() {
  if (panel) { closeCalculator(); return; }
  openCalculator();
}

export function closeCalculator() {
  if (!panel) return;
  panel.remove();
  panel = null;
  document.removeEventListener('keydown', onKey, true);
  document.body.classList.remove('has-calc');
  if (target && document.contains(target)) target.focus();
  target = null;
}

let expr = '';
let justEvaluated = false;
let lastSum = ''; // the sum just worked out, shown above its answer

function openCalculator() {
  const active = document.activeElement;
  target = isTypingField(active) && !active.closest('.calc') ? active : null;
  panel = document.createElement('section');
  panel.className = 'calc';
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-label', 'Calculator');
  panel.innerHTML = `
    <header class="calc-head">
      <b>${icon('calculator', 18)} Calculator</b>
      <span class="calc-hint"><kbd>F4</kbd> open/close</span>
      <button type="button" class="icon-btn" data-calc="history" aria-label="History" title="History">${icon('clock', 18)}</button>
      <button type="button" class="icon-btn" data-calc="close" aria-label="Close calculator" title="Close (Esc)">${icon('close', 18)}</button>
    </header>
    <div class="calc-screen" aria-live="polite">
      <div class="calc-expr" data-expr></div>
      <div class="calc-result" data-result>0</div>
    </div>
    <div class="calc-history" data-history hidden></div>
    <div class="calc-keys">${KEYS.map(([l, v, c]) => `<button type="button" class="calc-key ${c || ''}" data-key="${v}" aria-label="${l === '⌫' ? 'Delete last' : l === 'C' ? 'Clear' : l}">${l}</button>`).join('')}</div>
    <div class="calc-actions">
      <button type="button" class="btn btn-ghost btn-sm" data-calc="copy">${icon('layers', 15)} Copy</button>
      ${target ? `<button type="button" class="btn btn-primary btn-sm" data-calc="use">${icon('check', 15)} Put in the box</button>` : ''}
    </div>`;
  document.body.appendChild(panel);
  document.body.classList.add('has-calc');
  panel.addEventListener('click', onClick);
  document.addEventListener('keydown', onKey, true);
  render();
  panel.querySelector<HTMLElement>('[data-key="="]')?.focus();
}

function preview(): { text: string; ok: boolean } {
  if (!expr) return { text: '0', ok: true };
  try { return { text: formatResult(evaluate(expr)), ok: true }; } catch { return { text: '', ok: false }; }
}

function render(error = '') {
  if (!panel) return;
  panel.querySelector('[data-expr]')!.textContent = justEvaluated && lastSum ? `${lastSum} =` : expr ? pretty(expr) : '';
  const res = panel.querySelector<HTMLElement>('[data-result]')!;
  const p = preview();
  res.textContent = error || (p.ok ? p.text : res.textContent || '0');
  res.classList.toggle('is-error', !!error);
  res.classList.toggle('is-final', justEvaluated && !error);
}

function press(k: string) {
  const last = expr.slice(-1);
  if (k === 'clear') { expr = ''; justEvaluated = false; return render(); }
  if (k === 'back') { expr = justEvaluated ? '' : expr.slice(0, -1); justEvaluated = false; return render(); }
  if (k === '=') {
    if (!expr) return;
    try {
      const r = evaluate(expr);
      const h = loadHistory(); h.unshift({ e: pretty(expr), r }); saveHistory(h);
      lastSum = pretty(expr); expr = String(r); justEvaluated = true; render(); renderHistory();
    } catch (e) { render((e as Error).message); }
    return;
  }
  const isOp = '+-*/'.includes(k);
  if (justEvaluated && !isOp && k !== '%') expr = ''; // a new number starts a new sum
  justEvaluated = false;
  if (isOp) {
    if (!expr && k !== '-') return;
    if ('+-*/'.includes(last) && !(k === '-' && '*/'.includes(last))) expr = expr.slice(0, -1); // swap the operator
  }
  if (k === '.') {
    const seg = expr.split(/[+\-*/%()]/).pop() || '';
    if (seg.includes('.')) return;
    if (!seg) expr += '0';
  }
  if (k === '%' && (!expr || '+-*/%('.includes(last))) return;
  if (expr.replace(/[^0-9]/g, '').length >= 30) return;
  expr += k;
  render();
}

function renderHistory() {
  const box = panel?.querySelector<HTMLElement>('[data-history]');
  if (!box) return;
  const h = loadHistory();
  box.innerHTML = h.length
    ? `${h.map((x, i) => `<button type="button" class="calc-h" data-h="${i}"><span>${esc(x.e)} =</span><b>${formatResult(x.r)}</b></button>`).join('')}<button type="button" class="calc-h-clear" data-calc="clear-history">Clear history</button>`
    : '<p class="calc-h-empty">No calculations yet.</p>';
}

async function onClick(e: MouseEvent) {
  const t = e.target as HTMLElement;
  const key = t.closest<HTMLElement>('[data-key]');
  if (key) { press(key.dataset.key!); return; }
  const h = t.closest<HTMLElement>('[data-h]');
  if (h) { const item = loadHistory()[Number(h.dataset.h)]; if (item) { lastSum = item.e; expr = String(item.r); justEvaluated = true; render(); } return; }
  const act = t.closest<HTMLElement>('[data-calc]')?.dataset.calc;
  if (act === 'close') closeCalculator();
  else if (act === 'history') {
    const box = panel!.querySelector<HTMLElement>('[data-history]')!;
    box.hidden = !box.hidden;
    if (!box.hidden) renderHistory();
  } else if (act === 'clear-history') { saveHistory([]); renderHistory(); }
  else if (act === 'copy' || act === 'use') {
    let r: number;
    try { r = evaluate(expr || '0'); } catch (err) { render((err as Error).message); return; }
    if (act === 'copy') {
      const ok = await copyText(String(r)).catch(() => false);
      toast(ok ? `Copied ${formatResult(r)}` : 'Could not copy', ok ? 'ok' : 'error');
    } else if (target && document.contains(target)) {
      target.value = String(r);
      target.dispatchEvent(new Event('input', { bubbles: true }));
      target.dispatchEvent(new Event('change', { bubbles: true }));
      closeCalculator();
    }
  }
}

function onKey(e: KeyboardEvent) {
  if (!panel) return;
  if (e.key === 'F4') { e.preventDefault(); closeCalculator(); return; }
  // Typing in another box on the page (or a pop-up) is left alone.
  const t = e.target as HTMLElement | null;
  if (t && !panel.contains(t) && (t.matches('input, textarea, select, [contenteditable="true"]') || document.body.classList.contains('has-modal'))) return;
  if (e.ctrlKey || e.metaKey || e.altKey) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'c' && !window.getSelection()?.toString()) { e.preventDefault(); void onClick({ target: panel.querySelector('[data-calc="copy"]') } as unknown as MouseEvent); }
    return;
  }
  const map: Record<string, string> = { Enter: '=', '=': '=', Backspace: 'back', Delete: 'clear', x: '*', X: '*', '×': '*', '÷': '/', ',': '' };
  let k = e.key in map ? map[e.key] : e.key;
  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeCalculator(); return; }
  if (k === '') { e.preventDefault(); return; }
  if (/^[0-9]$/.test(k) || ['+', '-', '*', '/', '.', '%', '(', ')', '=', 'back', 'clear'].includes(k)) {
    e.preventDefault(); e.stopPropagation();
    if (k === '(' || k === ')') { justEvaluated = false; expr += k; render(); return; }
    press(k);
    const btn = panel.querySelector<HTMLElement>(`[data-key="${CSS.escape(k)}"]`);
    if (btn) { btn.classList.add('is-pressed'); setTimeout(() => btn.classList.remove('is-pressed'), 120); }
  }
}
