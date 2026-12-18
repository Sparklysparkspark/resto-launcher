const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const isMac = navigator.userAgent.includes('Mac');
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const uid = () => (crypto.randomUUID ? crypto.randomUUID() : `${Date.now().toString(36)}${Math.random().toString(36).slice(2)}`);

let S = null; // the settings object being edited
let selectedSnippet = null;

// ------------------------------------------------------------ saving ----

let saveTimer = null;
function changed() {
  clearTimeout(saveTimer);
  $('saved').textContent = 'Saving…';
  saveTimer = setTimeout(save, 400);
}

async function save() {
  try {
    const errors = await invoke('save_settings', { settings: S });
    showHotkeyErrors(errors);
    $('saved').textContent = 'All changes saved';
  } catch (e) {
    $('saved').textContent = `Couldn't save: ${e}`;
  }
}

function showHotkeyErrors(errors) {
  const box = $('hotkey-errors');
  box.hidden = !errors.length;
  box.innerHTML = errors.map((e) => `<p>${esc(e)}</p>`).join('');
}

// -------------------------------------------------------------- tabs ----

function showTab(name) {
  document.querySelectorAll('.side button').forEach((b) => b.classList.toggle('on', b.dataset.tab === name));
  document.querySelectorAll('main section').forEach((s) => (s.hidden = s.id !== `tab-${name}`));
  if (name === 'files') refreshIndexCount();
  if (name === 'general') refreshPermissions();
}
document.querySelectorAll('.side button').forEach((b) => b.addEventListener('click', () => showTab(b.dataset.tab)));

// ------------------------------------------------- simple bound fields ----

function bindSimpleFields() {
  document.querySelectorAll('[data-key]').forEach((el) => {
    const key = el.dataset.key;
    if (el.classList.contains('hotkey')) return;
    if (el.type === 'checkbox') {
      el.checked = !!S[key];
      el.onchange = () => { S[key] = el.checked; changed(); };
    } else {
      el.value = String(S[key]);
      el.onchange = () => { S[key] = el.dataset.number ? Number(el.value) : el.value; changed(); };
    }
  });
}

// ----------------------------------------------------------- hotkeys ----

function displayHotkey(s) {
  if (!s) return 'Not set';
  return s
    .replace(/CmdOrCtrl|CommandOrControl/gi, isMac ? '⌘' : 'Ctrl')
    .replace(/\b(Cmd|Command|Super)\b/gi, isMac ? '⌘' : 'Win')
    .replace(/\bAlt\b/gi, isMac ? '⌥' : 'Alt')
    .replace(/\bShift\b/gi, isMac ? '⇧' : 'Shift')
    .replace(/\b(Ctrl|Control)\b/gi, isMac ? '⌃' : 'Ctrl')
    .replace(/\+/g, isMac ? '' : '+');
}

function keyName(e) {
  const c = e.code;
  if (/^Key[A-Z]$/.test(c)) return c.slice(3);
  if (/^Digit\d$/.test(c)) return c.slice(5);
  if (/^F\d{1,2}$/.test(c)) return c;
  const map = { Space: 'Space', Comma: 'Comma', Period: 'Period', Slash: 'Slash', Semicolon: 'Semicolon', Quote: 'Quote', BracketLeft: 'BracketLeft', BracketRight: 'BracketRight', Backquote: 'Backquote', Minus: 'Minus', Equal: 'Equal', Backslash: 'Backslash' };
  return map[c] || null;
}

function bindHotkeys() {
  document.querySelectorAll('input.hotkey').forEach((el) => {
    const key = el.dataset.key;
    el.value = displayHotkey(S[key]);
    el.onfocus = () => { el.classList.add('listening'); el.value = 'Press keys… (Esc to cancel)'; };
    el.onblur = () => { el.classList.remove('listening'); el.value = displayHotkey(S[key]); };
    el.onkeydown = (e) => {
      e.preventDefault();
      if (e.key === 'Escape') return el.blur();
      const k = keyName(e);
      if (!k) return; // only modifiers so far
      const mods = [];
      if (e.metaKey) mods.push(isMac ? 'Cmd' : 'Super');
      if (e.ctrlKey) mods.push('Ctrl');
      if (e.altKey) mods.push('Alt');
      if (e.shiftKey) mods.push('Shift');
      if (!mods.length && !/^F\d+$/.test(k)) {
        el.value = 'Add a modifier key (Ctrl, Alt…)';
        return;
      }
      S[key] = [...mods, k].join('+');
      changed();
      el.blur();
      updateCheatSheet();
    };
  });
}

