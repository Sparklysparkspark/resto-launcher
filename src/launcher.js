import { evaluate, formatResult, plainResult } from './lib/calc.js';
import { parseCal, monthGrid, addMonths, MONTH_NAMES } from './lib/calendar.js';
import { matchSearch, buildUrl } from './lib/search.js';
import { parseTurn, turnaround } from './lib/turn.js';

const { invoke, convertFileSrc } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const isMac = navigator.userAgent.includes('Mac');
const MOD = isMac ? '⌘' : 'Ctrl+';
const modKey = (e) => (isMac ? e.metaKey : e.ctrlKey);
const REVEAL_LABEL = isMac ? 'Show in Finder' : 'Show in Explorer';
const ALT_LABEL = `${MOD}Enter`;

const $ = (id) => document.getElementById(id);
const input = $('q');
const list = $('results');
const body = $('body');
const previewEl = $('preview');
const calEl = $('cal');
const footer = $('footer');
const chip = $('chip');

const WIDTH = 700;
const WIDE = 1080;
const ROW_H = 52;
const MAX_ROWS = 8;

let settings = { searches: [], snippets: [], fallback_search: 'g' };
let items = [];
let sel = 0;
let mode = null; // null | 'clipboard' | 'snippets'
let previewOpen = false;
let cal = null; // { base: {year, month}, offset }
let seq = 0;
let lastSize = '';
let toast = '';
let bigPreview = false; // Quick Look (macOS) / preview window (Windows) is open

// ------------------------------------------------------------- icons ----

const SVG = {
  search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.7 3.8 5.7 3.8 9s-1.3 6.3-3.8 9c-2.5-2.7-3.8-5.7-3.8-9S9.5 5.7 12 3z"/>',
  calc: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M8 7h8M8 12h.01M12 12h.01M16 12h.01M8 16h.01M12 16h.01M16 16h.01"/>',
  clip: '<rect x="6" y="4" width="12" height="17" rx="2"/><path d="M9 4V3h6v1M9 10h6M9 14h6"/>',
  snip: '<path d="M4 7h10M4 12h16M4 17h7"/><path d="m16 15 2 2 3-4"/>',
  cal: '<rect x="3.5" y="5" width="17" height="15" rx="2"/><path d="M3.5 10h17M8 3v4M16 3v4"/>',
  table: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M3 14h18M9 4v16"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.9 4.9 7 7M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1 7 17M17 7l2.1-2.1"/>',
  refresh: '<path d="M20 11a8 8 0 0 0-14.9-3M4 5v3h3M4 13a8 8 0 0 0 14.9 3M20 19v-3h-3"/>',
  power: '<path d="M12 3v8M6.3 7a8 8 0 1 0 11.4 0"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  file: '<path d="M6 2.5h8l4.5 4.5v14.5H6z"/><path d="M14 2.5V7h4.5"/>',
  folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z"/>',
  app: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M9 12h6M12 9v6"/>',
};
const svg = (name) => `<svg viewBox="0 0 24 24">${SVG[name]}</svg>`;
const glyph = (name) => `<div class="icon glyph">${svg(name)}</div>`;

const EXT_COLORS = {
  pdf: '#d9453b', doc: '#2f6fd6', docx: '#2f6fd6', xls: '#1f8a4c', xlsx: '#1f8a4c', csv: '#1f8a4c',
  ppt: '#d4682a', pptx: '#d4682a', ai: '#d97a00', psd: '#2a7fd4', eps: '#d97a00', svg: '#c2458f',
  png: '#7b5cd6', jpg: '#7b5cd6', jpeg: '#7b5cd6', gif: '#7b5cd6', webp: '#7b5cd6', heic: '#7b5cd6',
  zip: '#7a7f88', mp4: '#c23b6a', mov: '#c23b6a', txt: '#5b5f68',
};
const extOf = (name) => {
  const m = /\.([a-z0-9]{1,6})$/i.exec(name);
  return m ? m[1].toLowerCase() : '';
};
function fileIcon(hit) {
  if (hit.kind === 'folder') return `<div class="icon folder">${svg('folder')}</div>`;
  if (hit.kind === 'app') return `<div class="icon app">${svg('app')}</div>`;
  const ext = extOf(hit.name);
  const badge = ext ? `<span class="ext" style="--badge:${EXT_COLORS[ext] || '#5b5f68'}">${esc(ext.toUpperCase())}</span>` : '';
  return `<div class="icon file">${svg('file')}${badge}</div>`;
}

