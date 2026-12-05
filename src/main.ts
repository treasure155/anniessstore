import '@fontsource/libre-franklin/400.css';
import '@fontsource/libre-franklin/500.css';
import '@fontsource/libre-franklin/600.css';
import '@fontsource/libre-franklin/700.css';
import '@fontsource/libre-franklin/800.css';
import '@fontsource/cormorant-garamond/600.css';
import '@fontsource/cormorant-garamond/700.css';
import '@fontsource/courier-prime/400.css';
import '@fontsource/courier-prime/700.css';
import './styles/base.css';
import './styles/app.css';
import './styles/views.css';
import './styles/print.css';
import './styles/v2.css';
import './styles/mobile.css';
import './styles/mobile-fixes.css';
import './styles/app2.css';
import './styles/v36.css';
import './styles/calculator.css';
import './styles/v37.css';
import './styles/annies.css';
import './lib/insets';
import './lib/enhance';

import { auth } from './api';
import { esc, toast } from './lib/dom';
import { autoUpdate } from './lib/app-update';
import { applyTheme } from './lib/theme';
import { store } from './store';
import type { SessionInfo } from './types';
import { renderAuth } from './views/auth';
import { mountShell } from './views/shell';
import { forceHeldPasswordSetup, heldStatus } from './views/held-password-ui';

const app = document.querySelector<HTMLDivElement>('#app')!;
let shell: ReturnType<typeof mountShell> | null = null;

async function signedIn(session: SessionInfo) {
  auth.set(session);
  await Promise.all([store.loadSettings(), store.loadTemplates(), store.loadPaymentMethods(), store.loadCategories()]);
  applyTheme(store.settings.theme_primary, store.settings.theme_secondary, store.settings.theme_mode);
  shell = mountShell(app, signOut);
  // One popup at a time: the Edit Held Password (Owner, until it is set), then any new version.
  heldPasswordFirst().then(() => autoUpdate()).catch(() => undefined);
}

/** v3.6: the Owner must create the Edit Held Password before anyone can hold receipts. */
async function heldPasswordFirst() {
  if (!auth.can('owner')) return;
  const st = await heldStatus().catch(() => null);
  if (st && !st.configured) await forceHeldPasswordSetup();
}

function signOut() {
  shell?.dispose();
  shell = null;
  auth.set(null);
  store.products = [];
  document.querySelectorAll('.modal-wrap').forEach((m) => m.remove());
  document.body.classList.remove('has-modal');
  start();
}

auth.onExpired(() => {
  if (!auth.session) return;
  toast('Your session ended. Sign in again to continue.', 'info');
  signOut();
});

async function start() {
  try {
    await renderAuth(app, signedIn);
  } catch (e) {
    app.innerHTML = `<div class="fatal"><h2>The local database could not be opened</h2><p>${esc(e instanceof Error ? e.message : e)}</p><p>Close and reopen the app. If this keeps happening, check that your user account can write to the app data folder.</p></div>`;
  }
}

// Disable the webview's default context menu outside text fields for a native feel.
document.addEventListener('contextmenu', (e) => {
  if (!(e.target as HTMLElement).closest('input, textarea, [contenteditable]')) e.preventDefault();
});

start();