// ------------------------------------------------------- permissions ----

async function refreshPermissions() {
  const st = await invoke('status');
  $('version').textContent = `Version ${st.version}`;
  const box = $('perm-box');
  if (st.platform !== 'macos' || (st.accessibility && st.input_monitoring)) {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  const row = (ok, title, why, kind) => `<div class="perm"><div><b>${title}</b><br><span class="help">${why}</span></div>${
    ok ? '<span class="ok">Allowed ✓</span>' : `<button class="primary" data-perm="${kind}">Open System Settings</button>`}</div>`;
  box.innerHTML = `<p>macOS needs two permissions for snippets and pasting to work. Turn on <b>Resto Launcher</b> in each list, then come back here.</p>
    ${row(st.input_monitoring, 'Input Monitoring', 'Lets snippets notice when you type a keyword.', 'input')}
    ${row(st.accessibility, 'Accessibility', 'Lets the launcher paste snippets and clipboard items for you.', 'accessibility')}`;
  box.querySelectorAll('[data-perm]').forEach((b) => (b.onclick = () => invoke('open_permission_settings', { kind: b.dataset.perm })));
}

// ---------------------------------------------------------- snippets ----

function renderSnippetList() {
  const f = $('snip-filter').value.trim().toLowerCase();
  const list = S.snippets.filter((s) => !f || [s.name, s.keyword, s.text].some((v) => v.toLowerCase().includes(f)));
  $('snip-list').innerHTML = list
    .map((s) => `<li data-id="${esc(s.id)}" class="${s.id === selectedSnippet ? 'on' : ''}"><span class="n">${esc(s.name || 'Untitled')}${s.attachments?.length ? `<span class="clip" title="${s.attachments.length} attachment(s)">📎</span>` : ''}</span><span class="k">${esc(s.keyword)}</span></li>`)
    .join('') || '<li class="help">No snippets yet</li>';
  $('snip-list').querySelectorAll('li[data-id]').forEach((li) => (li.onclick = () => selectSnippet(li.dataset.id)));
}

function selectSnippet(id) {
  selectedSnippet = id;
  const s = S.snippets.find((x) => x.id === id);
  $('snip-editor').hidden = !s;
  $('snip-empty').hidden = !!s;
  if (s) {
    $('snip-name').value = s.name;
    $('snip-keyword').value = s.keyword;
    $('snip-text').value = s.text;
    checkKeyword(s);
    renderAttachments(s);
  }
  renderSnippetList();
}

function checkKeyword(s) {
  const warn = $('snip-warning');
  const kw = s.keyword.trim();
  const dupe = kw && S.snippets.find((x) => x !== s && x.keyword.trim() === kw);
  let msg = '';
  if (dupe) msg = `“${dupe.name || 'Another snippet'}” already uses this keyword.`;
  warn.hidden = !msg;
  warn.textContent = msg;
}

const baseName = (p) => p.split(/[\\/]/).pop();

const foundPaths = new WeakMap(); // snippet -> resolved attachment paths

async function renderAttachments(s) {
  const files = s.attachments || [];
  const found = files.length ? await invoke('resolve_attachments', { paths: files }) : [];
  const exist = found.map(Boolean);
  foundPaths.set(s, found);
  $('snip-files').innerHTML = files.map((p, i) => `<li class="${exist[i] ? '' : 'missing'}" title="${esc(p)}">
      <span class="fname">${esc(baseName(p))}${p.startsWith('fabrics/') ? ' <span class="help">(built in)</span>' : ''}${exist[i] ? '' : ' (missing, attach it again)'}</span>
      <button data-show="${i}">Show</button><button data-del="${i}" class="danger">Remove</button></li>`).join('');
}

async function attachFiles(paths) {
  const s = currentSnippet();
  if (!s || !paths?.length) return;
  try {
    const stored = await invoke('snippet_attach', { paths });
    s.attachments = [...(s.attachments || []), ...stored];
    renderAttachments(s);
    renderSnippetList();
    changed();
  } catch (e) {
    alert(e);
  }
}

// ------------------------------------------------------ your details ----

function renderMe() {
  const name = (S.your_name || '').trim();
  const first = name.split(/\s+/)[0] || '';
  $('me-box').classList.toggle('needs', !name || !(S.your_email || '').trim());
  $('me-example').innerHTML = name ? `Snippets will say “This is <b>${esc(first)}</b> from RESTO Athletic” and “- <b>${esc(first)}</b>”.` : '';
  $('snip-me-warning').hidden = !!name;
}

function bindMe() {
  $('me-name').value = S.your_name || '';
  $('me-email').value = S.your_email || '';
  $('me-name').oninput = () => { S.your_name = $('me-name').value; renderMe(); changed(); };
  $('me-email').oninput = () => { S.your_email = $('me-email').value; renderMe(); changed(); };
  $('snip-me-link').onclick = (e) => { e.preventDefault(); showTab('general'); $('me-name').focus(); };
  renderMe();
}

function currentSnippet() {
  return S.snippets.find((x) => x.id === selectedSnippet);
}

function newSnippet(prefill = {}) {
  const s = { id: uid(), name: prefill.name || '', keyword: prefill.keyword || '', text: prefill.text || '' };
  S.snippets.unshift(s);
  $('snip-filter').value = '';
  selectSnippet(s.id);
  changed();
  $(s.name ? 'snip-keyword' : 'snip-name').focus();
}

function bindSnippets() {
  $('snip-filter').oninput = renderSnippetList;
  $('snip-new').onclick = () => newSnippet();
  for (const [id, field] of [['snip-name', 'name'], ['snip-keyword', 'keyword'], ['snip-text', 'text']]) {
    $(id).oninput = () => {
      const s = currentSnippet();
      if (!s) return;
      s[field] = $(id).value;
      if (field !== 'text') renderSnippetList();
      if (field === 'keyword') checkKeyword(s);
      changed();
    };
  }
  $('snip-delete').onclick = () => {
    const s = currentSnippet();
    if (!s || !confirm(`Delete the snippet “${s.name || s.keyword || 'Untitled'}”?`)) return;
    S.snippets = S.snippets.filter((x) => x !== s);
    selectSnippet(S.snippets[0]?.id ?? null);
    changed();
  };
  document.querySelectorAll('[data-ph]').forEach((b) => {
    b.onclick = () => {
      const ta = $('snip-text');
      const [a, z] = [ta.selectionStart, ta.selectionEnd];
      ta.setRangeText(b.dataset.ph, a, z, 'end');
      ta.focus();
      ta.dispatchEvent(new Event('input'));
    };
  });
  $('snip-attach').onclick = async () => {
    const picked = await invoke('plugin:dialog|open', { options: { multiple: true, title: 'Attach files to this snippet' } });
    attachFiles(Array.isArray(picked) ? picked : picked ? [picked] : []);
  };
  $('snip-files').onclick = (e) => {
    const s = currentSnippet();
    if (!s) return;
    const { show, del } = e.target.dataset;
    if (show !== undefined && foundPaths.get(s)?.[show]) invoke('reveal_path', { path: foundPaths.get(s)[show] });
    if (del !== undefined) {
      s.attachments.splice(Number(del), 1);
      renderAttachments(s);
      renderSnippetList();
      changed();
    }
  };
  // Files dropped on the window while a snippet is open get attached to it.
  window.__TAURI__.webview.getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type === 'drop' && !$('tab-snippets').hidden && !$('snip-editor').hidden) attachFiles(e.payload.paths);
  });
  $('snip-import').onclick = () => importFile('snippets');
  $('snip-export').onclick = () => exportData('snippets');
}

