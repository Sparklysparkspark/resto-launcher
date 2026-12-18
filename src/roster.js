// Roster formatter window: load a roster, check the guessed columns, fix any
// flagged cells, then save the Import .xlsx or the import-ready .csv.
import {
  detectColumns, extractPlayers, textToRows, parseDelimited, sizeLabel, mostCommon,
  normalizeSize, toImportXlsx, toImportCsv,
} from './lib/roster.js';

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const HISTORY_KEY = 'roster-sku-history';
const state = {
  name: 'Roster',
  sheets: [],     // [{ name, rows }]
  sheet: 0,
  rows: [],       // the grid being formatted
  map: null,      // detected / chosen columns
  products: [],   // [{ col, sku, label }]
  players: [],    // after extraction + the rep's edits
};

// ------------------------------------------------------------- loading ----

function showError(msg) {
  $('source-error').textContent = msg;
  $('source-error').hidden = !msg;
}

async function loadPath(path) {
  showError('');
  try {
    const src = await invoke('roster_read', { path });
    state.name = src.name;
    if (src.text != null) {
      const isCsv = /\.(csv|tsv)$/i.test(path);
      const delim = /\.tsv$/i.test(path) ? '\t' : ',';
      state.sheets = [{ name: 'Text', rows: isCsv ? parseDelimited(src.text, delim) : textToRows(src.text) }];
    } else {
      state.sheets = src.sheets;
    }
    // Start on the sheet with the most players found.
    let best = 0, bestCount = -1;
    state.sheets.forEach((s, i) => {
      const n = extractPlayers(s.rows, detectColumns(s.rows)).filter((p) => p.sizes.some((z) => z.size)).length;
      if (n > bestCount) { best = i; bestCount = n; }
    });
    useSheet(best);
  } catch (e) {
    showError(String(e));
  }
}

function loadText(text) {
  showError('');
  if (!text.trim()) return showError('Paste a roster first.');
  state.name = 'Pasted Roster';
  state.sheets = [{ name: 'Text', rows: textToRows(text) }];
  useSheet(0);
}

function useSheet(i) {
  state.sheet = i;
  state.rows = state.sheets[i].rows;
  state.map = detectColumns(state.rows);
  const firstPass = extractPlayers(state.rows, state.map);
  // Products: one per size column, prefilled from a style/SKU column if the roster has one.
  const sku = state.map.product !== null ? mostCommon(firstPass.map((p) => p.product)) : '';
  state.products = state.map.sizes.map((col, n) => ({
    col,
    label: sizeLabel(state.map.headers[col], n),
    sku: n === 0 && looksLikeSku(sku) ? sku : '',
  }));
  if (!state.products.length) state.products = [{ col: null, label: 'Jersey', sku: '' }];
  const mock = state.map.mockup !== null ? mostCommon(firstPass.map((p) => p.mockup)) : '';
  $('mockup').value = mock;
  if (state.map.age === null) $('default-age').value = 'Adult';
  // Match the source: if most names are in capitals already, keep that on.
  const names = firstPass.map((p) => p.name).filter(Boolean);
  $('uppercase').checked = names.length > 0 && names.filter((n) => n === n.toUpperCase()).length / names.length > 0.6;
  showWork();
  renderSetup();
  rebuild();
}

/** "BKB-JER" or "BSB-JER-PO-CRW" yes; "I'll fill this in" no. */
const looksLikeSku = (s) => /^[A-Z0-9]+(-[A-Z0-9.]+)+$/i.test(String(s).trim());

function showWork() {
  $('source').hidden = true;
  $('work').hidden = false;
  $('save-bar').hidden = false;
  $('loaded').hidden = false;
  $('loaded-name').textContent = state.name;
  $('saved').textContent = '';
  const sel = $('sheet');
  sel.hidden = state.sheets.length < 2;
  sel.innerHTML = state.sheets.map((s, i) => `<option value="${i}">${esc(s.name)}</option>`).join('');
  sel.value = String(state.sheet);
}

