// Big preview window (Windows). The launcher keeps keyboard focus; this window
// only displays whatever the launcher has selected.
const { invoke, convertFileSrc } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const IMAGE = ['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'ico', 'avif'];
const VIDEO = ['mp4', 'webm', 'mov', 'm4v'];
const AUDIO = ['mp3', 'wav', 'm4a', 'ogg', 'aac', 'flac'];
const TEXT = ['txt', 'md', 'csv', 'tsv', 'json', 'xml', 'html', 'htm', 'css', 'js', 'ts', 'log', 'yml', 'yaml', 'ini', 'cfg', 'conf', 'py', 'sh', 'bat', 'ps1', 'sql'];

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
function fmtSize(n) {
  if (n < 1024) return `${n} B`;
  const u = ['KB', 'MB', 'GB', 'TB'];
  let i = -1;
  do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
}

const media = document.getElementById('media');
let showing = null;

async function show(t) {
  if (!t) return;
  showing = t.path;
  document.getElementById('name').textContent = t.name;
  document.getElementById('meta').textContent = '';
  media.innerHTML = '';
  let info;
  try {
    info = await invoke('file_info', { path: t.path });
  } catch (e) {
    media.innerHTML = `<div class="none">${esc(e)}</div>`;
    return;
  }
  if (showing !== t.path) return;
  const isFolder = info.is_dir && t.kind !== 'app';
  document.getElementById('meta').textContent = [isFolder ? `${info.child_count} items` : fmtSize(info.size), info.modified ? `Modified ${new Date(info.modified).toLocaleString()}` : ''].filter(Boolean).join(' · ');
  const src = convertFileSrc(t.path);
  const ext = info.ext;
  let html = `<div class="none"><div class="badge">${esc((ext || t.kind).toUpperCase())}</div><div>No preview for this kind of file. Press Enter to open it.</div></div>`;
  if (isFolder) html = `<ul class="children">${info.children.map((n) => `<li>${esc(n)}</li>`).join('') || '<li>Empty folder</li>'}${info.child_count > info.children.length ? `<li>…and ${info.child_count - info.children.length} more</li>` : ''}</ul>`;
  else if (IMAGE.includes(ext)) html = `<img src="${src}" alt="">`;
  else if (ext === 'pdf') html = `<iframe src="${src}#view=FitH"></iframe>`;
  else if (VIDEO.includes(ext)) html = `<video src="${src}" controls autoplay muted></video>`;
  else if (AUDIO.includes(ext)) html = `<audio src="${src}" controls autoplay></audio>`;
  else if (TEXT.includes(ext)) {
    try { html = `<pre>${esc(await invoke('read_text', { path: t.path }))}</pre>`; } catch { /* binary */ }
  }
  if (showing === t.path) media.innerHTML = html;
}

listen('preview-show', (e) => show(e.payload));
listen('preview-hide', () => { showing = null; media.innerHTML = ''; });
invoke('preview_current').then(show);
