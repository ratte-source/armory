/* Pure inventory helpers shared by the UI and tests. No persistence or network. */
(function (root) {
  'use strict';
  var MAX_ROUNDS = 1000000000;
  function category(record) { return record.category || 'firearms'; }
  function caliberKey(value) { return String(value || '').trim().toLowerCase().replace(/\s+/g, ''); }
  function caliberChoices(records) {
    var choices = new Map();
    records.filter(function (r) { return category(r) === 'ammunition'; }).forEach(function (r) {
      var label = String(r.caliber || '').trim().replace(/\s+/g, ' ');
      if (label && !choices.has(caliberKey(label))) choices.set(caliberKey(label), label);
    });
    return Array.from(choices.values()).sort(function (a, b) { return a.localeCompare(b); });
  }
  function today() {
    var d = new Date();
    return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0');
  }
  function validDate(value) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
    var parts = value.split('-').map(Number), d = new Date(0);
    d.setUTCFullYear(parts[0], parts[1] - 1, parts[2]); d.setUTCHours(0, 0, 0, 0);
    return parts[0] >= 1900 && parts[0] <= 9999 && d.getUTCFullYear() === parts[0] && d.getUTCMonth() === parts[1] - 1 && d.getUTCDate() === parts[2];
  }
  function rounds(value) {
    var number = Number(value);
    if (String(value).trim() === '' || !Number.isSafeInteger(number) || number < 0 || number > MAX_ROUNDS) throw Error('Enter a whole round count between 0 and 1,000,000,000.');
    return number;
  }
  function id() { return crypto.randomUUID(); }
  function opening(quantity, occurredOn) {
    return { id: id(), kind: 'opening', delta: rounds(quantity), occurredOn: validDate(occurredOn || '') ? occurredOn : today(), note: 'Opening balance', createdAt: Date.now() };
  }
  function balance(transactions) {
    var count = 0;
    transactions.forEach(function (tx) {
      if (!Number.isSafeInteger(tx.delta)) throw Error('Invalid transaction quantity.');
      count += tx.delta;
      if (count < 0 || count > MAX_ROUNDS) throw Error('This transaction would put the lot outside its supported round count.');
    });
    return count;
  }
  function transaction(history, kind, quantity, occurredOn, note) {
    if (!history.length || history.length >= 2000) throw Error('This lot needs an opening balance and supports at most 2,000 history entries.');
    var current = balance(history), count = rounds(quantity), delta;
    if (!validDate(occurredOn)) throw Error('Choose a valid transaction date.');
    if (kind === 'adjustment') delta = count - current;
    else if (kind === 'purchase' || kind === 'usage') delta = kind === 'usage' ? -count : count;
    else throw Error('Choose a transaction type.');
    if (!delta) throw Error(kind === 'adjustment' ? 'The counted quantity is unchanged.' : 'Enter at least one round.');
    var tx = { id: id(), kind: kind, delta: delta, occurredOn: occurredOn, note: String(note || '').trim(), createdAt: Date.now() };
    if (tx.note.length > 1000) throw Error('Transaction notes must be at most 1,000 characters.');
    balance(history.concat([tx]));
    return tx;
  }
  function firearmName(record) { return [record.make, record.model, record.nickname ? '(' + record.nickname + ')' : ''].filter(Boolean).join(' '); }
  function linkedEquipment(records, firearmId) { return records.filter(function (r) { return ['optics', 'accessories'].includes(category(r)) && r.firearmId === firearmId; }); }
  var api = { category: category, caliberKey: caliberKey, caliberChoices: caliberChoices, today: today, validDate: validDate, rounds: rounds, opening: opening, balance: balance, transaction: transaction, firearmName: firearmName, linkedEquipment: linkedEquipment };
  root.InventoryModel = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(globalThis);