// ------------------------------------------------------ web searches ----

function renderSearches() {
  const rows = $('search-rows');
  rows.innerHTML = S.searches
    .map((s, i) => `<tr data-i="${i}">
      <td><input type="checkbox" data-f="enabled" ${s.enabled ? 'checked' : ''} title="On/off"></td>
      <td><input type="text" data-f="keyword" value="${esc(s.keyword)}" placeholder="dhl"></td>
      <td><input type="text" data-f="name" value="${esc(s.name)}" placeholder="DHL tracking"></td>
      <td><input type="text" data-f="url" value="${esc(s.url)}" placeholder="https://example.com/search?q={query}"></td>
      <td><button class="small" data-act="test">Test</button> <button class="small danger" data-act="del" title="Delete">✕</button></td>
    </tr>`)
    .join('');
  rows.querySelectorAll('tr').forEach((tr) => {
    const s = S.searches[Number(tr.dataset.i)];
    tr.querySelectorAll('input').forEach((inp) => {
      inp.oninput = () => {
        s[inp.dataset.f] = inp.type === 'checkbox' ? inp.checked : inp.value.trim();
        if (inp.dataset.f !== 'url') renderFallback();
        changed();
      };
    });
    tr.querySelector('[data-act=test]').onclick = () => {
      const q = prompt('Search for:', 'test');
      if (!q) return;
      const enc = encodeURIComponent(q);
      const url = s.url.includes('{query}') ? s.url.split('{query}').join(enc) : s.url;
      invoke('open_url', { url }).catch((e) => alert(e));
    };
    tr.querySelector('[data-act=del]').onclick = () => {
      if (!confirm(`Delete the “${s.name || s.keyword}” search?`)) return;
      S.searches.splice(Number(tr.dataset.i), 1);
      renderSearches();
      changed();
    };
  });
  renderFallback();
}