// ----------------------------------------------------------- helpers ----

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
}

function prettyPath(p) {
  return p.replace(/^\/Users\/[^/]+/, '~').replace(/^[A-Za-z]:\\Users\\[^\\]+/, '~');
}

function ago(ts) {
  const s = Math.round((Date.now() - ts) / 1000);
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} hr ago`;
  const d = Math.floor(s / 86400);
  return d === 1 ? 'yesterday' : `${d} days ago`;
}

function fmtSize(n) {
  if (n < 1024) return `${n} B`;
  const u = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
}

function longDate(y, m, d) {
  return `${MONTH_NAMES[m]} ${d}, ${y}`;
}

const hide = () => invoke('hide_launcher');

function flash(msg) {
  toast = msg;
  renderFooter();
  setTimeout(() => { if (toast === msg) { toast = ''; renderFooter(); } }, 1800);
}

async function run(fn) {
  try {
    await fn();
  } catch (err) {
    flash(String(err));
  }
}

// ------------------------------------------------------------- items ----

const COMMANDS = [
  { kw: 'clip', title: 'Clipboard History', sub: 'Browse and paste things you copied', icon: 'clip', go: () => enterMode('clipboard') },
  { kw: 'snip', title: 'Snippets', sub: 'Search and paste your snippets', icon: 'snip', go: () => enterMode('snippets') },
  { kw: 'cal', title: 'Calendar', sub: 'This month. Try "cal next" or "cal march"', icon: 'cal', go: () => setQuery('cal') },
  { kw: 'turn', title: 'Turnaround Times', sub: 'Copy our turnaround times with dates. Try "turn 3" (ordered in 3 weeks)', icon: 'cal', go: () => setQuery('turn') },
  { kw: 'roster', title: 'Roster Formatter', sub: 'Turn any roster into a Studio import file. "roster <file>" opens one', icon: 'table', go: () => invoke('open_roster', { path: null }) },
  { kw: 'settings', title: 'Settings', sub: 'Snippets, web searches, hotkeys, folders', icon: 'gear', go: () => invoke('open_settings', { pending: null }) },
  { kw: 'reindex', title: 'Rebuild File Index', sub: 'Rescan your folders for new files', icon: 'refresh', go: async () => { await invoke('reindex_files'); hide(); } },
  { kw: 'quit', title: 'Quit Resto Launcher', sub: 'Stops snippets and clipboard history until reopened', icon: 'power', go: () => invoke('quit_app') },
];

function commandItem(c) {
  return { icon: glyph(c.icon), title: c.title, sub: c.sub, tab: c.kw, run: c.go };
}

function fileItem(hit, revealByDefault) {
  return {
    icon: fileIcon(hit),
    title: hit.name,
    sub: prettyPath(hit.path),
    path: hit.path,
    kind: hit.kind,
    run: () => invoke(revealByDefault ? 'reveal_path' : 'open_path', { path: hit.path }),
    alt: () => invoke('reveal_path', { path: hit.path }),
  };
}

function clipItem(c) {
  const isImg = c.kind === 'image';
  const text = c.text || '';
  const first = text.trim().split('\n')[0].slice(0, 160);
  return {
    icon: isImg ? `<div class="icon thumb" style="background-image:url('${convertFileSrc(c.image)}')"></div>` : glyph('clip'),
    title: isImg ? `Image ${c.width}×${c.height}` : first,
    sub: isImg ? ago(c.ts) : `${ago(c.ts)} · ${text.length.toLocaleString()} characters${text.includes('\n') ? ` · ${text.split('\n').length} lines` : ''}`,
    clip: c,
    run: async () => { await invoke('clip_paste', { id: c.id, paste: true }); },
    alt: async () => { await invoke('clip_paste', { id: c.id, paste: false }); },
    preview: (el) => {
      el.innerHTML = isImg
        ? `<div class="media"><img src="${convertFileSrc(c.image)}" alt=""></div><div class="meta"><div>${c.width}×${c.height} · copied ${ago(c.ts)}</div></div>`
        : `<div class="media"><pre>${esc(text)}</pre></div><div class="meta"><div>Copied ${ago(c.ts)}</div></div>`;
    },
  };
}

function snippetItem(s) {
  const first = s.text.split('\n')[0];
  return {
    icon: glyph('snip'),
    title: s.name || s.keyword || 'Untitled snippet',
    sub: [s.keyword, first].filter(Boolean).join('  ·  '),
    snip: s,
    run: async () => { await invoke('snippet_paste', { id: s.id }); },
    preview: (el) => {
      const html = esc(s.text).replace(/\{(longdate|datetime|date|time|clipboard|cursor|firstname|fullname|email|snippet:[^}]+)\}/g, '<span class="ph">{$1}</span>');
      el.innerHTML = `<div class="media"><pre>${html}</pre></div><div class="meta"><div class="name">${esc(s.name || 'Snippet')}</div><div>Keyword: ${esc(s.keyword || '(none)')}</div>${s.attachments?.length ? `<div>Attaches: ${esc(s.attachments.map((p) => p.split(/[\\/]/).pop()).join(', '))}</div>` : ''}</div>`;
    },
  };
}

// ----------------------------------------------------------- queries ----

async function refresh() {
  const q = input.value;
  const my = ++seq;
  sel = 0;

  if (mode === 'clipboard') {
    const clips = await invoke('clip_list', { filter: q });
    if (my !== seq) return;
    items = clips.map(clipItem);
    if (!items.length) items = [{ icon: glyph('clip'), title: q ? 'No matches' : 'Nothing copied yet', sub: 'Things you copy will show up here', run: () => {} }];
    return render();
  }

  if (mode === 'snippets') {
    const f = q.trim().toLowerCase();
    const matches = settings.snippets.filter((s) => !f || [s.name, s.keyword, s.text].some((v) => v.toLowerCase().includes(f)));
    items = [
      ...matches.map(snippetItem),
      { icon: glyph('plus'), title: 'New snippet…', sub: 'Create one in Settings', run: () => invoke('open_settings', { pending: { tab: 'snippets', create: { name: q.trim() } } }) },
    ];
    return render();
  }

  const c = parseCal(q);
  if (c) {
    cal = { base: c, offset: cal?.base?.year === c.year && cal?.base?.month === c.month ? cal.offset : 0 };
    items = [];
    return render();
  }
  cal = null;

  const turn = parseTurn(q);
  if (turn) {
    const t = turnaround(new Date(), turn.days, turn.label);
    const copy = (text) => async () => { await invoke('copy_text', { text }); };
    items = [
      { icon: glyph('cal'), title: 'Copy turnaround times', sub: `${t.compact}  (${t.placed})`, run: copy(t.block), alt: copy(t.block) },
      ...t.tiers.map((x) => ({
        icon: glyph('cal'),
        title: `${x.name}: ${x.weeks}  →  ${x.date}`,
        sub: `${x.longDate}  ·  ${x.note || 'no surcharge'}  ·  ${t.placed}  ·  ${ALT_LABEL} copies just ${x.date}`,
        run: copy(x.line),
        alt: copy(x.date),
      })),
    ];
    return render();
  }

  // "roster <file>": pick a roster file to format.
  const rq = /^roster\s+(.+)$/i.exec(q.trim());
  if (rq) {
    const hits = (await invoke('search_files', { query: rq[1], limit: 40 })).filter((h) => /\.(xlsx|xls|xlsm|ods|csv|tsv|txt|pdf)$/i.test(h.name));
    if (my !== seq) return;
    items = hits.slice(0, 20).map((h) => ({ ...fileItem(h, false), sub: `Format this roster  ·  ${prettyPath(h.path)}`, run: () => invoke('open_roster', { path: h.path }) }));
    if (!items.length) items = [{ icon: glyph('table'), title: 'No roster files match', sub: 'Open the Roster Formatter to drop in a file or paste text', run: () => invoke('open_roster', { path: null }) }];
    return render();
  }

  if (!q.trim()) {
    items = [];
    return render();
  }

  const out = [];
  const value = evaluate(q);
  if (value !== null) {
    out.push({
      icon: glyph('calc'),
      title: formatResult(value),
      titleClass: 'calc-title',
      sub: `${q.trim()}  ·  Enter copies the result`,
      run: async () => { await invoke('copy_text', { text: plainResult(value) }); },
    });
  }

  const ws = matchSearch(q, settings.searches);
  if (ws) {
    if (ws.direct) {
      out.push({ icon: glyph('globe'), title: `Open ${ws.search.name}`, sub: ws.url, run: () => invoke('open_url', { url: ws.url }) });
    } else if (ws.query) {
      out.push({ icon: glyph('globe'), title: `Search ${ws.search.name} for “${ws.query}”`, sub: ws.url, run: () => invoke('open_url', { url: ws.url }) });
    } else {
      // Keyword alone: Enter opens the site with a blank search; keep typing to search.
      out.push({ icon: glyph('globe'), title: `Open ${ws.search.name}`, sub: `Enter opens it, or type what to search for after “${ws.search.keyword} ”`, tab: `${ws.search.keyword} `, run: () => invoke('open_url', { url: ws.url }) });
    }
  } else if (!/\s/.test(q.trim())) {
    const lq = q.trim().toLowerCase();
    for (const s of settings.searches.filter((s) => s.enabled && s.keyword.toLowerCase().startsWith(lq) && s.keyword.toLowerCase() !== lq).slice(0, 3)) {
      const direct = !s.url.includes('{query}');
      out.push(direct
        ? { icon: glyph('globe'), title: `Open ${s.name}`, sub: `Keyword “${s.keyword}”`, tab: s.keyword, run: () => invoke('open_url', { url: s.url }) }
        : { icon: glyph('globe'), title: s.name, sub: `Keyword “${s.keyword}”: Tab to search, Enter to open`, tab: `${s.keyword} `, run: () => invoke('open_url', { url: buildUrl(s.url, '') }) });
    }
    if (lq.length >= 2) for (const cmd of COMMANDS.filter((c) => c.kw.startsWith(lq))) out.push(commandItem(cmd));
  }

  // Files: always searched, or explicitly with "open x" / "find x" (find reveals in folder) / a leading space.
  let fq = q;
  let reveal = false;
  let explicit = false;
  const pre = /^(open|find)\s+(.*)$/i.exec(q.trim());
  if (pre) { fq = pre[2]; reveal = pre[1].toLowerCase() === 'find'; explicit = true; }
  else if (q.startsWith(' ')) { fq = q.trim(); explicit = true; }

  const fallback = settings.searches.find((s) => s.enabled && s.keyword === settings.fallback_search);
  const tail = [];
  if (!ws && fallback && q.trim()) {
    const url = buildUrl(fallback.url, q.trim());
    tail.push({ icon: glyph('search'), title: `Search ${fallback.name} for “${q.trim()}”`, sub: url, run: () => invoke('open_url', { url }) });
  }

  items = out;
  render();

  if (!(ws && (ws.url || ws.direct)) && fq.trim().length >= (explicit ? 1 : 2)) {
    const hits = await invoke('search_files', { query: fq, limit: 24 });
    if (my !== seq) return;
    items = [...out, ...hits.map((h) => fileItem(h, reveal)), ...tail];
  } else {
    items = [...out, ...tail];
  }
  render();
}

function setQuery(text) {
  input.value = text;
  input.setSelectionRange(text.length, text.length);
  refresh();
}

function enterMode(m) {
  mode = m;
  previewOpen = true;
  input.value = '';
  chip.textContent = m === 'clipboard' ? 'Clipboard' : 'Snippets';
  chip.hidden = false;
  refresh();
}

function exitMode() {
  mode = null;
  previewOpen = false;
  chip.hidden = true;
  refresh();
}

// ------------------------------------------------------------ render ----

function render() {
  if (cal) return renderCal();
  calEl.hidden = true;
  if (sel >= items.length) sel = Math.max(0, items.length - 1);

  list.innerHTML = items
    .map((it, i) => `<li class="row${i === sel ? ' sel' : ''}${it.path ? ' draggable' : ''}" data-i="${i}">
      ${it.icon}
      <div class="txt"><div class="title ${it.titleClass || ''}">${esc(it.title)}</div><div class="sub">${esc(it.sub)}</div></div>
      ${it.path ? `<button class="reveal" data-reveal="${i}" title="${MOD}Enter">${REVEAL_LABEL}</button>` : ''}
      <kbd>${i < 9 ? MOD + (i + 1) : ''}</kbd></li>`)
    .join('');
  body.classList.toggle('empty', items.length === 0);

  const showPreview = previewOpen && items[sel]?.preview;
  previewEl.hidden = !showPreview;
  if (showPreview) schedulePreview();
  renderFooter();

  const rows = Math.min(items.length, MAX_ROWS);
  let height = 72 + (rows ? rows * ROW_H + 13 + 31 : 0);
  let width = WIDTH;
  if (showPreview) { width = WIDE; height = Math.max(height, 72 + 460); }
  resize(width, height);
  list.querySelector('.sel')?.scrollIntoView({ block: 'nearest' });
  syncBigPreview();
}

function select(i) {
  if (!items.length) return;
  sel = (i + items.length) % items.length;
  list.querySelectorAll('.row').forEach((r, idx) => r.classList.toggle('sel', idx === sel));
  list.querySelector('.sel')?.scrollIntoView({ block: 'nearest' });
  const showPreview = previewOpen && items[sel]?.preview;
  if (!!showPreview === previewEl.hidden) render();
  else if (showPreview) schedulePreview();
  renderFooter();
  syncBigPreview();
}

function syncBigPreview() {
  if (!bigPreview) return;
  const it = items[sel];
  if (it?.path) invoke('preview_update', { target: previewTarget(it) }).then((open) => (bigPreview = open));
  else { bigPreview = false; invoke('preview_close'); }
}

function resize(width, height) {
  const key = `${width}x${height}`;
  if (key === lastSize) return;
  lastSize = key;
  invoke('resize_launcher', { width, height });
}

function renderFooter() {
  const it = items[sel];
  let hints = [];
  if (cal) hints = ['<b>← →</b> change month', '<b>click a day</b> to copy the date'];
  else if (mode === 'clipboard') hints = ['<b>↵</b> paste', `<b>${MOD}↵</b> copy only`, `<b>${MOD}S</b> save as snippet`, `<b>${MOD}⌫</b> delete`];
  else if (mode === 'snippets') hints = ['<b>↵</b> paste', `<b>${MOD}E</b> edit`, '<b>⌫</b> on empty to go back'];
  else if (it?.path) hints = ['<b>↵</b> open', `<b>${MOD}↵</b> ${REVEAL_LABEL.toLowerCase()}`, `<b>⇧</b> ${isMac ? 'Quick Look' : 'preview'}`, '<b>drag</b> to another app'];
  else if (it?.tab) hints = ['<b>↵</b> select', '<b>Tab</b> autocomplete'];
  else if (it) hints = ['<b>↵</b> select'];
  footer.hidden = !items.length && !cal;
  footer.innerHTML = hints.map((h) => `<span>${h}</span>`).join('') + (toast ? `<span class="toast">${esc(toast)}</span>` : '');
}

function renderCal() {
  body.classList.add('empty');
  previewEl.hidden = true;
  calEl.hidden = false;
  const { year, month } = addMonths(cal.base, cal.offset);
  const now = new Date();
  const weeks = monthGrid(year, month);
  const dows = ['Su', 'Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa'].map((d) => `<div class="dow">${d}</div>`).join('');
  const days = weeks.flat().map((d) => {
    if (!d) return '<div></div>';
    const today = d === now.getDate() && month === now.getMonth() && year === now.getFullYear();
    return `<div class="day${today ? ' today' : ''}" data-day="${d}">${d}</div>`;
  }).join('');
  calEl.innerHTML = `<div class="cal-card"><div class="cal-title">${MONTH_NAMES[month]} ${year}</div><div class="cal-grid">${dows}${days}</div></div>`;
  calEl.querySelectorAll('.day').forEach((el) => {
    el.addEventListener('click', () => {
      const text = longDate(year, month, Number(el.dataset.day));
      run(async () => { await invoke('copy_text', { text, hide: false }); flash(`Copied “${text}”`); });
    });
  });
  renderFooter();
  // Title + header + up to 6 week rows, then the footer.
  resize(WIDTH, 72 + 64 + (weeks.length + 1) * 31 + 40 + 31);
}

// ----------------------------------------------------------- preview ----

let previewTimer = null;
let previewFor = null;
function schedulePreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(() => {
    const it = items[sel];
    if (!it?.preview || previewFor === it) return;
    previewFor = it;
    it.preview(previewEl);
  }, 60);
}

const previewTarget = (it) => ({ path: it.path, name: it.title, kind: it.kind || 'file' });

function togglePreview() {
  const it = items[sel];
  if (bigPreview) {
    bigPreview = false;
    invoke('preview_close');
    return;
  }
  if (it?.path) {
    invoke('preview_toggle', { target: previewTarget(it) }).then((open) => (bigPreview = open));
    return;
  }
  if (!it?.preview && !previewOpen) return;
  previewOpen = !previewOpen;
  previewFor = null;
  render();
}

// ---------------------------------------------------------- keyboard ----

let shiftAlone = false;

document.addEventListener('keydown', (e) => {
  // Shift pressed and released on its own toggles the preview (typing capitals doesn't).
  if (e.key === 'Shift') { shiftAlone = !e.repeat && !e.ctrlKey && !e.metaKey && !e.altKey; return; }
  shiftAlone = false;
  const it = items[sel];

  if (cal && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    e.preventDefault();
    cal.offset += e.key === 'ArrowLeft' ? -1 : 1;
    return renderCal();
  }
  if (cal && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
    e.preventDefault();
    cal.offset += e.key === 'ArrowUp' ? -12 : 12;
    return renderCal();
  }

  switch (e.key) {
    case 'ArrowDown':
      e.preventDefault();
      return select(sel + 1);
    case 'ArrowUp':
      e.preventDefault();
      return select(sel - 1);
    case 'Enter':
      e.preventDefault();
      if (cal) return hide();
      if (!it) return;
      return run(() => (modKey(e) && it.alt ? it.alt() : it.run()));
    case 'Tab':
      e.preventDefault();
      if (it?.tab) setQuery(it.tab);
      return;
    case 'Escape':
      // Closes Quick Look if it's open, otherwise the launcher. Rust decides
      // (the keyboard listener catches Escape too, even if this page lacks focus).
      e.preventDefault();
      bigPreview = false;
      invoke('launcher_escape');
      return;
    case 'Backspace':
      if (mode && input.value === '' && !modKey(e)) { e.preventDefault(); return exitMode(); }
      break;
  }

  if (!modKey(e)) return;
  const k = e.key.toLowerCase();
  if (/^[1-9]$/.test(k)) {
    e.preventDefault();
    const target = items[Number(k) - 1];
    if (target) run(() => target.run());
  } else if (k === 'y') {
    e.preventDefault();
    togglePreview();
  } else if (k === ',') {
    e.preventDefault();
    invoke('open_settings', { pending: null });
  } else if (mode === 'clipboard' && k === 's' && it?.clip?.text) {
    e.preventDefault();
    invoke('open_settings', { pending: { tab: 'snippets', create: { text: it.clip.text } } });
  } else if (mode === 'clipboard' && (k === 'backspace' || k === 'delete') && it?.clip) {
    e.preventDefault();
    invoke('clip_delete', { id: it.clip.id }).then(() => { const keep = sel; refresh().then(() => select(Math.min(keep, items.length - 1))); });
  } else if (mode === 'snippets' && k === 'e' && it?.snip) {
    e.preventDefault();
    invoke('open_settings', { pending: { tab: 'snippets', edit: it.snip.id } });
  }
});

document.addEventListener('keyup', (e) => {
  if (e.key === 'Shift' && shiftAlone) togglePreview();
  shiftAlone = false;
});

input.addEventListener('input', () => {
  if (!mode) {
    const m = /^(clip|clipboard|snip|snippets) $/i.exec(input.value);
    if (m) return enterMode(m[1].toLowerCase().startsWith('clip') ? 'clipboard' : 'snippets');
  }
  previewFor = null;
  refresh();
});

// Keep typing focus in the box even after clicking a row.
document.addEventListener('mousedown', (e) => {
  if (e.target !== input && !e.target.closest('.preview')) setTimeout(() => input.focus(), 0);
});

// ------------------------------------------------ click & drag rows ----

let press = null;
list.addEventListener('mousedown', (e) => {
  const reveal = e.target.closest('.reveal');
  if (reveal) {
    e.preventDefault();
    e.stopPropagation();
    const it = items[Number(reveal.dataset.reveal)];
    if (it) run(() => it.alt());
    return;
  }
  const row = e.target.closest('.row');
  if (!row || e.button !== 0) return;
  e.preventDefault();
  press = { i: Number(row.dataset.i), x: e.clientX, y: e.clientY };
  select(press.i);
});
document.addEventListener('mousemove', (e) => {
  if (!press) return;
  const it = items[press.i];
  if (it?.path && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 5) {
    press = null;
    invoke('start_drag', { path: it.path }).catch((err) => flash(String(err)));
  }
});
document.addEventListener('mouseup', (e) => {
  if (!press) return;
  const it = items[press.i];
  press = null;
  if (it) run(() => (modKey(e) && it.alt ? it.alt() : it.run()));
});

// ------------------------------------------------------------ events ----

async function loadSettings() {
  try { settings = await invoke('get_settings'); } catch { /* keep defaults */ }
}

listen('launcher-show', async (e) => {
  previewOpen = false;
  bigPreview = false;
  previewFor = null;
  cal = null;
  input.value = '';
  lastSize = '';
  if (e.payload === 'clipboard') enterMode('clipboard');
  else { mode = null; chip.hidden = true; refresh(); }
  input.focus();
});
listen('preview-closed', () => { bigPreview = false; });
listen('clips-changed', () => { if (mode === 'clipboard') refresh(); });
listen('settings-changed', loadSettings);
window.addEventListener('focus', () => input.focus());

loadSettings().then(refresh);