function startOver() {
  $('source').hidden = false;
  $('work').hidden = true;
  $('save-bar').hidden = true;
  $('loaded').hidden = true;
  $('paste-box').hidden = true;
  $('drop').hidden = false;
  $('paste').value = '';
  showError('');
}

// --------------------------------------------------------------- setup ----

const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

function columnOptions(selected) {
  const opts = ['<option value="">(none)</option>'];
  state.map.headers.forEach((h, i) => opts.push(`<option value="${i}" ${i === selected ? 'selected' : ''}>${esc(h.replace(/\(.*?\)/g, '').replace(/\s+/g, ' ').trim() || h)}</option>`));
  return opts.join('');
}

function skuHistory() {
  try { return JSON.parse(localStorage.getItem(HISTORY_KEY) || '[]'); } catch { return []; }
}

function rememberSkus() {
  const list = skuHistory();
  for (const p of state.products) {
    const s = p.sku.trim().toUpperCase();
    if (!s) continue;
    const at = list.indexOf(s);
    if (at >= 0) list.splice(at, 1);
    list.unshift(s);
  }
  localStorage.setItem(HISTORY_KEY, JSON.stringify(list.slice(0, 40)));
  renderSkuHistory();
}

function renderSkuHistory() {
  $('sku-history').innerHTML = skuHistory().map((s) => `<option value="${esc(s)}">`).join('');
}

function renderSetup() {
  for (const key of ['name', 'number', 'age', 'fit']) $(`map-${key}`).innerHTML = columnOptions(state.map[key]);
  $('products').innerHTML = state.products.map((p, i) => `
    <div class="product" data-i="${i}">
      <div class="head"><span>${esc(p.label)}</span>${state.products.length > 1 ? `<button data-remove="${i}" title="Remove">×</button>` : ''}</div>
      <div class="field"><label>Size column</label><select data-col="${i}">${columnOptions(p.col)}</select></div>
      <div class="field"><label>Product SKU</label><input data-sku="${i}" list="sku-history" placeholder="e.g. BKB-REV1-JER-VNK" value="${esc(p.sku)}" class="${p.sku ? '' : 'missing'}" /></div>
    </div>`).join('');
  renderSkuHistory();
}

$('products').addEventListener('input', (e) => {
  const i = e.target.dataset.sku;
  if (i === undefined) return;
  state.products[i].sku = e.target.value;
  e.target.classList.toggle('missing', !e.target.value.trim());
  renderTableHead();
  updateSummary();
});
$('products').addEventListener('change', (e) => {
  const i = e.target.dataset.col;
  if (i === undefined) return;
  const col = e.target.value === '' ? null : Number(e.target.value);
  state.products[i].col = col;
  if (col !== null) state.products[i].label = sizeLabel(state.map.headers[col], Number(i));
  rebuild();
  renderSetup();
});
$('products').addEventListener('click', (e) => {
  const i = e.target.dataset.remove;
  if (i === undefined) return;
  state.products.splice(Number(i), 1);
  renderSetup();
  rebuild();
});
$('add-product').addEventListener('click', () => {
  const used = new Set(state.products.map((p) => p.col));
  const next = state.map.headers.findIndex((h, i) => !used.has(i) && /size/i.test(h));
  state.products.push({ col: next >= 0 ? next : null, label: next >= 0 ? sizeLabel(state.map.headers[next], state.products.length) : `Item ${state.products.length + 1}`, sku: '' });
  renderSetup();
  rebuild();
});
for (const key of ['name', 'number', 'age', 'fit']) {
  $(`map-${key}`).addEventListener('change', (e) => {
    state.map[key] = e.target.value === '' ? null : Number(e.target.value);
    rebuild();
  });
}
for (const id of ['default-age', 'default-fit', 'uppercase']) $(id).addEventListener('change', rebuild);
$('sheet').addEventListener('change', (e) => useSheet(Number(e.target.value)));

// --------------------------------------------------------------- table ----

