/**
 * Selling units on the screen. Stock is always counted in the item's base
 * unit (`product.unit`); each extra unit holds `factor` base units.
 * The backend repeats every calculation; these are for display and checks.
 */
import { money, qty } from './format';
import type { Product, ProductUnit } from '../types';

/** 6 decimal places, the same rounding the backend uses (9.5 cups stays 9.5). */
export const q6 = (n: number) => Math.round(n * 1e6) / 1e6;

export interface SaleUnit { id: number | null; name: string; factor: number; price: number; wholesale: number; wholesaleMin: number; barcode: string }

/** The base unit first, then the extra units, biggest first. */
export function unitsOf(p: Product): SaleUnit[] {
  const base: SaleUnit = { id: null, name: p.unit, factor: 1, price: p.selling_price_kobo, wholesale: p.wholesale_price_kobo, wholesaleMin: p.wholesale_min_qty, barcode: p.barcode };
  const extra = (p.units ?? []).map((u) => ({ id: u.id, name: u.name, factor: u.factor, price: u.price_kobo > 0 ? u.price_kobo : Math.round(p.selling_price_kobo * u.factor), wholesale: u.wholesale_price_kobo, wholesaleMin: u.wholesale_min_qty, barcode: u.barcode }));
  extra.sort((a, b) => b.factor - a.factor);
  return [...extra, base];
}

export const hasUnits = (p: Product) => (p.units?.length ?? 0) > 0;
export const unitById = (p: Product, id: number | null) => unitsOf(p).find((u) => u.id === id) ?? unitsOf(p)[unitsOf(p).length - 1];
export const purchaseUnit = (p: Product): ProductUnit | undefined => p.units?.find((u) => u.is_purchase) ?? [...(p.units ?? [])].sort((a, b) => b.factor - a.factor)[0];

const IRREGULAR: Record<string, string> = { loaf: 'loaves', half: 'halves', knife: 'knives', leaf: 'leaves', shelf: 'shelves', person: 'people' };

/** English plural of a unit name: bag → bags, box → boxes, loaf → loaves. */
export function pluralName(name: string): string {
  const words = name.split(' ');
  const last = words.pop() ?? '';
  const lower = last.toLowerCase();
  let p: string;
  if (!last || lower.endsWith('s') || /\d/.test(last) || ['ml', 'cl', 'g', 'kg', 'l'].includes(lower)) p = last;
  else if (IRREGULAR[lower]) p = IRREGULAR[lower];
  else if (/(x|z|ch|sh)$/.test(lower)) p = `${last}es`;
  else if (/[^aeiou]y$/.test(lower)) p = `${last.slice(0, -1)}ies`;
  else p = `${last}s`;
  return [...words, p].join(' ');
}

export function plural(n: number, name: string): string {
  return `${qty(n)} ${Math.abs(Math.abs(n) - 1) < 1e-9 || !name ? name : pluralName(name)}`;
}

/** "499 bags, 227 cups" */
export function mixedLabel(baseQty: number, p: Product): string {
  const big = purchaseUnit(p);
  if (!big || big.factor <= 1 || Math.abs(baseQty) + 1e-9 < big.factor) return plural(q6(baseQty), p.unit);
  const abs = q6(Math.abs(baseQty));
  const whole = Math.floor(abs / big.factor + 1e-9);
  const rest = q6(abs - whole * big.factor);
  const sign = baseQty < 0 ? '−' : '';
  return rest <= 1e-9 ? `${sign}${plural(whole, big.name)}` : `${sign}${plural(whole, big.name)}, ${plural(rest, p.unit)}`;
}

/** "1 carton = 40 packets" */
export const conversionText = (u: { name: string; factor: number }, p: Product) => `1 ${u.name} = ${plural(u.factor, p.unit)}`;

export const unitPrice = (u: SaleUnit, q: number) => (u.wholesale > 0 && u.wholesaleMin > 0 && q + 1e-9 >= u.wholesaleMin ? u.wholesale : u.price);
export const priceTag = (u: SaleUnit) => `${u.name} ${money(u.price, { whole: true })}`;
