import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  normalizeSize, normalizeAge, normalizeFit, normalizeNumber, classifyHeader, findHeaderRow,
  detectColumns, extractPlayers, textToRows, parseDelimited, parseLooseLine, toImportXlsx, toImportCsv, sizeLabel,
} from '../src/lib/roster.js';

// Synthetic fixtures shaped like real customer files (no real names).
const ROSTER_FORM = [
  ['', 'TEAM ROSTER FORM'],
  ['', 'PROJECT NAME: Test Youth Basketball'],
  ['', 'CONTACT NAME: Pat Example', '', '', '', '', 'PHONE: 555-0100'],
  ['', 'TOTAL # OF UNITS: 3', '', '', '', '', 'EMAIL: pat@example.com'],
  ['', 'Category 1', 'Category 2', 'Category 3', 'Category 3', 'Category 4', 'Category 5', 'Category 6', 'Category 7'],
  ['', 'Player # on Jersey\n(Leave Blank if no #)', 'Name on Back?\n(Leave Blank if n/a)', 'Product Size Jersey', 'Product Size Shorts', 'Youth/Adult?', 'Mens/Womens\nUnisex?', 'Mockup Version # Approved', 'Style # of Garment'],
  ['', "(For 00, put a ' first)", '(Name that will be on jersey)', '(Sizing to the Right)', '', '', '', 'Look on your mockup for', "(I'll fill this in for you)"],
  ['', '0', 'ALPHA', 'S', 'S', 'YOUTH', 'UNISEX', '1.2', 'BKB-JER'],
  ['', '15', 'BRAVO', 'XS', 'XS', 'YOUTH', 'UNISEX', '1.2', 'BKB-JER'],
  ['', '00', '', 'M', '', 'YOUTH', 'UNISEX', '1.2', 'BKB-JER'],
  [],
  ['', '', '', '', '', '', '', '', '', '', 'YS', '6-8'],
];

test('sizes', () => {
  const s = (v) => normalizeSize(v);
  assert.deepEqual([s('YM').size, s('YM').age], ['M', 'Youth']);
  assert.deepEqual([s('Youth Large').size, s('Youth Large').age], ['L', 'Youth']);
  assert.deepEqual([s('AXL').size, s('AXL').age], ['XL', 'Adult']);
  assert.equal(s('xxl').size, '2XL');
  assert.equal(s('Medium').size, 'M');
  assert.equal(s('X-Large').size, 'XL');
  assert.equal(s('YL (14-16)').size, 'L');
  assert.equal(s('S').age, null);
  assert.equal(s('ST').ok, false); // unknown: kept as typed, flagged
  assert.equal(s('ST').size, 'ST');
  assert.equal(s('').empty, true);
});

test('small normalizers', () => {
  assert.equal(normalizeAge('YOUTH'), 'Youth');
  assert.equal(normalizeAge('adult'), 'Adult');
  assert.equal(normalizeFit("Women's"), 'Womens');
  assert.equal(normalizeFit('MENS'), 'Mens');
  assert.equal(normalizeFit('Unisex'), 'Unisex');
  assert.equal(normalizeNumber('5.0'), '5');
  assert.equal(normalizeNumber("'00"), '00');
  assert.equal(normalizeNumber('#7'), '7');
});

test('header classification', () => {
  assert.equal(classifyHeader('Player # on Jersey'), 'number');
  assert.equal(classifyHeader('Style # of Garment'), 'product');
  assert.equal(classifyHeader('Mockup Version # Approved'), 'mockup');
  assert.equal(classifyHeader('Product Size Shorts'), 'size');
  assert.equal(classifyHeader('Youth/Adult?'), 'age');
  assert.equal(classifyHeader('Mens/Womens Unisex?'), 'fit');
  assert.equal(classifyHeader('PROJECT NAME: Test'), null);
  assert.equal(classifyHeader('PHONE: 555'), null);
  assert.equal(sizeLabel('Product Size Shorts', 1), 'Shorts');
  assert.equal(sizeLabel('Size', 0), 'Jersey');
});