function renderFallback() {
  const sel = $('fallback');
  sel.innerHTML = '<option value="">Nothing</option>' + S.searches.filter((s) => s.keyword).map((s) => `<option value="${esc(s.keyword)}">${esc(s.name || s.keyword)}</option>`).join('');
  sel.value = S.fallback_search;
  sel.onchange = () => { S.fallback_search = sel.value; changed(); };
}

function bindSearches() {
  $('search-new').onclick = () => {
    S.searches.push({ id: uid(), keyword: '', name: '', url: '', enabled: true });
    renderSearches();
    $('search-rows').lastElementChild.querySelector('[data-f=keyword]').focus();
  };
  $('search-import').onclick = () => importFile('searches');
  $('search-export').onclick = () => exportData('searches');
}

// ----------------------------------------------------- import/export ----

let importKind = null;
function importFile(kind) {
  importKind = kind;
  $('file-input').value = '';
  $('file-input').click();
}

$('file-input').onchange = async () => {
  const file = $('file-input').files[0];
  if (!file) return;
  let data;
  try {
    data = JSON.parse(await file.text());
  } catch {
    return alert('That file isn’t valid JSON.');
  }
  const incoming = Array.isArray(data) ? data : data[importKind];
  if (!Array.isArray(incoming)) return alert(`No ${importKind} found in that file.`);
  let added = 0;
  let updated = 0;
  const target = S[importKind];
  for (const item of incoming) {
    if (!item || typeof item !== 'object') continue;
    const kw = String(item.keyword || '').trim().toLowerCase();
    const existing = kw && target.find((x) => x.keyword.trim().toLowerCase() === kw);
    if (importKind === 'snippets') {
      const clean = { name: String(item.name || ''), keyword: String(item.keyword || ''), text: String(item.text || '') };
      if (!clean.text) continue;
      if (existing) { Object.assign(existing, clean); updated++; } else { target.push({ id: uid(), ...clean }); added++; }
    } else {
      const clean = { keyword: String(item.keyword || ''), name: String(item.name || ''), url: String(item.url || ''), enabled: item.enabled !== false };
      if (!clean.url) continue;
      if (existing) { Object.assign(existing, clean); updated++; } else { target.push({ id: uid(), ...clean }); added++; }
    }
  }
  renderAll();
  changed();
  alert(`Imported: ${added} new, ${updated} updated.`);
};

async function exportData(kind) {
  try {
    await save();
    const path = await invoke('export_data', { kind });
    $('saved').textContent = `Exported to ${path}`;
  } catch (e) {
    alert(e);
  }
}

// ------------------------------------------------- clipboard & files ----

