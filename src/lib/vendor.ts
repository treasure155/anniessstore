/** Who sells Annies Cosmetics licence keys. Shown on the activation screen and in Settings → Licence. */
export const VENDOR = {
  name: 'TechAlpha Hub',
  whatsapp: '+2347066155981',
  phoneDisplay: '+234 706 615 5981',
  email: 'info@techalphahub.online',
  prices: ['₦30,000 per year', '₦3,000 per month'],
  /** Online checkout on the TechAlpha Hub website (Flutterwave). The key is sent back to the app automatically. */
  buyUrl: 'https://techalphahub.online/estock/buy',
  plans: [
    { id: 'year', label: '1 year', price: '₦30,000' },
    { id: 'month', label: '1 month', price: '₦3,000' },
  ],
};

export function buyLink(installId: string, plan: string, businessName = '', version = ''): string {
  const q = new URLSearchParams({ install: installId, plan });
  if (businessName) q.set('business', businessName);
  if (version) q.set('v', version);
  return `${VENDOR.buyUrl}?${q.toString()}`;
}

export function keyRequestText(installId: string, businessName = ''): string {
  return [
    `Hello ${VENDOR.name}, please send me an Annies Cosmetics licence key.`,
    '',
    `Install ID: ${installId}`,
    `Business name: ${businessName}`,
    'Plan (yearly ₦30,000 or monthly ₦3,000): ',
  ].join('\n');
}