test('roster form -> import xlsx and csv', () => {
  assert.equal(findHeaderRow(ROSTER_FORM), 5);
  const map = detectColumns(ROSTER_FORM);
  assert.equal(map.number, 1);
  assert.equal(map.name, 2);
  assert.deepEqual(map.sizes, [3, 4]);
  assert.equal(map.age, 5);
  assert.equal(map.fit, 6);
  assert.equal(map.mockup, 7);
  assert.equal(map.product, 8);
  const players = extractPlayers(ROSTER_FORM, map);
  assert.equal(players.length, 3); // instruction row, blank row, size chart skipped
  assert.deepEqual([players[0].name, players[0].number, players[0].age], ['ALPHA', '0', 'Youth']);
  assert.equal(players[2].number, '00');
  const products = [{ sku: 'BKB-REV1-JER-VNK' }, { sku: 'BKB-STA-SHO-REV1' }];
  const xlsx = toImportXlsx(players, products);
  assert.deepEqual(xlsx[0], ['Player Name', 'Player Number', 'Age Group', 'BKB-REV1-JER-VNK Size', 'BKB-STA-SHO-REV1 Size']);
  assert.deepEqual(xlsx[1], ['ALPHA', '0', 'Youth', 'S', 'S']);
  assert.deepEqual(xlsx[3], ['', '00', 'Youth', 'M', '']);
  const csv = toImportCsv(players, products, '1.2');
  assert.deepEqual(csv[0], ['Name', 'Number', 'Size', 'Youth/Adult', 'Mens/Womens/Unisex', 'Product', 'Mockup']);
  assert.equal(csv.length, 1 + 2 + 2 + 1); // shorts blank for the third player
  assert.deepEqual(csv[1], ['ALPHA', '0', 'S', 'Youth', 'Unisex', 'BKB-REV1-JER-VNK', '1.2']);
});

test('pdf-style text with Y sizes and repeated headers', () => {
  const text = '2026-27 Jersey Orders\nName Size\nAlex One YM\nSam Two  S\nRiley Three ST\nName\nJo Four YXL\n';
  const rows = textToRows(text);
  const map = detectColumns(rows);
  const players = extractPlayers(rows, map);
  assert.deepEqual(players.map((p) => [p.name, p.sizes[0].size, p.age]), [
    ['Alex One', 'M', 'Youth'], ['Sam Two', 'S', 'Adult'], ['Riley Three', 'ST', 'Adult'], ['Jo Four', 'XL', 'Youth'],
  ]);
  assert.deepEqual(players[2].issues, ['Check size']);
});

test('loose lines and pasted tables', () => {
  assert.deepEqual(parseLooseLine('14 Phillips XL'), ['Phillips', '14', 'XL']);
  assert.deepEqual(parseLooseLine('Baby D 5 Youth M'), ['Baby D', '5', 'Youth M']);
  assert.equal(parseLooseLine('Team Roster'), null);
  assert.deepEqual(parseLooseLine('Laura Example —'), ['Laura Example', '', '']);
  assert.equal(normalizeSize('YXXS').size, 'XXS');
  assert.equal(normalizeSize('6XL').size, '6XL');
  const tsv = 'Name\tNumber\tShirt Size\nA Person\t3\tAL\nB Person\t\tYS\n';
  const rows = textToRows(tsv);
  const players = extractPlayers(rows, detectColumns(rows));
  assert.deepEqual(players.map((p) => [p.name, p.number, p.sizes[0].size, p.age]), [['A Person', '3', 'L', 'Adult'], ['B Person', '', 'S', 'Youth']]);
});

test('csv round trip of an already-formatted file', () => {
  const csv = 'Name,Number,Size,Youth/Adult,Mens/Womens/Unisex,Product,Mockup\nSmith,14,2XL,Adult,Mens,BSB-JER-PO-CRW,DV2.0\n"O\'Neil, Jr",7,L,Adult,Mens,BSB-JER-PO-CRW,DV2.0\n,88,XL,Adult,Mens,BSB-JER-PO-CRW,DV2.0\n';
  const rows = parseDelimited(csv);
  const map = detectColumns(rows);
  const players = extractPlayers(rows, map, { defaultFit: 'Unisex' });
  assert.equal(players.length, 3);
  assert.equal(players[1].name, "O'Neil, Jr");
  assert.equal(players[0].fit, 'Mens');
  assert.deepEqual(toImportCsv(players, [{ sku: players[0].product }], players[0].mockup)[1], ['Smith', '14', '2XL', 'Adult', 'Mens', 'BSB-JER-PO-CRW', 'DV2.0']);
});

test('no header row: columns guessed from contents', () => {
  const rows = [['Lee', '4', 'M'], ['Kim', '12', 'L'], ['Ash', '', 'YS']];
  const map = detectColumns(rows);
  assert.equal(map.headerRow, -1);
  assert.deepEqual([map.name, map.number, map.sizes], [0, 1, [2]]);
  assert.equal(extractPlayers(rows, map).length, 3);
});
