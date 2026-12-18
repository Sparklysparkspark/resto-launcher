// Roster formatter: messy roster in (spreadsheet grid, CSV, pasted text, PDF
// text), import-ready rows out. Pure functions; the window lives in roster.js.

// Platform's roster vocabulary (studio-logic STANDARD_SIZES): YXXS-YXL, XS-6XL. Tall sizes aren't in it,
// so they're kept as typed and flagged for the rep.
export const SIZES = ['XXS', 'XS', 'S', 'M', 'L', 'XL', '2XL', '3XL', '4XL', '5XL', '6XL'];

const WORD_SIZES = {
  XXSMALL: 'XXS', '2XS': 'XXS', XSMALL: 'XS', XSM: 'XS', EXTRASMALL: 'XS', XSML: 'XS',
  SMALL: 'S', SM: 'S', SML: 'S', MEDIUM: 'M', MED: 'M', MD: 'M',
  LARGE: 'L', LG: 'L', LRG: 'L', XLARGE: 'XL', EXTRALARGE: 'XL', XLG: 'XL', XLRG: 'XL',
  XXL: '2XL', '2X': '2XL', XXLARGE: '2XL', '2XLARGE': '2XL', XXXL: '3XL', '3X': '3XL',
  '3XLARGE': '3XL', XXXXL: '4XL', '4X': '4XL', '5X': '5XL', '6X': '6XL', XXXXXL: '5XL',
};

/**
 * "YM" -> { size: 'M', age: 'Youth', ok: true }; "xxl" -> 2XL; "Adult Large" -> L/Adult.
 * Unknown sizes come back as typed with ok: false so the rep can check them.
 */
