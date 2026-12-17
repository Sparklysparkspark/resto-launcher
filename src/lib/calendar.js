// "cal" keyword: which month to show, and the grid for that month.

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];
export const MONTH_NAMES = MONTHS.map((m) => m[0].toUpperCase() + m.slice(1));

function monthFromWord(w) {
  if (w.length < 3) return -1;
  return MONTHS.findIndex((m) => m.startsWith(w));
}

/**
 * Parse a calendar query. Returns { year, month } (month 0-11), or null if
 * the text isn't a calendar request.
 *   cal | cal next | cal last | cal +3 | cal -1 | cal march | cal mar 2027
 *   cal 3 | cal 3 2027 | cal 3/2027 | cal 2027-03 | cal 2027
 */
export function parseCal(query, today = new Date()) {
  const m = /^cal(?:endar)?(?:\s+(.*))?$/i.exec(query.trim());
  if (!m) return null;
  const rest = (m[1] || '').trim().toLowerCase();
  let year = today.getFullYear();
  let month = today.getMonth();
  const shift = (n) => {
    const d = new Date(year, month + n, 1);
    return { year: d.getFullYear(), month: d.getMonth() };
  };
  if (!rest) return { year, month };
  if (rest === 'next') return shift(1);
  if (rest === 'last' || rest === 'prev' || rest === 'previous') return shift(-1);
  let r;
  if ((r = /^([+-])\s*(\d{1,3})$/.exec(rest))) return shift((r[1] === '-' ? -1 : 1) * Number(r[2]));
  if ((r = /^(\d{4})-(\d{1,2})$/.exec(rest)) && r[2] >= 1 && r[2] <= 12) return { year: +r[1], month: r[2] - 1 };
  if ((r = /^(\d{1,2})(?:[\s/]+(\d{4}))?$/.exec(rest)) && r[1] >= 1 && r[1] <= 12) return { year: r[2] ? +r[2] : year, month: r[1] - 1 };
  if ((r = /^(\d{4})$/.exec(rest))) return { year: +r[1], month: +r[1] === year ? month : 0 };
  if ((r = /^([a-z]+)\.?(?:[\s,]+(\d{4}))?$/.exec(rest))) {
    const idx = monthFromWord(r[1]);
    if (idx >= 0) return { year: r[2] ? +r[2] : year, month: idx };
  }
  return null;
}

/** Weeks for a month, Sunday first; blank days are null. */
export function monthGrid(year, month) {
  const first = new Date(year, month, 1).getDay();
  const days = new Date(year, month + 1, 0).getDate();
  const cells = Array(first).fill(null);
  for (let d = 1; d <= days; d++) cells.push(d);
  while (cells.length % 7) cells.push(null);
  const weeks = [];
  for (let i = 0; i < cells.length; i += 7) weeks.push(cells.slice(i, i + 7));
  return weeks;
}

export function addMonths({ year, month }, n) {
  const d = new Date(year, month + n, 1);
  return { year: d.getFullYear(), month: d.getMonth() };
}
