import { test } from 'node:test';
import assert from 'node:assert/strict';
import { evaluate, formatResult, plainResult } from '../src/lib/calc.js';
import { parseCal, monthGrid, addMonths } from '../src/lib/calendar.js';
import { matchSearch } from '../src/lib/search.js';

test('calculator basics', () => {
  assert.equal(evaluate('2+3*4'), 14);
  assert.equal(evaluate('(2+3)*4'), 20);
  assert.equal(evaluate('2^3^2'), 512);
  assert.equal(evaluate('2**3'), 8);
  assert.equal(evaluate('-3 + 5'), 2);
  assert.equal(evaluate('10 / 4'), 2.5);
  assert.equal(evaluate('12 x 3'), 36);
  assert.equal(evaluate('15% of 80'), 12);
  assert.equal(evaluate('$1,250 * 3'), 3750);
  assert.equal(evaluate('sqrt(16) + 1'), 5);
  assert.equal(evaluate('2pi'), 2 * Math.PI);
  assert.equal(evaluate('(4+4'), 8); // still typing
  assert.equal(evaluate('17 mod 5'), 2);
});

test('calculator ignores non-math', () => {
  for (const s of ['', '123', 'dhl 1234', 'report 2024', 'cal', '1Z999AA10123456784', '5/', 'abc+1']) {
    assert.equal(evaluate(s), null, s);
  }
  assert.equal(evaluate('1/0'), null);
});

test('calculator formatting', () => {
  assert.equal(formatResult(0.1 + 0.2), '0.3');
  assert.equal(formatResult(1234567.891), '1,234,567.891');
  assert.equal(plainResult(1234567.891), '1234567.891');
});

test('calendar parsing', () => {
  const today = new Date(2026, 11, 17); // Dec 17 2026
  assert.deepEqual(parseCal('cal', today), { year: 2026, month: 11 });
  assert.deepEqual(parseCal('cal next', today), { year: 2027, month: 0 });
  assert.deepEqual(parseCal('cal last', today), { year: 2026, month: 10 });
  assert.deepEqual(parseCal('cal +3', today), { year: 2027, month: 2 });
  assert.deepEqual(parseCal('cal mar', today), { year: 2026, month: 2 });
  assert.deepEqual(parseCal('cal march 2027', today), { year: 2027, month: 2 });
  assert.deepEqual(parseCal('cal 3/2027', today), { year: 2027, month: 2 });
  assert.deepEqual(parseCal('cal 2027-03', today), { year: 2027, month: 2 });
  assert.deepEqual(parseCal('cal 2027', today), { year: 2027, month: 0 });
  assert.equal(parseCal('calc', today), null);
  assert.equal(parseCal('cal 13', today), null);
  assert.equal(parseCal('cal xyz', today), null);
});

test('calendar grid matches December 2026', () => {
  const weeks = monthGrid(2026, 11);
  assert.deepEqual(weeks[0], [null, null, 1, 2, 3, 4, 5]); // starts Tuesday, like the screenshot
  assert.deepEqual(weeks.at(-1), [27, 28, 29, 30, 31, null, null]);
  assert.deepEqual(addMonths({ year: 2026, month: 11 }, 1), { year: 2027, month: 0 });
});

test('web search keyword matching', () => {
  const searches = [
    { keyword: 'dhl', name: 'DHL tracking', url: 'https://x/?id={query}', enabled: true },
    { keyword: 'g', name: 'Google', url: 'https://g/?q={query}', enabled: true },
    { keyword: 'off', name: 'Disabled', url: 'https://o/{query}', enabled: false },
  ];
  const m = matchSearch('DHL 1234 5678', searches);
  assert.equal(m.search.keyword, 'dhl');
  assert.equal(m.url, 'https://x/?id=1234%205678');
  assert.equal(matchSearch('dhl', searches).url, null); // keyword alone, no query yet
  assert.equal(matchSearch('dhlx 1', searches), null);
  assert.equal(matchSearch('off thing', searches), null);
});
