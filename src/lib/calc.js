// Calculator: a small safe expression parser (no eval).
// Supports + - * / ^ %, parentheses, "x" for multiply, "of" (15% of 80),
// thousands separators, $ signs, and a few functions and constants.

const FUNCS = {
  sqrt: Math.sqrt, abs: Math.abs, round: Math.round, floor: Math.floor, ceil: Math.ceil,
  sin: Math.sin, cos: Math.cos, tan: Math.tan, log: Math.log10, ln: Math.log,
};
const CONSTS = { pi: Math.PI, e: Math.E };

function tokenize(src) {
  const s = src
    .toLowerCase()
    .replace(/(\d),(?=\d{3}\b)/g, '$1') // 1,250,000 -> 1250000
    .replace(/[$€£]/g, '')
    .replace(/×/g, '*')
    .replace(/÷/g, '/');
  const tokens = [];
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (/\s/.test(c)) { i++; continue; }
    const num = /^(\d+\.?\d*|\.\d+)(e[+-]?\d+)?/.exec(s.slice(i));
    if (num) { tokens.push({ t: 'num', v: parseFloat(num[0]) }); i += num[0].length; continue; }
    const word = /^[a-z]+/.exec(s.slice(i));
    if (word) {
      const w = word[0];
      if (w === 'x') tokens.push({ t: 'op', v: '*' });
      else if (w === 'of') tokens.push({ t: 'op', v: '*' });
      else if (w === 'mod') tokens.push({ t: 'op', v: 'mod' });
      else if (w in FUNCS) tokens.push({ t: 'fn', v: w });
      else if (w in CONSTS) tokens.push({ t: 'num', v: CONSTS[w] });
      else return null;
      i += w.length;
      continue;
    }
    if (c === '*' && s[i + 1] === '*') { tokens.push({ t: 'op', v: '^' }); i += 2; continue; }
    if ('+-*/^%()'.includes(c)) { tokens.push({ t: 'op', v: c }); i++; continue; }
    return null;
  }
  return tokens;
}

function parse(tokens) {
  let pos = 0;
  const peek = () => tokens[pos];
  const isOp = (v) => peek() && peek().t === 'op' && peek().v === v;
  const fail = () => { throw new Error('syntax'); };

  function expr() {
    let v = term();
    while (isOp('+') || isOp('-')) {
      const op = tokens[pos++].v;
      const r = term();
      v = op === '+' ? v + r : v - r;
    }
    return v;
  }
  function term() {
    let v = power();
    for (;;) {
      if (isOp('*') || isOp('/') || isOp('mod')) {
        const op = tokens[pos++].v;
        const r = power();
        v = op === '*' ? v * r : op === '/' ? v / r : v % r;
      } else if (peek() && (peek().t === 'num' || peek().t === 'fn' || isOp('('))) {
        v *= power(); // implicit multiply: 2(3+4), 2pi
      } else break;
    }
    return v;
  }
  function power() {
    const base = unary();
    if (isOp('^')) { pos++; return Math.pow(base, power()); }
    return base;
  }
  function unary() {
    if (isOp('-')) { pos++; return -unary(); }
    if (isOp('+')) { pos++; return unary(); }
    return postfix();
  }
  function postfix() {
    let v = primary();
    while (isOp('%')) { pos++; v /= 100; }
    return v;
  }
  function primary() {
    const tok = tokens[pos++];
    if (!tok) fail();
    if (tok.t === 'num') return tok.v;
    if (tok.t === 'fn') {
      if (!isOp('(')) fail();
      pos++;
      const v = expr();
      if (!isOp(')')) fail();
      pos++;
      return FUNCS[tok.v](v);
    }
    if (tok.v === '(') {
      const v = expr();
      if (isOp(')')) pos++; // tolerate a missing closing paren while typing
      return v;
    }
    fail();
  }

  const v = expr();
  if (pos !== tokens.length) fail();
  return v;
}

/** Returns a number, or null if the text isn't a math expression. */
export function evaluate(text) {
  const src = (text || '').trim();
  // Needs a digit, plus an operator or function: a bare "123" isn't a calculation.
  if (!/\d|pi/i.test(src)) return null;
  if (!/[+\-*/^%()×÷]|\b(x|of|mod|sqrt|abs|round|floor|ceil|sin|cos|tan|log|ln)\b|\dpi\b/i.test(src.replace(/^-/, ''))) return null;
  const tokens = tokenize(src);
  if (!tokens || tokens.length < 2) return null;
  try {
    const v = parse(tokens);
    return Number.isFinite(v) ? v : null;
  } catch {
    return null;
  }
}

/** For display: 1,234.5678 (rounded to 10 significant digits). */
export function formatResult(v) {
  const r = Number(v.toPrecision(12));
  return r.toLocaleString('en-US', { maximumFractionDigits: 10 });
}

/** For copying: plain digits, no thousands separators. */
export function plainResult(v) {
  return String(Number(v.toPrecision(12)));
}