export function normalizeSize(raw) {
  const original = String(raw ?? '').trim();
  if (!original) return { size: '', age: null, ok: false, empty: true };
  let t = original.toUpperCase().replace(/\(.*?\)/g, ' ').replace(/[.\-_']/g, '').replace(/\s+/g, ' ').trim();
  let age = null;
  const lookup = (s) => {
    const c = s.replace(/\s+/g, '');
    return SIZES.includes(c) ? c : WORD_SIZES[c] || null;
  };
  let size = lookup(t);
  if (!size) {
    let m;
    if ((m = /^(YOUTH|YTH|Y)\s*(.+)$/.exec(t)) && lookup(m[2])) { age = 'Youth'; size = lookup(m[2]); }
    else if ((m = /^(ADULT|ADLT|A)\s*(.+)$/.exec(t)) && lookup(m[2])) { age = 'Adult'; size = lookup(m[2]); }
    else if ((m = /^(.+?)\s*(YOUTH|YTH|Y)$/.exec(t)) && lookup(m[1])) { age = 'Youth'; size = lookup(m[1]); }
    else if ((m = /^(.+?)\s*(ADULT|A)$/.exec(t)) && lookup(m[1])) { age = 'Adult'; size = lookup(m[1]); }
  }
  return size ? { size, age, ok: true } : { size: original, age: null, ok: false };
}

export function normalizeAge(raw) {
  const t = String(raw ?? '').trim().toLowerCase();
  if (!t) return '';
  if (/youth|^y$|yth|kid|child/.test(t)) return 'Youth';
  if (/adult|^a$/.test(t)) return 'Adult';
  return '';
}

export function normalizeFit(raw) {
  const t = String(raw ?? '').trim().toLowerCase();
  if (!t) return '';
  if (/women|ladies|lady|female|girl|^w$|^f$/.test(t)) return 'Womens';
  if (/unisex|^u$/.test(t)) return 'Unisex';
  if (/men|male|boy|^m$/.test(t)) return 'Mens';
  return '';
}

export function normalizeNumber(raw) {
  let t = String(raw ?? '').trim().replace(/^['#]+/, '').replace(/^no\.?\s*/i, '');
  if (/^\d+\.0+$/.test(t)) t = t.replace(/\.0+$/, '');
  return t;
}

// ------------------------------------------------------------ headers ----

const IGNORE = /phone|email|e-mail|address|contact|parent|guardian|team\s*name|project|coach|school|total\s*#/;

/** What a header cell describes, or null. Order matters: "Style #" is a product, not a number. */
export function classifyHeader(raw) {
  const t = String(raw ?? '').toLowerCase().replace(/\s+/g, ' ').trim();
  if (!t || t.length > 80 || IGNORE.test(t)) return null;
  if (/size|sizing/.test(t)) return 'size';
  if (/mock\s*up|version/.test(t)) return 'mockup';
  if (/\b(style|sku|product|item|garment)\b/.test(t)) return 'product';
  if (/\b(m[ae]n'?s|wom[ae]n'?s|unisex|gender|male|female|fit)\b/.test(t)) return 'fit';
  if (/\b(youth|adult|age)\b/.test(t)) return 'age';
  if (/#|\bnumber\b|\bnum\b|\bno\b|\bnbr\b/.test(t)) return 'number';
  if (/name|player|athlete/.test(t)) return 'name';
  return null;
}

/** For picking between several name columns: back of jersey beats full name beats last beats first. */
function nameRank(header) {
  const t = header.toLowerCase();
  if (/back|jersey/.test(t)) return 4;
  if (/first/.test(t)) return 1;
  if (/last|surname/.test(t)) return 2;
  return 3;
}

/** Index of the header row: the first row naming at least two different fields, best score wins. */
export function findHeaderRow(rows) {
  let best = { row: -1, score: 0 };
  for (let r = 0; r < Math.min(rows.length, 40); r++) {
    const kinds = new Set((rows[r] || []).map(classifyHeader).filter(Boolean));
    if (kinds.size < 2) continue;
    const score = kinds.size + (kinds.has('size') ? 2 : 0) + (kinds.has('name') || kinds.has('number') ? 1 : 0);
    if (score > best.score) best = { row: r, score };
  }
  return best.row;
}

/** A readable product label from a size header: "Product Size Shorts" -> "Shorts". */
export function sizeLabel(header, i) {
  const t = String(header || '')
    .replace(/\(.*?\)/g, '')
    .replace(/\b(product|size|sizes|sizing|player|garment)\b/gi, '')
    .replace(/[^\w\s/-]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  return t || (i === 0 ? 'Jersey' : `Item ${i + 1}`);
}

const isNumberish = (v) => /^#?\d{1,3}(\.0+)?$/.test(String(v).trim());

/** Guess columns from cell contents when there's no header row. */
function guessByContent(rows) {
  const width = Math.max(0, ...rows.map((r) => r.length));
  const stats = [];
  for (let c = 0; c < width; c++) {
    const vals = rows.map((r) => String(r[c] ?? '').trim()).filter(Boolean);
    const n = vals.length || 1;
    stats.push({
      c,
      filled: vals.length,
      size: vals.filter((v) => normalizeSize(v).ok).length / n,
      number: vals.filter(isNumberish).length / n,
      name: vals.filter((v) => /[a-z]{2,}/i.test(v) && !normalizeSize(v).ok).length / n,
    });
  }
  const pick = (key, used) => stats.filter((s) => !used.has(s.c) && s[key] >= 0.6 && s.filled > 0).sort((a, b) => b[key] - a[key] || b.filled - a.filled)[0]?.c ?? null;
  const used = new Set();
  const sizes = stats.filter((s) => s.size >= 0.6 && s.filled > 0).map((s) => s.c);
  sizes.forEach((c) => used.add(c));
  const number = pick('number', used);
  if (number !== null) used.add(number);
  const name = pick('name', used);
  return { sizes, number, name };
}

/**
 * Work out which column is which. Returns a mapping the UI can show and change:
 * { headerRow, headers[], name, first, last, number, age, fit, mockup, product, sizes[] }
 * (column indexes, or null).
 */
export function detectColumns(rows) {
  const headerRow = findHeaderRow(rows);
  const map = { headerRow, headers: [], name: null, number: null, age: null, fit: null, mockup: null, product: null, sizes: [] };
  if (headerRow < 0) {
    const g = guessByContent(rows);
    const width = Math.max(0, ...rows.map((r) => r.length));
    map.headers = Array.from({ length: width }, (_, i) => `Column ${String.fromCharCode(65 + (i % 26))}`);
    return { ...map, ...g };
  }
  const headers = rows[headerRow].map((h) => String(h ?? '').replace(/\s+/g, ' ').trim());
  map.headers = headers.map((h, i) => h || `Column ${String.fromCharCode(65 + (i % 26))}`);
  let bestName = -1;
  headers.forEach((h, i) => {
    const kind = classifyHeader(h);
    if (!kind) return;
    if (kind === 'size') map.sizes.push(i);
    else if (kind === 'name') {
      const rank = nameRank(h);
      if (rank > bestName) { bestName = rank; map.name = i; }
    } else if (map[kind] === null) map[kind] = i;
  });
  // A size column whose cells are all empty (e.g. an unused second product) isn't worth importing.
  const data = rows.slice(headerRow + 1);
  map.sizes = map.sizes.filter((c) => data.some((r) => normalizeSize(r[c]).ok));
  if (!map.sizes.length) map.sizes = guessByContent(data).sizes;
  return map;
}

// --------------------------------------------------------------- rows ----

export function mostCommon(values) {
  const counts = new Map();
  for (const v of values) if (v) counts.set(v, (counts.get(v) || 0) + 1);
  return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] || '';
}

/**
 * Players from the data rows. opts: { defaultAge, defaultFit, uppercase }.
 * Each player: { name, number, age, fit, sizes: [{size, ok, raw}], issues: [] }.
 */
export function extractPlayers(rows, map, opts = {}) {
  const { defaultAge = 'Adult', defaultFit = 'Unisex', uppercase = false } = opts;
  const out = [];
  const start = map.headerRow >= 0 ? map.headerRow + 1 : 0;
  for (let r = start; r < rows.length; r++) {
    const row = rows[r] || [];
    const cell = (i) => (i === null || i === undefined ? '' : String(row[i] ?? '').trim());
    let name = cell(map.name);
    const number = normalizeNumber(cell(map.number));
    const rawSizes = map.sizes.map(cell);
    if (!name && !number && rawSizes.every((s) => !s)) continue;
    const sizes = rawSizes.map((raw) => ({ raw, ...normalizeSize(raw) }));
    // Instruction rows under the header ("(Sizing to the Right)"), repeated headers, totals.
    const anyGood = sizes.some((s) => s.ok);
    if (!anyGood && [name, number, ...rawSizes].some((v) => v.startsWith('('))) continue;
    if (classifyHeader(name) === 'name' && rawSizes.every((s) => !s || classifyHeader(s) === 'size')) continue;
    if (/^(total|subtotal|grand total)\b/i.test(name) || /^total/i.test(number)) continue;
    if (!anyGood && !number && !/[a-z]/i.test(name)) continue;

    const sizeAge = sizes.find((s) => s.age)?.age;
    const age = normalizeAge(cell(map.age)) || sizeAge || defaultAge;
    const fit = normalizeFit(cell(map.fit)) || defaultFit;
    if (uppercase) name = name.toUpperCase();
    const issues = [];
    if (sizes.some((s) => !s.ok && !s.empty)) issues.push('Check size');
    if (sizes.every((s) => s.empty)) issues.push('No size');
    out.push({
      name,
      number,
      age,
      fit,
      sizes: sizes.map((s) => ({ size: s.size, ok: s.ok || s.empty, raw: s.raw })),
      product: cell(map.product),
      mockup: cell(map.mockup),
      issues,
    });
  }
  return out;
}

// --------------------------------------------------------------- text ----

/** RFC 4180-ish CSV/TSV parser (quotes, doubled quotes, newlines inside quotes). */
export function parseDelimited(text, delim = ',') {
  const rows = [];
  let row = [];
  let cell = '';
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; }
      else if (c === '"') quoted = false;
      else cell += c;
    } else if (c === '"' && cell === '') quoted = true;
    else if (c === delim) { row.push(cell.trim()); cell = ''; }
    else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i++;
      row.push(cell.trim());
      rows.push(row);
      row = [];
      cell = '';
    } else cell += c;
  }
  if (cell !== '' || row.length) { row.push(cell.trim()); rows.push(row); }
  return rows.filter((r) => r.some((c) => c !== ''));
}

/** One roster line like "14 Phillips XL" or "Oliver Bartoo YM" -> [name, number, size], or null. */
export function parseLooseLine(line) {
  const tokens = line.trim().split(/\s+/).filter(Boolean);
  if (tokens.length < 1) return null;
  let size = '';
  // "Laura Kangas —": a player with no size yet. Keep them so the rep sees it.
  if (tokens.length > 1 && /^([—–-]+|n\/?a|tbd)$/i.test(tokens.at(-1))) {
    tokens.pop();
    const name = tokens.join(' ').trim();
    return /[a-z]/i.test(name) ? [name, '', ''] : null;
  }
  // Two-word sizes first ("Youth M", "Adult XL"), then one word at the end, then at the start.
  if (tokens.length >= 2 && normalizeSize(tokens.slice(-2).join(' ')).ok && /^(youth|yth|adult|y|a)$/i.test(tokens.at(-2))) {
    size = tokens.splice(-2).join(' ');
  } else if (normalizeSize(tokens.at(-1)).ok && tokens.length > 1) size = tokens.pop();
  else if (normalizeSize(tokens[0]).ok && tokens.length > 1) size = tokens.shift();
  // An unrecognised short code at the end ("ST", "2T") is still a size: keep the
  // player and let the rep check it rather than silently dropping the line.
  else if (tokens.length > 1 && /^[A-Z0-9]{1,4}$/.test(tokens.at(-1)) && !isNumberish(tokens.at(-1)) && tokens.slice(0, -1).some((t) => /[a-z]/i.test(t))) size = tokens.pop();
  let number = '';
  const numAt = [0, tokens.length - 1].find((i) => tokens[i] !== undefined && isNumberish(tokens[i]));
  if (numAt !== undefined) number = tokens.splice(numAt, 1)[0];
  const name = tokens.join(' ').replace(/^[-–:,]+|[-–:,]+$/g, '').trim();
  if (!size && !number) return null;
  return [name, normalizeNumber(number), size];
}

/** Pasted text or PDF text -> grid. Tabs and commas become columns; free text is read line by line. */
export function textToRows(text) {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  if (!lines.length) return [];
  const share = (re) => lines.filter((l) => re.test(l)).length / lines.length;
  if (share(/\t/) >= 0.5) return parseDelimited(text, '\t');
  if (share(/,/) >= 0.6) {
    const grid = parseDelimited(text, ',');
    const widths = grid.map((r) => r.length);
    if (mostCommon(widths.map(String)) !== '1') return grid;
  }
  const rows = [['Name', 'Number', 'Size']];
  for (const l of lines) {
    const parsed = parseLooseLine(l);
    if (parsed) rows.push(parsed);
  }
  return rows;
}

// ------------------------------------------------------------- output ----

/** One row per player, one size column per product (the "Roster - Import.xlsx" layout). */
export function toImportXlsx(players, products) {
  const header = ['Player Name', 'Player Number', 'Age Group', ...products.map((p, i) => `${(p.sku || p.label || `Item ${i + 1}`).trim()} Size`)];
  return [header, ...players.map((p) => [p.name, p.number, p.age, ...products.map((_, i) => p.sizes[i]?.size || '')])];
}

/** One row per item (the "(import-ready).csv" layout). */
export function toImportCsv(players, products, mockup) {
  const rows = [['Name', 'Number', 'Size', 'Youth/Adult', 'Mens/Womens/Unisex', 'Product', 'Mockup']];
  for (const p of players) {
    products.forEach((prod, i) => {
      const size = p.sizes[i]?.size;
      if (size) rows.push([p.name, p.number, size, p.age, p.fit, (prod.sku || prod.label || '').trim(), (mockup || p.mockup || '').trim()]);
    });
  }
  return rows;
}