function bindClipboard() {
  $('clip-clear').onclick = async () => {
    if (!confirm('Delete everything in your clipboard history?')) return;
    await invoke('clip_clear');
    $('saved').textContent = 'Clipboard history cleared';
  };
}

function renderRoots() {
  const list = $('root-list');
  list.innerHTML = S.file_roots.length
    ? S.file_roots.map((p, i) => `<li><span class="path">${esc(p)}</span><button class="small danger" data-i="${i}">Remove</button></li>`).join('')
    : '<li class="help">Using the defaults: Desktop, Documents and Downloads</li>';
  list.querySelectorAll('button[data-i]').forEach((b) => {
    b.onclick = () => { S.file_roots.splice(Number(b.dataset.i), 1); renderRoots(); changed(); };
  });
}

async function refreshIndexCount() {
  const n = await invoke('index_size');
  $('index-count').textContent = `${n.toLocaleString()} files and apps indexed`;
}

function bindFiles() {
  $('root-add').onclick = async () => {
    const picked = await invoke('plugin:dialog|open', { options: { directory: true, multiple: false, title: 'Choose a folder to search' } });
    if (!picked || S.file_roots.includes(picked)) return;
    S.file_roots.push(picked);
    renderRoots();
    changed();
    setTimeout(refreshIndexCount, 3000);
  };
  $('reindex').onclick = async () => {
    await invoke('reindex_files');
    $('index-count').textContent = 'Rebuilding…';
    setTimeout(refreshIndexCount, 2500);
  };
}

// -------------------------------------------------------------- init ----

function updateCheatSheet() {
  $('cheat-hotkey').textContent = displayHotkey(S.hotkey);
  $('cheat-cliphotkey').textContent = displayHotkey(S.clipboard_hotkey);
  document.querySelectorAll('kbd.mod').forEach((k) => (k.textContent = isMac ? '⌘' : 'Ctrl'));
}

function renderAll() {
  bindSimpleFields();
  bindHotkeys();
  renderSnippetList();
  selectSnippet(selectedSnippet ?? S.snippets[0]?.id ?? null);
  renderSearches();
  renderRoots();
  updateCheatSheet();
}

/** Handle a request from the launcher, e.g. "new snippet with this text". */
async function handlePending() {
  const p = await invoke('take_pending');
  if (!p) return;
  if (p.tab) showTab(p.tab);
  if (p.create) newSnippet(p.create);
  if (p.edit) selectSnippet(p.edit);
}

async function init() {
  S = await invoke('get_settings');
  bindMe();
  bindSnippets();
  bindSearches();
  bindClipboard();
  bindFiles();
  renderAll();
  showTab('general');
  if (!(S.your_name || '').trim()) $('me-name').focus();
  showHotkeyErrors(await invoke('hotkey_errors'));
  await handlePending();
}

// ----------------------------------------------------------- updates ----

function showUpdateStatus(st) {
  $('cur-version').textContent = st.current;
  $('version').textContent = `Version ${st.current}`;
  const box = $('update-box');
  box.classList.toggle('has-update', !!st.available);
  $('update-install').hidden = !st.available;
  if (st.available) $('update-msg').textContent = `Version ${st.available} is available.${st.notes ? ' ' + st.notes : ''}`;
  else if (st.error) $('update-msg').textContent = st.error;
  else if (st.checked) $('update-msg').textContent = 'You’re on the latest version.';
}

$('update-check').onclick = async () => {
  $('update-check').disabled = true;
  $('update-msg').textContent = 'Checking…';
  const st = await invoke('check_for_updates');
  $('update-check').disabled = false;
  showUpdateStatus({ ...st, checked: true });
};

$('update-install').onclick = async () => {
  $('update-install').disabled = true;
  $('update-msg').textContent = 'Downloading the update… Resto Launcher will restart by itself.';
  try {
    await invoke('install_update');
  } catch (e) {
    $('update-msg').textContent = `Update failed: ${e}`;
    $('update-install').disabled = false;
  }
};

listen('update-status', (e) => showUpdateStatus(e.payload));
invoke('update_status').then(showUpdateStatus);

listen('settings-pending', handlePending);
window.addEventListener('focus', () => { if (!$('tab-general').hidden) refreshPermissions(); });
init();
