const {test}=require('node:test');
const assert=require('node:assert/strict');
const M=require('../frontend/domain.js');

test('caliber choices deduplicate labels but do not infer chambering equivalence',()=>{
 const records=[{category:'ammunition',caliber:'.223 / 5.56'},{category:'ammunition',caliber:' .223/5.56 '},{category:'ammunition',caliber:'.223'},{category:'ammunition',caliber:'5.56'},{category:'ammunition',caliber:'9mm'},{category:'ammunition',caliber:'9MM'},{category:'firearms',caliber:'not an ammo choice'},{category:'ammunition',caliber:''}];
 const choices=M.caliberChoices(records);
 assert.equal(choices.length,4);assert.ok(choices.includes('.223'));assert.ok(choices.includes('5.56'));assert.ok(choices.includes('.223 / 5.56'));assert.ok(!choices.includes('not an ammo choice'));
});
test('opening, purchase, usage and counted adjustment produce the exact balance',()=>{
 const opening=M.opening('100','2026-10-28');let history=[opening];
 history.push(M.transaction(history,'purchase','50','2026-10-28','Received'));
 history.push(M.transaction(history,'usage','25','2026-10-28','Range'));
 history.push(M.transaction(history,'adjustment','120','2026-10-28','Physical count'));
 assert.equal(M.balance(history),120);assert.deepEqual(history.map(tx=>tx.delta),[100,50,-25,-5]);assert.equal(history[0],opening);
});
test('transactions prevent negative balances, fractional counts and malformed dates',()=>{
 const history=[M.opening('10')];
 assert.throws(()=>M.transaction(history,'usage','11','2026-10-28',''));
 assert.throws(()=>M.transaction(history,'purchase','1.5','2026-10-28',''));
 assert.throws(()=>M.transaction(history,'purchase','1','2026-02-30',''));
 assert.throws(()=>M.transaction(history,'adjustment','10','2026-10-28',''));
 assert.throws(()=>M.rounds(''));assert.throws(()=>M.rounds(Infinity));
 assert.ok(M.validDate('2024-02-29'));assert.ok(!M.validDate('2026-02-29'));
 assert.equal(M.balance(history),10);
});
test('equipment lookup respects legacy firearms and stable reference IDs',()=>{
 const records=[{id:'legacy',make:'Example',model:'Rifle'},{id:'o',category:'optics',firearmId:'legacy'},{id:'g',category:'accessories',firearmId:'legacy'},{id:'u',category:'optics',firearmId:''}];
 assert.equal(M.category(records[0]),'firearms');assert.equal(M.firearmName(records[0]),'Example Rifle');assert.deepEqual(M.linkedEquipment(records,'legacy').map(r=>r.id),['o','g']);
});
