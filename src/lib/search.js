// Web search keywords: "dhl 1234" -> DHL tracking URL for 1234.

/**
 * Returns { search, query, url } when the text starts with an enabled
 * keyword. url is null while only the keyword has been typed.
 */
export function matchSearch(text, searches) {
  const m = /^(\S+)(?:\s+(.*))?$/.exec(text.trimStart());
  if (!m) return null;
  const kw = m[1].toLowerCase();
  const search = searches.find((s) => s.enabled && s.keyword.toLowerCase() === kw);
  if (!search) return null;
  const query = (m[2] || '').trim();
  // A URL without {query} is a plain link ("price" -> the price sheet): open it as is.
  if (!search.url.includes('{query}')) return { search, query, url: search.url, direct: true };
  return { search, query, url: query ? buildUrl(search.url, query) : null };
}

export function buildUrl(template, query) {
  const q = encodeURIComponent(query);
  return template.includes('{query}') ? template.split('{query}').join(q) : template + q;
}
