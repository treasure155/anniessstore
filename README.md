# Annies Cosmetics

Stock, sales and receipts app built for **Annies Cosmetics** only. Runs offline on **Windows and macOS**.

It has the same features as eStock Manager 3.7, set up for one business:

- **Create account and sign in.** The first run asks for the shop name and the owner account; nothing else.
- **No licence, no trial, no activation.** The app is always fully unlocked.
- **No security questions and no business-type picker.** Forgotten passwords are reset with the recovery key shown once at setup, or by the owner under Staff.
- **Your 30 perfume categories** (Eau de Parfum (EDP) … Travel-size Perfumes) and the **men's clothing line** (Male Trousers, Male Singlet, Male Boxers - Shorts, Male T-shirt) are loaded at setup. No products or prices are invented: the shop adds its own in Inventory, by hand or from Excel.
- **Purple and gold** theme and the Annies logo throughout. Colours can still be changed in Settings → Colours & theme.
- **No usage notice** is sent to TechAlpha.
- Owner, Manager and Cashier roles, point of sale, barcode scanning, split payments, credit customers, receipts (58/80 mm or A4), returns, shifts, purchases and suppliers, expenses, expiry dates, held sales, low-stock printing, calculator (F4), dashboard profit, All-time summary, Activity log, backups and automatic updates.

Built with Tauri 2 + Rust + SQLite and TypeScript + Vite.

## Where things live

| What | Where |
|---|---|
| Source, builds and releases | `github.com/treasure155/anniessstore` (public) |
| Installed apps check for updates at | `https://github.com/treasure155/anniessstore/releases/latest/download/latest.json` |
| Update signing key (private) | `~/.estock-keys/updater.key` on the admin Mac, shared with eStock. **Never commit it.** |
| GitHub secrets on the repo | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (set by `npm run setup-keys`) |
| Shop data on Windows | `%APPDATA%\online.techalphahub.anniescosmetics` |
| Shop data on Mac | `~/Library/Application Support/online.techalphahub.anniescosmetics` |
| Daily backups | `Documents/Annies Cosmetics Backups` |

## First-time setup (admin Mac)

```bash
npm install
npm run setup-keys     # writes the update public key and saves the two GitHub secrets
```

## Releasing a new version

1. Raise the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` (all three the same).
2. `npm run release` — commits, tags `vX.Y.Z` and pushes. GitHub Actions builds the Windows `.exe`/`.msi` and the Mac `.dmg`, then publishes the release.
3. Installed copies offer the update by themselves (Settings → Updates).

Release each version once. If a build fails, use **Re-run failed jobs**, never "Re-run all jobs" on a published release.

## Development

```bash
npm run tauri dev       # run the app
cd src-tauri && cargo test
npm run typecheck
```

## Edit Held Password reset

If the shop forgets the Edit Held Password, the request code (HR-…) is answered with `npm run held-password` (in this folder or the eStock one), because both apps check codes with the same TechAlpha key.
