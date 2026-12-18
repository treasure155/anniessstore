/** The user guide shown on the How to page. Plain HTML, written for shop owners and staff. */

export interface GuideSection { id: string; title: string; who?: string; html: string }

const table = (head: string[], rows: string[][]) =>
  `<div class="table-scroll"><table class="table guide-table"><thead><tr>${head.map((h) => `<th>${h}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;

export const GUIDE: GuideSection[] = [
  {
    id: 'about', title: 'What Annies Cosmetics does',
    html: `<p class="guide-lead">Annies Cosmetics keeps track of your stock, lets you sell at the counter, and gives customers printed or emailed receipts. It works on this computer without internet.</p>
    ${table(['Area', 'What you can do'], [
      ['Selling', 'Tap items or scan barcodes, change quantities (including 2.5 kg), give discounts, add a customer and take payment.'],
      ['Payments', 'Split one sale across cash, transfer, POS and others. The app works out change, and allows credit or part payment from a named customer.'],
      ['Receipts', 'Print on 58 mm or 80 mm thermal paper or on A4, email them, record later payments and void sales with a reason.'],
      ['Inventory', 'Products, services and internal materials, with barcodes, categories, reorder warnings, stock in and out, counts and full history.'],
      ['Customers', 'Contact details, what each customer has bought and what each owes.'],
      ['Reports', 'Sales, profit, money received by method, and best sellers for any period. Export to spreadsheets.'],
      ['Staff', 'Owner, Manager and Cashier accounts, each with its own sign-in and permissions.'],
      ['Your look', 'Your colours, logo, wording, currency and receipt layout.'],
      ['Recovery', 'Forgot password and Create a new owner account, protected by a recovery key. No internet needed.'],
      ['Selling units and wholesale', 'Sell the same stock by the piece, bottle, pack, dozen or carton, each with its own price, plus wholesale prices from a set quantity.'],
      ['Protected held receipts', 'Held receipts cannot be reduced without the Edit Held Password and a reason; every change is recorded.'],
      ['Excel', 'Import many items from Excel with a preview, and export items and stock.'],
      ['Returns and refunds', 'Take back part of a sale, put the goods back on the shelf and pay back the right amount.'],
      ['Shifts and cash-up', 'Open a shift with the cash in the drawer, close it with a count and see if anything is short.'],
      ['Purchases and suppliers', 'Record deliveries, what you still owe each supplier, and keep cost prices correct.'],
      ['Expenses and net profit', 'Record rent, salaries and other costs; reports show profit after expenses.'],
      ['Expiry dates', 'Record batches with expiry dates, sell the oldest first, and get warned before stock expires.'],
      ['WhatsApp and statements', 'Send receipts and customer statements of account on WhatsApp, or print them.'],
      ['Held sales and labels', 'Park a sale and serve the next customer; print shelf labels with barcodes.'],
      ['Item sales history', 'Each lot of stock from when it came in until it ran out: quantity sold, total sales, cost price and profit, with every receipt.'],
      ['Activity log', 'Every edit, price change, stock correction and void: who did it, when, and what it was before.'],
      ['Backups and updates', 'Automatic daily backups and safe updates from your provider.'],
    ])}
    <h3>Your categories</h3>
    <p>The app starts with your 30 perfume categories, from Eau de Parfum (EDP) to Travel-size Perfumes, and the men's clothing line: Male Trousers, Male Singlet, Male Boxers - Shorts and Male T-shirt. Add your products and prices in <b>Inventory</b>, and add, rename or remove categories under <b>Settings → Categories</b>.</p>`,
  },
  {
    id: 'navigate', title: 'Finding your way around',
    html: `
      <p>The <b>Home</b> screen shows today's sales and big tiles for each part of the app: <b>Sell</b>, <b>Stock</b>, <b>Money</b>, <b>Business</b> and <b>Help</b>. Tap a tile to see its pages, then tap the page you want.</p>
      <p>On a phone, the bar at the bottom takes you to Home, Sell, Receipts, Customers and Menu (every page). The arrow at the top left, or the phone's back button, returns to the previous page.</p>
      <p>On a computer, the buttons at the top right do the same, and <b>F2</b> opens New sale.</p>
      <p><b>About &amp; contact</b> (Help tile, or tap your initials) shows the app version and how to reach TechAlpha Hub for support.</p>`,
  },
  {
    id: 'setup', title: 'First-time setup',
    html: `<p class="guide-lead">The first time the app opens it asks two short questions. This is done once per computer.</p>
    <ol>
      <li><b>Your shop:</b> the shop name is filled in as Annies Cosmetics; change it if you like. Your perfume and clothing categories are added for you.</li>
      <li><b>Owner account:</b> your full name, a username (letters, numbers, dots, dashes or underscores) and a password of at least 8 characters.</li>
      <li><b>Save your recovery key:</b> the app shows a 16-character key such as <code>K7QM-4XPA-9TRB-2HWN</code>. Print it or write it down, tick the box, then continue.</li>
    </ol>
    <div class="guide-note"><b>Keep the recovery key private.</b> Anyone holding it can reset passwords and create an owner account. Store it away from the shop counter.</div>
    <h3>Before the first sale</h3>
    <ul class="guide-checks">
      <li><b>Settings → Business profile:</b> address, phone, email and logo.</li>
      <li><b>Settings → Receipts &amp; tax:</b> receipt title, footer, paper size and VAT.</li>
      <li><b>Settings → Payment methods:</b> turn off the ones you do not accept, and add OPay, Moniepoint and so on.</li>
      <li><b>Staff:</b> add an account for each manager and cashier.</li>
      <li><b>Inventory:</b> add your products with their prices and stock counts, or import them from Excel.</li>
    </ul>`,
  },
  {
    id: 'signin', title: 'Signing in, forgot password and new owner',
    html: `<p class="guide-lead">Everyone signs in with their own username and password. If a password is forgotten, the sign-in screen can reset it without internet.</p>
    <h3>Signing in and out</h3>
    <ul>
      <li>Type your username and password and click <b>Sign in</b>. <b>Show</b> reveals the password as you type.</li>
      <li>Sign out with the arrow beside your name at the bottom of the menu.</li>
      <li>After 5 wrong passwords, that username is blocked for 1 minute. After 12 hours without use, the app signs out by itself.</li>
    </ul>
    <h3>Forgot password</h3>
    <ol>
      <li>On the sign-in screen, click <b>Forgot password?</b></li>
      <li>Type the <b>Recovery key</b> you saved at setup.</li>
      <li>Type the username of the account to reset. It can be any account: owner, manager or cashier.</li>
      <li>Choose a new password, type it twice, and click <b>Reset password and sign in</b>.</li>
    </ol>
    <p>If you used the recovery key, the app now shows a <b>new key</b>, because the old one has been used. Save the new key before you continue.</p>
    <h3>Create a new owner account</h3>
    <p>Use this when nobody can sign in as owner, for example when the owner has left or the account is lost.</p>
    <ol>
      <li>Click <b>Create a new owner account</b> on the sign-in screen.</li>
      <li>Prove ownership with the recovery key.</li>
      <li>Enter the new owner's full name, username and password, then click <b>Create owner and sign in</b>.</li>
    </ol>
    <div class="guide-note">A cashier cannot use these screens to take over the business, because both need the recovery key. After 5 wrong tries, recovery is locked for 10 minutes, and every attempt is listed under <b>Settings → Security &amp; recovery</b>.</div>
    <h3>Changing the key (Owner)</h3>
    <p>Open <b>Settings → Security &amp; recovery</b>. You can create a new recovery key (the old one stops working at once). It needs your current password. The same page lists recent recovery activity, including failed attempts.</p>`,
  },
  {
    id: 'staff', title: 'Staff accounts and roles', who: 'Owner',
    html: `<p class="guide-lead">Give every person their own account, so each sale and stock change shows who did it.</p>
    ${table(['What they can do', 'Cashier', 'Manager', 'Owner'], [
      ['Make sales, print and email receipts, add customers', '✓', '✓', '✓'],
      ['Record payments on their own receipts', '✓', '✓', '✓'],
      ['Change prices at the till', 'If allowed', '✓', '✓'],
      ['See all receipts and void receipts', '', '✓', '✓'],
      ['Inventory, cost prices, reports and exports', '', '✓', '✓'],
      ['Staff, settings, email, recovery, backups', '', '', '✓'],
    ])}
    <h3>Adding staff</h3>
    <ol><li>Open <b>Staff</b> and click <b>Add staff</b>.</li><li>Enter their full name and a username, and choose the role.</li><li>Set a password of at least 8 characters and tell them privately.</li></ol>
    <h3>Changes</h3>
    <ul>
      <li><b>Reset a staff password:</b> Staff → Edit → type a new password → Save changes.</li>
      <li><b>Change a role:</b> Staff → Edit → choose the role. They are signed out and must sign in again.</li>
      <li><b>Someone leaves:</b> Staff → Edit → untick <b>Account active</b>. Their sales stay on record.</li>
    </ul>
    <p>Each person changes their own password under <b>Settings → My account</b>.</p>`,
  },
  {
    id: 'sale', title: 'Making a sale',
    html: `<p class="guide-lead">Open <b>New sale</b> from the menu or press <kbd>F2</kbd> anywhere. Items are on the left and the current sale is on the right.</p>
    <figure class="guide-shot"><img src="/guide/new-sale.jpg" alt="The New sale screen with items on the left and the receipt strip on the right"><figcaption>The New sale screen. The sale builds up on the receipt strip on the right.</figcaption></figure>
    <h3>Adding items</h3>
    <ul>
      <li><b>Tap an item</b> to add one. The small number on it shows how many are in the sale.</li>
      <li><b>Scan a barcode.</b> The item is added as soon as the scan finishes (see Barcode scanning).</li>
      <li><b>Search</b> by name or code and press <kbd>Enter</kbd>. If only one item matches, it is added.</li>
      <li>Use the <b>category buttons</b> to show one group, such as Beverages.</li>
    </ul>
    <p>Items running low show their stock in orange. Out-of-stock items are greyed out.</p>
    <h3>Changing the sale</h3>
    <ul>
      <li><b>Quantity:</b> the − and + buttons, or click the number and type, for example 2.5.</li>
      <li><b>Remove:</b> the × beside the line.</li>
      <li><b>Price:</b> click the price on the line (managers and owners, or cashiers if the owner allows it).</li>
      <li><b>Discount:</b> <b>Add discount</b>, then enter an amount or a percentage.</li>
      <li><b>Customer:</b> <b>Add customer</b> to choose or add one. This is needed for credit sales.</li>
      <li><b>Clear sale</b> at the top right starts over.</li>
    </ul>
    <p>The sale is kept if you move to another page. When ready, click <b>Take payment</b> or press <kbd>F9</kbd>.</p>`,
  },
  {
    id: 'barcode', title: 'Barcode scanning',
    html: `<p class="guide-lead">Any USB or Bluetooth barcode scanner that types like a keyboard works. Most do this out of the box, and send Enter after each scan.</p>
    <h3>Selling with a scanner</h3>
    <ol><li>Open <b>New sale</b>. The search box is ready for scanning.</li><li>Scan the product. It is added to the sale straight away.</li><li>Scan again to add another one.</li></ol>
    <h3>Giving products their barcodes</h3>
    <ul>
      <li><b>From Inventory:</b> open the item, click in the <b>Barcode</b> box and scan the product. Save.</li>
      <li><b>From the till (Manager or Owner):</b> scan a product that has no barcode saved yet. The app asks <b>Add it as a new item now?</b> Click it, fill in the name and price (the barcode is already filled in), and save. It is added to the sale at once.</li>
    </ul>
    <div class="guide-note">When adding a new stocked item from the till, enter its <b>opening stock</b>. With zero stock the app will not sell it unless the owner allows selling at zero stock.</div>
    <p>If a cashier scans an unknown code, the app says no item has that code. A manager can then add it.</p>`,
  },
  {
    id: 'payment', title: 'Taking payment',
    html: `<p class="guide-lead">The payment window shows the amount due. The first payment method is already filled in with the full amount.</p>
    <h3>A normal sale</h3>
    <ol><li>Click the method the customer is paying with, for example <b>Bank transfer</b>. The full amount moves to it.</li><li>Optionally type a reference, such as the last digits of the transfer.</li><li>Click <b>Complete sale</b>.</li></ol>
    <h3>Cash and change</h3>
    <ol><li>Choose <b>Cash</b>.</li><li>Click an amount under <b>Cash received</b> (Exact, ₦7,000, ₦10,000…) or type what the customer gave you.</li><li>The app shows <b>Change to give</b>. It also prints on the receipt.</li></ol>
    <h3>Split payment</h3>
    <p>For example, ₦5,000 cash and the rest by transfer: click <b>Cash</b> and type 5000, then click <b>Bank transfer</b>, which fills in what is left. Click <b>Complete sale</b>.</p>
    <h3>Credit and part payment</h3>
    <ul>
      <li>Take less than the total, or remove all payment lines. The app shows <b>Balance owed</b>.</li>
      <li>A sale that is not fully paid needs a named customer.</li>
      <li>Record later payments from the receipt (see Receipts).</li>
    </ul>
    <h3>After the sale</h3>
    <p>Click <b>Print receipt</b> and choose your receipt printer, or type the customer's email and click <b>Send</b>. <b>Start next sale</b> closes the window.</p>`,
  },
  {
    id: 'receipts', title: 'Receipts',
    html: `<p class="guide-lead">The <b>Receipts</b> page lists every sale, newest first. Cashiers see only their own.</p>
    <ul>
      <li><b>Search</b> by receipt number, customer name, phone or email, and filter by payment status, pickup status and dates.</li>
      <li>Click a receipt to open it on the right, where you can <b>Print</b> or <b>Email</b> it again.</li>
    </ul>
    ${table(['Status', 'Meaning'], [['Paid', 'Fully paid.'], ['Part paid', 'Some money received. A balance is owed.'], ['Owing', 'Nothing paid yet.'], ['Void', 'Cancelled. Stock was returned and the sale is left out of reports.']])}
    <h3>Collecting a balance</h3>
    <ol><li>Open the receipt and click <b>Record payment</b>.</li><li>Enter the amount, choose the method and click <b>Save payment</b>.</li></ol>
    <h3>Pickup orders</h3>
    <p>With pickup tracking on (Settings → Selling rules), each receipt has <b>In progress</b>, <b>Ready</b> and <b>Collected</b> buttons. Mark orders Ready when done, and Collected when the customer takes them.</p>
    <h3>Voiding (Manager or Owner)</h3>
    <p>Open the receipt, click <b>Void receipt</b>, type a reason and confirm. Stock goes back and the sale leaves the reports. Receipts are never deleted.</p>`,
  },
  {
    id: 'onlinestore', title: 'Online store', who: 'Owner',
    html: `<p class="guide-lead">Sell the shop's stock on your website. Annies Cosmetics stays the master: online orders come in as receipts, and the website always shows your real stock and prices.</p>
    <ol>
      <li>On the website, open <b>Admin → eStock Sync</b>, link this computer's <b>Install ID</b> (shown in Settings → Online store) and copy the one-time <b>sync key</b>.</li>
      <li>Here, open <b>Settings → Online store</b>, enter the store address and the sync key, tick <b>Sync with the online store</b> and click <b>Save</b>.</li>
      <li>The app syncs one minute after it opens, then every hour, and every 5 minutes while the internet is down. <b>Sync now</b> runs it straight away.</li>
    </ol>
    <p>Each paid online order is recorded as a receipt (cashier and payment method <b>Online store</b>) and takes the items off your stock. If an order asks for more than the shop has left, that line is not recorded; the website refunds it to the customer's wallet.</p>`,
  },
  {
    id: 'itemsales', title: 'Item sales history', who: 'Manager or Owner',
    html: `<p class="guide-lead">See everything one product sold from the day its stock came in until it ran out, with the cost price and the profit.</p>
    <ol>
      <li>Open it from a receipt: <b>Receipts</b> → open a receipt → <b>Sales history of these items</b> → tap the product. Or from <b>Inventory</b>: the chart button on the product's row. Or the side menu → <b>Item sales history</b> and choose the product.</li>
      <li>The page lists each <b>lot of stock</b>: it starts when stock was added (opening stock, a delivery, a purchase) and ends when the stock ran out. A lot still on the shelf shows <b>In stock now</b>.</li>
      <li>Tap a lot. You see the stock added (when, how much, by whom, at what cost), how much was sold, the <b>total sales</b>, the <b>cost price</b> of what was sold and the <b>profit</b> with its margin, then every sale in that lot with its receipt.</li>
      <li>Tap any sale to open its receipt. Use <b>Choose dates</b> for any other period. Print or export the list.</li>
    </ol>
    <p>Example: 12 bottles of a body spray came in on Monday and finished on Friday. Tap that lot to see every bottle sold from Monday to Friday, what it sold for, what it cost and the profit.</p>
    <p class="guide-note">Stock added before the earlier lot ran out stays in the same lot. Voided receipts are left out and returns are taken off. Stock removed as damaged or opened as a tester is shown on its own, not as sales.</p>`,
  },
  {
    id: 'inventory', title: 'Inventory', who: 'Manager or Owner',
    html: `<p class="guide-lead">The <b>Inventory</b> page holds your products, categories and stock history.</p>
    ${table(['Kind', 'Use it for', 'Sold?', 'Stock counted?'], [
      ['For sale', 'Perfumes, oils, sprays, gift sets and other products', 'Yes', 'Yes'],
      ['Service', 'Work you charge for, such as gift wrapping or delivery', 'Yes', 'No'],
      ['Internal use', 'Testers, gift bags and wrapping you use but do not sell', 'No', 'Yes'],
    ])}
    <h3>Adding or editing a product</h3>
    <ol>
      <li>Click <b>Add product</b> (or the pencil beside a product to edit it).</li>
      <li>Choose the kind, then enter the name (pick it from the catalogue list or type your own), the brand, variant and size if any (for example 100ml), the category and the base stock unit.</li>
      <li>If you sell it in bigger units too (pack, dozen, carton, set), add them under <b>Selling units and wholesale prices</b>.</li>
      <li>Optionally scan its <b>barcode</b> into the Barcode box.</li>
      <li>Enter the selling price and the cost price. The app shows your margin.</li>
      <li>For a new stocked product, enter the opening stock and a reorder level, in any of its units (for example 5 cartons).</li>
      <li>Click <b>Save</b>, or <b>Save and add another</b>.</li>
    </ol>
    <h3>Units</h3>
    ${table(['Unit', 'Use'], [
      ['Pieces (piece)', 'Soap, cream, lotion'], ['Bottles', 'Perfume, oil, lotion'], ['Jars', 'Cream, body butter'], ['Tubes', 'Face cream, body cream'],
      ['Millilitres (ml)', 'Oil, liquid perfume'], ['Centilitres (cl)', 'Perfume'], ['Grams (g)', 'Soap, powder, cream'], ['Kilograms (kg)', 'Bulk products'],
      ['Litres (litre)', 'Liquid soap, oils'], ['Packs', 'Soap, beauty products'], ['Cartons', 'Wholesale products'], ['Dozens', 'Small packaged products'],
      ['Sets', 'Perfume gift sets'], ['Sachets', 'Small cream and lotion packs'], ['Pairs', 'Beauty accessories'],
    ])}
    <p><b>Delete</b> removes a product that was never sold. Products that have been sold are archived instead, so old receipts stay correct.</p>
    <h3>Changing stock</h3>
    ${table(['Action', 'When', 'You enter'], [
      ['Receive', 'A delivery arrives', 'Quantity, and optionally the cost per unit (updates your average cost)'],
      ['Remove', 'Broken, expired, opened as a tester, missing', 'Quantity, the reason (damaged, expired, used internally, stolen or missing, correction, other) and details'],
      ['Count', 'After counting the shelf', 'The exact amount counted'],
    ])}
    <p>Click <b>Stock</b> beside the product. The <b>Stock history</b> tab lists every change with who made it.</p>`,
  },
  {
    id: 'packs', title: 'Multiple selling units (packs, dozens, cartons)', who: 'Manager or Owner',
    html: `<p class="guide-lead">One product can be sold in several units. Stock is kept in one base unit, so every sale, in any unit, takes the right amount off the same stock.</p>
    <ol>
      <li>In <b>Inventory</b>, add or edit the product. Set the <b>Base stock unit</b> to the smallest unit you sell or count (piece, bottle, jar, tube) and its selling price.</li>
      <li>Open <b>Selling units and wholesale prices</b>. Tap a <b>Quick add</b> button (pack, half pack, carton, half carton, dozen, half dozen, set) or <b>Add a unit</b> for any other name. Enter <b>how many base units</b> are in it and its selling price. Leave the price empty to use the base price × quantity.</li>
      <li><b>Half pack, half carton and half dozen are worked out for you</b> from the pack, carton or dozen size: a carton of 24 bottles makes a half carton of 12. Type your own number in a half unit to change it.</li>
      <li>Tick <b>Bought in</b> for the unit you normally buy stock in (carton, dozen). Stock is shown in that unit, for example <b>4 cartons, 10 bottles</b>.</li>
      <li>Optionally give each unit its own barcode (a carton barcode adds one carton when scanned) and a wholesale price from a quantity.</li>
    </ol>
    <p>At the till, tapping a product with several units opens a small chooser: set the quantity and tap the unit. On the ticket you can change a line's unit from the list. Prices change with the unit. When a line reaches a unit's wholesale quantity, the wholesale price applies and the line is marked <b>Wholesale</b>.</p>
    <p>Old receipts keep the unit and size they were sold with, even if you change a unit later. Removing a unit hides it for new sales only.</p>`,
  },
  {
    id: 'conversion', title: 'How stock is converted automatically',
    html: `<p class="guide-lead">You never convert by hand. Whatever unit you sell, receive or remove, the app changes it to base units first.</p>
    <ul>
      <li><b>Sales</b>: 2 cartons of 24 take 48 packs off stock. Stock checks also use base units, so you cannot sell 3 cartons when only 2 cartons and 10 packs are left.</li>
      <li><b>Receiving</b> (Stock → Receive, or Receive goods): choose the unit you received, for example 5 cartons; the cost you type is per that unit.</li>
      <li><b>Removing</b>: choose the unit and a reason (damaged, expired, used internally, stolen or missing, correction, other).</li>
      <li><b>Stock history</b> shows the base quantity and what was entered, for example <b>−24 bottles · 1 carton · Damaged</b>.</li>
    </ul>
    <p>Quantities are kept to 6 decimal places, so millilitres and part units stay exact.</p>`,
  },
  {
    id: 'catalogue', title: 'Product catalogue', who: 'Manager or Owner',
    html: `<p class="guide-lead">A list of your own product names to pick from when adding a product, so names are spelt the same every time. It starts empty and grows as you add products.</p>
    <ul>
      <li>When adding an item, start typing in <b>Name</b> and pick from the list. Picking a name does not add any stock; you still set units, prices and stock.</li>
      <li>A name not on the list can be typed in full. Leave <b>Add this name to the product catalogue</b> ticked to keep it for next time.</li>
      <li><b>Inventory → Catalogue</b> lets you correct a spelling, change the category or hide a name you never sell.</li>
      <li>The same item (same name, brand, variant and size) cannot be added twice. If a similar item exists, you are asked whether it is really a different item.</li>
    </ul>`,
  },
  {
    id: 'held', title: 'Holding a sale and protected held receipts',
    html: `<p class="guide-lead">Park a sale to serve someone else, then bring it back later. Once held, nobody can quietly take items off the receipt.</p>
    <ol><li>On the ticket, click <b>Hold this sale</b> and give it a name, such as the customer's name.</li>
    <li>To continue it, click <b>Held sales</b> at the top of New sale and choose it. A yellow bar shows that a held receipt is on screen.</li>
    <li><b>Increasing</b> a quantity or adding items needs no password.</li>
    <li><b>Reducing</b> below the held quantity, removing a held item, switching it to a smaller unit, or deleting the held receipt shows <b>Administrator authorization required</b>. Enter the reason and the Edit Held Password. The approval covers that one change only.</li>
    <li>Use <b>Hold again</b> or <b>Clear</b> to put it back in Held sales; changes are saved as you go.</li></ol>
    <p>The protected amount is counted per item in base units, so changing 1 carton into 24 bottles is allowed, but 20 bottles is not. Stock is only taken when the held sale is completed. Every authorized reduction or deletion is listed in <b>Settings → Security &amp; recovery → Held receipt changes</b>, with the cashier, time, quantities and reason.</p>
    <p>Until the Owner creates the Edit Held Password, sales work normally but <b>Hold this sale</b> is locked.</p>`,
  },
  {
    id: 'heldpassword', title: 'Edit Held Password', who: 'Owner',
    html: `<p class="guide-lead">The password that allows reductions on held receipts. Only the Owner creates it, once.</p>
    <ul>
      <li>The Owner is asked to create it at sign-in. It must be at least 8 characters and different from the Owner's sign-in password. Give it only to people allowed to approve reductions.</li>
      <li>There is no change button. This stops a staff member who learns it from replacing it.</li>
      <li>After 5 wrong attempts it locks for 5 minutes, then longer. Wrong attempts are recorded.</li>
    </ul>
    <h4>If it is forgotten</h4>
    <ol>
      <li>Sign in as the Owner and open <b>Settings → Security &amp; recovery → Forgot the Edit Held Password</b>.</li>
      <li>Send the request code (it starts with HR-) to TechAlpha Hub on WhatsApp (+234 706 615 5981) with the business name.</li>
      <li>Paste the reset code you receive (it starts with HOLD-) and choose a new password. The code works once, only on that computer or phone, and expires after a few days. No internet is needed on your side.</li>
    </ol>`,
  },
  {
    id: 'excelimport', title: 'Importing items from Excel', who: 'Manager or Owner',
    html: `<p class="guide-lead">Add many items at once from a spreadsheet.</p>
    <ol>
      <li><b>Inventory → Excel → Download import template</b>. The file is saved in Downloads and has an Instructions sheet and examples.</li>
      <li>Fill one row per selling unit. Rows with the same <b>Product key</b> belong to one item. Give the base stock unit and, for each bigger unit, its conversion quantity and price. Opening stock and reorder level are in the purchase unit.</li>
      <li><b>Choose an Excel file to import</b>. Every row is checked first and you see a preview: new items, items that already exist, and rows with errors and why.</li>
      <li>Choose what to do with items that already exist (skip, update details, add missing units, or both) and whether to record opening stock for new items, then <b>Import</b>.</li>
    </ol>
    <p>Rows without a selling price are listed in the preview and left out until you fill them in.</p>
    <p>The import is all-or-nothing for the valid rows, so a problem never leaves half an import behind. Rows with errors are left out. Stock already in the app is never overwritten; use Stock or Receive goods for that.</p>`,
  },
  {
    id: 'excelexport', title: 'Exporting items to Excel', who: 'Manager or Owner',
    html: `<p><b>Inventory → Excel → Export products to Excel</b> saves a workbook in Downloads with three sheets: <b>Products</b> (in the same layout as the import template, so it can be edited and imported again), <b>Stock</b> (stock in base units and as cartons, packs and bottles, with values) and <b>Catalogue</b>. <b>Export simple CSV</b> is still available.</p>`,
  },
  {
    id: 'shifts', title: 'Shifts and cash-up',
    html: `<p class="guide-lead">A shift tells you whether the cash in the drawer is right at the end of the day.</p>
    <ol>
      <li><b>Open a shift:</b> New sale → <b>Open shift</b>, or the <b>Shifts &amp; cash-up</b> page. Count the change (float) already in the drawer and enter it.</li>
      <li>Sell as usual. Cash refunds and cash expenses paid during the shift are counted automatically.</li>
      <li><b>Close the shift:</b> Shifts &amp; cash-up → <b>Close shift &amp; count cash</b>. Count all the cash in the drawer and enter it. The app shows <b>Balanced</b>, <b>Short</b> or <b>Over</b>.</li>
      <li>A shift report (Z report) opens. Print it and keep it with the cash.</li>
    </ol>
    ${table(['Expected cash is', ''], [['Opening float', '+'], ['Cash taken in sales and old balances', '+'], ['Cash refunds given', '−'], ['Cash expenses paid', '−']])}
    <p>Managers see every cashier's shifts on the same page, with shortages in red. The owner can make shifts compulsory in <b>Settings → Selling rules &amp; wording → Cashiers must open a shift before selling</b>.</p>`,
  },
  {
    id: 'returns', title: 'Returns and refunds', who: 'Manager or Owner',
    html: `<p class="guide-lead">Take back some or all of the items on a receipt, without cancelling the whole sale.</p>
    <ol>
      <li>Open the receipt in <b>Receipts</b> and click <b>Return items</b>.</li>
      <li>Enter how many of each item came back, choose how the refund is paid, and give a reason.</li>
      <li>Leave <b>Put the goods back in stock</b> ticked if they can be sold again. Untick it for spoilt or damaged goods.</li>
    </ol>
    <p>If the customer still owed money on the receipt, the returned value comes off what they owe first. Only money they had already paid beyond the new total is refunded. The app tells you the exact amount to pay back.</p>
    <p><b>Void</b> is still there for a sale entered by mistake, but once anything on a receipt has been returned, use Return for the rest.</p>`,
  },
  {
    id: 'whatsapp', title: 'WhatsApp receipts and statements',
    html: `<p class="guide-lead">Send a receipt or a statement of account straight to a customer's WhatsApp.</p>
    <ul>
      <li>After a sale, click <b>Send on WhatsApp</b>. On an old receipt, click <b>WhatsApp</b>.</li>
      <li>In <b>Customers</b>, click <b>Statement</b>, choose the dates, then <b>WhatsApp</b> or <b>Print</b>. The statement lists sales, payments, returns and the balance due.</li>
    </ul>
    <p>WhatsApp (or WhatsApp Web) opens with the message ready; you press Send. If the customer has a phone number saved, their chat opens directly. Numbers like 0803 123 4567 are changed to +234 803 123 4567 automatically; change the country code in Settings → Selling rules &amp; wording.</p>`,
  },
  {
    id: 'purchases', title: 'Purchases and suppliers', who: 'Manager or Owner',
    html: `<p class="guide-lead">Record goods received from suppliers. Stock goes up, cost prices stay correct and you can see what you still owe.</p>
    <ol>
      <li>Open <b>Purchases</b> and click <b>Receive goods</b>.</li>
      <li>Type the supplier's name (new suppliers are saved for you) and the invoice or waybill number.</li>
      <li>Add each item with its quantity and cost. Items with cartons can be received by the carton. Items that track expiry ask for a batch number and expiry date.</li>
      <li>Enter how much you paid now. Anything less than the total is recorded as owed to the supplier.</li>
    </ol>
    <p>To pay a supplier later, open the purchase and use <b>Record payment</b>. The <b>Suppliers</b> tab shows what you have bought from each one and what you owe.</p>
    <p class="guide-note">The cost price becomes the average of old and new stock, so profit in reports stays right when buying prices change.</p>`,
  },
  {
    id: 'expenses', title: 'Expenses and net profit', who: 'Manager or Owner',
    html: `<p class="guide-lead">Record what the business spends to see your real profit.</p>
    <ol><li>Open <b>Expenses</b> and click <b>Record expense</b>.</li><li>Enter the date, amount and category (rent, salaries, electricity…), and who it was paid to.</li></ol>
    <p>Reports show <b>Gross profit</b> (sales minus the cost of goods sold) and <b>Net profit</b> (gross profit minus expenses). Cash expenses paid during a shift are taken off the cash expected in the drawer.</p>`,
  },
  {
    id: 'expiry', title: 'Expiry dates and batches', who: 'Manager or Owner',
    html: `<p class="guide-lead">For perfumes, creams, lotions and anything else that expires.</p>
    <ol>
      <li>Edit the item and tick <b>Track expiry dates</b>.</li>
      <li>When stock arrives (Stock → Receive, or Purchases), enter the batch number and expiry date.</li>
      <li>Sales take from the batch that expires first.</li>
    </ol>
    <p>The Overview warns you about batches expiring within 30 days (change the number in Settings → Selling rules &amp; wording). <b>Inventory → Expiry dates</b> lists every batch; expired batches have a <b>Remove from stock</b> button.</p>`,
  },
  {
    id: 'labels', title: 'Printing barcode labels', who: 'Manager or Owner',
    html: `<p class="guide-lead">Print price labels with barcodes for shelves and for items that came without one.</p>
    <ol><li>Inventory → <b>Print labels</b>.</li><li>Enter how many labels you need for each item.</li><li>Choose A4 sheets (24 labels, the common 63.5 × 33.9 mm label paper) or a label printer roll (50 × 30 mm), then print.</li></ol>
    <p>Items without a barcode get a shop code starting with 20, and it is saved to the item, so scanning the label at the till adds that item.</p>`,
  },
  {
    id: 'updates', title: 'Updates', who: 'Owner',
    html: `<p class="guide-lead">You do not need to look for updates. When a new version is out, a window shows it on screen after you sign in.</p>
    <ol><li><b>Windows and Mac:</b> the update downloads in the background. Click <b>Restart and update</b>, and the app reopens on the new version.</li></ol>
    <p>Tap <b>Later</b> to be asked again next time. <b>Settings → Updates → Check now</b> looks straight away. Your data stays in place, and only updates signed by your provider are accepted.</p>`,
  },
  {
    id: 'afresh', title: 'Start afresh (clear test data)', who: 'Owner',
    html: `<p class="guide-lead">Tried the app with the ready-made items or test sales? Clear them and set up your real stock. Only the Owner can do this.</p>
    <ol><li>Open <b>Settings → Start afresh</b>.</li>
    <li>Choose whether to <b>also delete sales and test records</b> (receipts, customers, expenses and shifts). Leave it off to keep your sales history.</li>
    <li>Choose to start with an <b>empty item list</b>, or to <b>load the ready-made items again</b>.</li>
    <li>Enter your password, type <b>RESET</b>, tap <b>Start afresh</b> and confirm.</li></ol>
    <p>All items, categories, stock counts, stock history, expiry batches, deliveries and suppliers are deleted. This device, business details, receipt settings, payment methods, colours, email settings and staff accounts stay the same.</p>
    <p class="guide-note">A safety backup is made first. If you reset by mistake, restore that backup (see Backups and your data).</p>`,
  },
  {
    id: 'customers', title: 'Customers and money owed',
    html: `<ul>
      <li>Add customers on the <b>Customers</b> page or during a sale. Only a name is required.</li>
      <li>Tick <b>Only those who owe</b> to see debtors and the total owed.</li>
      <li>Click <b>Receipts</b> on a customer's row to see every sale to them and record payments.</li>
      <li>Managers and owners can edit or export the list. A customer who owes money cannot be deleted.</li>
    </ul>`,
  },
  {
    id: 'reports', title: 'Overview and reports',
    html: `<figure class="guide-shot"><img src="/guide/overview.jpg" alt="The Overview page"><figcaption>Overview: today's sales, money received, money owed, low stock and the last 7 days.</figcaption></figure>
    <p><b>Overview</b> opens after sign-in. Cashiers see their own figures only.</p>
    <h3>Reports (Manager or Owner)</h3>
    <p>Choose Today, Yesterday, This week, This month, Last month, Last 90 days, or your own dates. You get sales, gross profit and margin, money received, money still owed, sales by day, money received by method, sales by category and by staff, and every item sold with its profit. <b>Export items</b> saves a spreadsheet file to Downloads.</p>
    <h3>Balancing the till at closing</h3>
    <ol><li>Open Reports and choose <b>Today</b>.</li><li>Compare <b>Money received by method</b> with the cash in the drawer, your bank app and the POS terminal.</li></ol>`,
  },
  {
    id: 'settings', title: 'Making it your own', who: 'Owner',
    html: `<ul>
      <li><b>Business profile:</b> name, address, phone, email, currency symbol and logo.</li>
      <li><b>Receipts &amp; tax:</b> receipt title, number prefix, footer, paper size (58 mm, 80 mm or A4) and VAT, with a live preview.</li>
      <li><b>Selling rules &amp; wording:</b> allow cashiers to change prices, allow selling at zero stock, track pickup orders, and rename Item, Items and Customer to your own words.</li>
      <li><b>Colours &amp; theme:</b> seven ready-made colour pairs (Annies purple &amp; gold is the default) or your own two colours, plus light or dark mode. Preview before you save.</li>
      <li><b>Payment methods:</b> rename, reorder, turn off, or add OPay, Moniepoint, PalmPay, Cheque and others.</li>
      <li><b>Security &amp; recovery:</b> recovery key and recent security activity.</li>
    </ul>`,
  },
  {
    id: 'email', title: 'Email setup', who: 'Owner',
    html: `<p class="guide-lead">Receipts are sent from your own email account. Set it up in <b>Settings → Email</b>. It needs internet only when sending.</p>
    <h3>Gmail</h3>
    <ol>
      <li>Turn on <b>2-Step Verification</b> in your Google Account.</li>
      <li>Open <b>myaccount.google.com/apppasswords</b>, create one named <code>Annies</code> and copy the 16 letters.</li>
      <li>In Settings → Email, choose <b>Gmail / Google Workspace</b>, enter your Gmail address and paste the 16 letters as the App password.</li>
      <li>Click <b>Save email settings</b>, then <b>Send test</b> to your own address.</li>
    </ol>
    ${table(['Provider', 'Password to use'], [
      ['Outlook / Microsoft 365', 'Mailbox password. Business accounts may need the admin to allow Authenticated SMTP.'],
      ['Yahoo Mail', 'A Yahoo app password'],
      ['Zoho Mail', 'Password or an application-specific password'],
      ['Your domain email', 'Mailbox password. Ask your web host for the server and port.'],
    ])}`,
  },
  {
    id: 'backup', title: 'Backups and your data', who: 'Owner',
    html: `<p class="guide-lead">All records are in one file on this computer. Annies Cosmetics now copies it <b>automatically once a day</b>.</p>
    <ul>
      <li>Backups go to <b>Documents → Annies Cosmetics Backups</b>. The newest 14 are kept.</li>
      <li>In <b>Settings → Backup</b> you can choose another folder (a flash drive, or a Google Drive or OneDrive folder on this computer so copies leave the machine), change how many to keep, or click <b>Back up now</b>.</li>
      <li>If an automatic backup fails, Settings → Backup says why.</li>
    </ul>
    <h3>Restoring</h3>
    <ol>
      <li>Close the app.</li>
      <li>Open the data folder: on Windows <code>%APPDATA%\\online.techalphahub.anniescosmetics</code>, on Mac <code>~/Library/Application Support/online.techalphahub.anniescosmetics</code>.</li>
      <li>Rename the backup to <code>eatery-manager.sqlite3</code> and use it to replace the file there.</li>
      <li>Open the app.</li>
    </ol>
    <p>A restored backup also brings back the recovery key that was set when it was made.</p>`,
  },
  {
    id: 'shortcuts', title: 'Shortcuts and tips',
    html: `${table(['Key', 'What it does'], [['<kbd>F2</kbd>', 'Open New sale, or jump to its search box'], ['<kbd>Enter</kbd>', 'Add the scanned or typed item'], ['<kbd>F9</kbd>', 'Take payment'], ['<kbd>F4</kbd>', 'Open or close the calculator'], ['<kbd>Esc</kbd>', 'Close a pop-up window']])}
    <ul>
      <li><b>Barcodes:</b> save each perfume's barcode once (or print labels for those without one), then scanning at the till adds it at once.</li>
      <li><b>Sizes and packs:</b> sell the same perfume by the piece or by the carton or dozen, each with its own price, under Inventory → Units.</li>
      <li><b>Testers and samples:</b> record testers you open as a stock decrease with a reason, so the count stays correct.</li>
      <li><b>Regular buyers:</b> sell on credit to named customers and check Customers → Only those who owe each week.</li>
    </ul>`,
  },
  {
    id: 'troubleshooting', title: 'Troubleshooting',
    html: table(['Problem', 'What to do'], [
      ['Forgot my password', 'Click <b>Forgot password?</b> on the sign-in screen, or ask the owner to reset it under Staff.'],
      ['Lost the recovery key', 'While the owner can still sign in, create a new key under Settings → Security &amp; recovery and keep it safe.'],
      ['"Too many failed attempts"', 'Wait 1 minute (sign-in) or 10 minutes (recovery) and try again.'],
      ['"This account has been deactivated"', 'The owner ticks Account active under Staff → Edit.'],
      ['I cannot see Inventory or Reports', 'Your account is a Cashier. Ask the owner.'],
      ['An item is greyed out at the till', 'It is out of stock. Receive stock in Inventory.'],
      ['The scanner types the code but nothing is added', 'No item has that barcode yet. A manager can add it from the till, or in Inventory.'],
      ['"This sale is not fully paid"', 'Add a customer to the sale, or take the full amount.'],
      ['The receipt prints too wide or small', 'Match the paper size in Settings → Receipts &amp; tax to your roll, and choose the same size in the print dialog with margins set to None.'],
      ['Gmail did not accept the sign-in', 'Use an App Password, not your Gmail password.'],
      ['"Could not reach the server" when emailing', 'Check the internet connection and the server and port in Settings → Email.'],
      ['"Open your shift before selling"', 'Click Open shift on New sale and count the float. The owner can switch this rule off.'],
      ['WhatsApp did not open', 'Install WhatsApp Desktop, or sign in to web.whatsapp.com in your browser, and try again.'],
      ['A cashier cannot return items', 'Returns need a Manager or the Owner.'],
    ]),
  },
];