function rebuild() {
  const map = { ...state.map, sizes: state.products.map((p) => p.col) };
  state.players = extractPlayers(state.rows, map, {
    defaultAge: $('default-age').value,
    defaultFit: $('default-fit').value,
    uppercase: $('uppercase').checked,
  });
  renderTable();
  $('saved').textContent = '';
}

function renderTableHead() {
  const head = $('table').querySelector('thead');
  if (!head) return;
  head.innerHTML = `<tr><th></th><th>Name</th><th>Number</th><th>Youth/Adult</th><th>Mens/Womens/Unisex</th>${state.products.map((p) => `<th>${esc(p.sku.trim() || p.label)} Size</th>`).join('')}<th></th></tr>`;
}

function renderTable() {
  const t = $('table');
  t.innerHTML = '<thead></thead><tbody></tbody>';
  renderTableHead();
  const sel = (field, value, options, r) =>
    `<select data-r="${r}" data-f="${field}">${options.map((o) => `<option ${o === value ? 'selected' : ''}>${o}</option>`).join('')}</select>`;
  t.querySelector('tbody').innerHTML = state.players.map((p, r) => `
    <tr data-r="${r}">
      <td class="idx">${r + 1}</td>
      <td><div contenteditable="plaintext-only" data-r="${r}" data-f="name">${esc(p.name)}</div></td>
      <td><div contenteditable="plaintext-only" data-r="${r}" data-f="number">${esc(p.number)}</div></td>
      <td>${sel('age', p.age, ['Youth', 'Adult'], r)}</td>
      <td>${sel('fit', p.fit, ['Unisex', 'Mens', 'Womens'], r)}</td>
      ${p.sizes.map((s, i) => `<td class="${s.ok ? '' : 'bad'}"><div contenteditable="plaintext-only" data-r="${r}" data-f="size" data-i="${i}" title="${s.ok ? '' : 'Not a standard size. Fix it or leave it as is.'}">${esc(s.size)}</div></td>`).join('')}
      <td class="issue">${esc(p.issues.join(', '))}</td>
    </tr>`).join('');
  applyFilter();
  updateSummary();
}

function issuesFor(p) {
  const issues = [];
  if (p.sizes.some((s) => !s.ok)) issues.push('Check size');
  if (p.sizes.every((s) => !s.size)) issues.push('No size');
  return issues;
}

$('table').addEventListener('input', (e) => {
  const { r, f, i } = e.target.dataset;
  if (r === undefined) return;
  const p = state.players[r];
  const value = e.target.textContent.trim();
  if (f === 'size') p.sizes[i] = { size: value, ok: !value || normalizeSize(value).ok, raw: value };
  else p[f] = value;
});
$('table').addEventListener('change', (e) => {
  const { r, f } = e.target.dataset;
  if (r === undefined || e.target.tagName !== 'SELECT') return;
  state.players[r][f] = e.target.value;
});
// When a size cell loses focus, tidy it ("yl" -> L + Youth) and refresh its row flags.
$('table').addEventListener('focusout', (e) => {
  const { r, f, i } = e.target.dataset;
  if (r === undefined || f !== 'size') return;
  const p = state.players[r];
  const n = normalizeSize(e.target.textContent);
  if (n.ok) {
    p.sizes[i] = { size: n.size, ok: true, raw: n.size };
    if (n.age) p.age = n.age;
  }
  p.issues = issuesFor(p);
  const row = e.target.closest('tr');
  e.target.textContent = p.sizes[i].size;
  e.target.closest('td').classList.toggle('bad', !p.sizes[i].ok);
  row.querySelector('.issue').textContent = p.issues.join(', ');
  row.querySelector('select[data-f="age"]').value = p.age;
  updateSummary();
});
// Enter moves down a column, like a spreadsheet.
$('table').addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' || !e.target.isContentEditable) return;
  e.preventDefault();
  const { r, f, i } = e.target.dataset;
  const next = $('table').querySelector(`[data-r="${Number(r) + 1}"][data-f="${f}"]${i !== undefined ? `[data-i="${i}"]` : ''}`);
  (next || e.target).focus();
});

