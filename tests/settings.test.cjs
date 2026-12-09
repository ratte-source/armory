const {test}=require('node:test');
const assert=require('node:assert/strict');
const S=require('../frontend/settings.js');
test('settings normalize to known choices and colors only',()=>{
 assert.deepEqual(S.normalize(null),S.DEFAULTS);
 const odd=S.normalize({theme:'url(evil)',accent:'red',background:'<img>',backgroundColor:'#fff',textSize:'300',showStats:'yes',sidebar:'right',startPage:'journal'});
 assert.equal(odd.theme,'graphite');assert.equal(odd.accent,S.DEFAULTS.accent);assert.equal(odd.background,'glow');assert.equal(odd.backgroundColor,'');
 assert.equal(odd.textSize,'100');assert.equal(odd.showStats,true);assert.equal(odd.sidebar,'right');assert.equal(odd.startPage,'journal');
 assert.equal(S.normalize({accent:'#ABCDEF'}).accent,'#abcdef');
 assert.ok(!('extra' in S.normalize({extra:'search text'})));
});
test('default palette matches the original graphite look',()=>{
 const p=S.palette({});assert.equal(p.bg,'#0b1017');assert.equal(p.text,'#e6edf5');assert.equal(p.accent,'#66e1dc');assert.equal(p.scheme,'dark');
});
test('every theme and accent keeps text and accents readable',()=>{
 for(const theme of Object.keys(S.THEMES))for(const [,accent] of S.ACCENTS){
  const p=S.palette({theme,accent});
  assert.ok(S.contrast(p.text,p.bg)>=4.5,`${theme} text`);
  assert.ok(S.contrast(p.accent,p.bg)>=3,`${theme} ${accent} accent`);
  assert.ok(S.contrast(p.onAccent,p.accent)>=4.5,`${theme} ${accent} on-accent`);
  assert.ok(S.contrast(p.warn,p.bg)>=3&&S.contrast(p.danger,p.bg)>=3,`${theme} status colors`);
 }
 assert.equal(S.palette({theme:'light'}).scheme,'light');
});
test('a custom background switches text color when needed',()=>{
 const p=S.palette({theme:'graphite',backgroundColor:'#f5f0e6'});
 assert.equal(p.bg,'#f5f0e6');assert.ok(S.contrast(p.text,p.bg)>=4.5);assert.equal(p.scheme,'light');
 const q=S.palette({theme:'light',backgroundColor:'#101820'});assert.ok(S.contrast(q.text,q.bg)>=4.5);assert.equal(q.scheme,'dark');
});
