// Turnaround times ("turn"), ported from the Alfred ttturn workflow.
//   turn          -> dated from today
//   turn 3        -> as if ordered 3 weeks from now
//   turn 2 days   -> as if ordered 2 days from now
// Edit TIERS when turnaround times change.

export const HEADER = 'We have the following turnaround times';
export const DATE_PHRASE = 'At your door by';
export const BUMP_WEEKENDS = true; // a delivery date on Sat/Sun rolls to Monday
export const TIERS = [
  { name: 'Rush', weeks: 1, note: '(+30%, needs manager approval)' },
  { name: 'Expedited', weeks: 2, note: '(+15%)' },
  { name: 'Standard', weeks: 3, note: '' },
];

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const pad = (n) => String(n).padStart(2, '0');
const mmdd = (d) => `${pad(d.getMonth() + 1)}/${pad(d.getDate())}`;
const plural = (n, w) => `${n} ${w}${Math.abs(n) === 1 ? '' : 's'}`;
const addDays = (d, n) => { const x = new Date(d); x.setDate(x.getDate() + n); return x; };

/** "turn", "turn 3", "turn 2 days" -> { days, label } or null if it isn't a turn query. */
export function parseTurn(text) {
  const m = /^turn(?:\s+(.*))?$/i.exec(text.trim());
  if (!m) return null;
  const arg = (m[1] || '').trim().toLowerCase();
  const o = /^(-?\d+)\s*(day|days|week|weeks)?$/.exec(arg);
  if (!o) return { days: 0, label: null };
  const n = Number(o[1]);
  if (!o[2] || o[2].startsWith('week')) return { days: n * 7, label: plural(n, 'week') };
  return { days: n, label: plural(n, 'day') };
}

/** Everything the launcher shows: the full block plus one row per tier. */
export function turnaround(now = new Date(), offsetDays = 0, label = null) {
  const order = addDays(now, offsetDays);
  const placed = label ? `ordered ${mmdd(order)}` : 'ordered today';
  const tiers = TIERS.map((t) => {
    let target = addDays(order, t.weeks * 7);
    if (BUMP_WEEKENDS) while (target.getDay() === 0 || target.getDay() === 6) target = addDays(target, 1);
    const weeks = plural(t.weeks, 'week');
    const line = `• ${t.name}: ${weeks}${t.note ? ` ${t.note}` : ''} - ${DATE_PHRASE} ${mmdd(target)}`;
    return {
      name: t.name,
      weeks,
      date: mmdd(target),
      longDate: `${DAYS[target.getDay()]}, ${MONTHS[target.getMonth()]} ${target.getDate()}`,
      note: t.note,
      line,
    };
  });
  return {
    placed,
    block: `${HEADER}\n\n${tiers.map((t) => t.line).join('\n')}`,
    compact: tiers.map((t) => `${t.name} ${t.date}`).join(' · '),
    tiers,
  };
}