function applyFilter() {
  const only = $('only-issues').checked;
  $('table').querySelectorAll('tbody tr').forEach((tr) => {
    const p = state.players[tr.dataset.r];
    tr.classList.toggle('hidden-row', only && !p.issues.length);
  });
}
$('only-issues').addEventListener('change', applyFilter);

function updateSummary() {
  const n = state.players.length;
  const flagged = state.players.filter((p) => p.issues.length).length;
  const missingSku = state.products.filter((p) => !p.sku.trim()).length;
  const parts = [`${n} player${n === 1 ? '' : 's'}`];
  if (flagged) parts.push(`<b>${flagged} to check</b>`);
  if (missingSku) parts.push(`<b>add the product SKU${missingSku > 1 ? 's' : ''}</b>`);
  $('summary').innerHTML = parts.join(' · ');
}

// ---------------------------------------------------------------- save ----

async function save(format) {
  if (!state.players.length) return;
  const products = state.products.map((p) => ({ sku: p.sku.trim(), label: p.label }));
  if (products.some((p) => !p.sku)) {
    $('saved').innerHTML = '<b>Add a product SKU for each size column first.</b>';
    const missing = $('products').querySelector('input.missing');
    if (missing) missing.focus();
    return;
  }
  const mockup = $('mockup').value.trim();
  if (format === 'csv' && !mockup) {
    $('saved').innerHTML = '<b>Add the mockup version first (the .csv needs it).</b>';
    $('mockup').focus();
    return;
  }
  rememberSkus();
  const rows = format === 'xlsx' ? toImportXlsx(state.players, products) : toImportCsv(state.players, products, mockup);
  const base = format === 'xlsx'
    ? `${state.name} - Import`
    : `${state.name} - ${[mockup, ...products.map((p) => p.sku)].filter(Boolean).join(' ')} (import-ready)`;
  try {
    const path = await invoke('roster_save', { format, name: base, rows });
    const file = path.split(/[\\/]/).pop();
    $('saved').innerHTML = `Saved <b>${esc(file)}</b> to Downloads <button class="link" id="reveal-saved">Show file</button>`;
    $('reveal-saved').onclick = () => invoke('reveal_file', { path });
  } catch (e) {
    $('saved').innerHTML = `<b>Couldn't save: ${esc(e)}</b>`;
  }
}
$('save-xlsx').addEventListener('click', () => save('xlsx'));
$('save-csv').addEventListener('click', () => save('csv'));

// ------------------------------------------------------- source events ----

$('choose').addEventListener('click', async () => {
  const path = await window.__TAURI__.dialog.open({
    multiple: false,
    filters: [{ name: 'Rosters', extensions: ['xlsx', 'xls', 'xlsm', 'ods', 'csv', 'tsv', 'txt', 'pdf'] }],
  });
  if (path) loadPath(path);
});
$('paste-toggle').addEventListener('click', () => {
  $('drop').hidden = true;
  $('paste-box').hidden = false;
  $('paste').focus();
});
$('paste-cancel').addEventListener('click', startOver);
$('paste-use').addEventListener('click', () => loadText($('paste').value));
$('start-over').addEventListener('click', startOver);

// Files dropped anywhere on the window (Tauri gives real paths).
const drop = $('drop');
window.__TAURI__.webview.getCurrentWebview().onDragDropEvent((e) => {
  const t = e.payload.type;
  if (t === 'enter' || t === 'over') drop.classList.add('over');
  else drop.classList.remove('over');
  if (t === 'drop' && e.payload.paths?.length) loadPath(e.payload.paths[0]);
});

// Opened from the launcher with a file ("roster" on a selected file).
async function takePending() {
  const path = await invoke('roster_pending');
  if (path) loadPath(path);
}
listen('roster-pending', takePending);
takePending();
