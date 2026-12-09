const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const fs=require('node:fs');
const path=require('node:path');
function harness(){
 const elements=new Map(),listeners=new Map(),classes=new Set(['locked']);
 function el(id){
  if(!elements.has(id))elements.set(id,{value:'',hidden:false,checked:false,disabled:id==='finishSetup',textContent:'',innerHTML:'',open:false,classList:{toggle(){}},dataset:{},addEventListener(event,callback){if(event==='close')this.onClose=callback;else this[event]=callback},setAttribute(){},focus(){},querySelector(selector){return el(id+selector)},reset(){for(const [key,item] of elements){if((id==='recordForm'&&key.startsWith('field-'))||(id==='securityForm'&&['oldPassphrase','changedPassphrase','changedConfirm'].includes(key)))item.value=''}},showModal(){this.open=true},close(){this.open=false;this.onClose?.()}});
  return elements.get(id);
 }
 const calls=[];let onNative=async(command)=>{if(command==='vault_status')return{exists:false,vaultPath:'test/vault.armory'};if(command==='create_vault')return{inventory:{records:[]},recoveryKey:'ARMORY-test-key'};};
 const context=vm.createContext({document:{getElementById:el,body:{classList:{add:v=>classes.add(v),remove:v=>classes.delete(v)}},addEventListener(){}},window:{__TAURI__:{core:{invoke:async(command,args)=>{calls.push({command,args});return onNative(command,args)}},event:{listen:async(name,callback)=>listeners.set(name,callback)}}},crypto:require('node:crypto').webcrypto,Intl,Date,setTimeout:()=>0,setInterval:()=>0,clearTimeout(){},confirm:()=>true});
 for(const file of ['domain.js','app.js','record-features.js','vault.js'])vm.runInContext(fs.readFileSync(path.join(__dirname,'../frontend',file),'utf8'),context);
 return{el,context,calls,listeners,classes,setNative:fn=>onNative=fn,run:code=>vm.runInContext(code,context)};
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
test('setup requires recovery acknowledgment; locking clears sensitive UI',async()=>{
 const h=harness();await flush();assert.equal(h.el('gateTitle').textContent,'Create your private vault');
 h.el('newPassphrase').value='a unique testing passphrase';h.el('confirmPassphrase').value='a unique testing passphrase';
 await h.el('vaultForm').onsubmit({preventDefault(){}});
 assert.equal(h.el('recoveryOutput').value,'ARMORY-test-key');assert.ok(h.classes.has('locked'));assert.ok(h.el('finishSetup').disabled);
 h.el('recoverySaved').checked=true;h.el('recoverySaved').onchange();h.el('finishSetup').onclick();assert.ok(!h.classes.has('locked'));assert.equal(h.el('recoveryOutput').value,'');
 h.run("records=[{id:'test',make:'Example',model:'Test',serial:'00123',type:'Rifle',status:'Owned',location:'Private safe',photo:''}]; render(); openRecord('test');");
 assert.match(h.el('cards').innerHTML,/00123/);h.run('clearPrivate()');assert.equal(h.el('cards').innerHTML,'');assert.equal(h.el('field-serial').value,'');assert.equal(h.el('photoPreview').src,'');assert.ok(h.classes.has('locked'));assert.equal(h.el('recordDialog').open,false);
});
test('native save failure preserves visible inventory and stale save cannot reveal records',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[]})");
 h.setNative(async()=>{throw Error('disk full')});assert.equal(await h.run("save([{id:'1',make:'Example',model:'Test'}])"),false);assert.equal(h.run('records.length'),0);
 let finish;h.setNative(()=>new Promise(resolve=>finish=resolve));const pending=h.run("save([{id:'2',make:'Private',model:'Test'}])");h.run('clearPrivate()');finish();assert.equal(await pending,false);assert.equal(h.run('records.length'),0);assert.equal(h.el('cards').innerHTML,'');
});
test('HTML in imported labels is escaped and backup calls native encrypted exporter',async()=>{
 const h=harness();await flush();h.run(`enterInventory({records:[{id:'test',make:'<img onerror=alert(1)>',model:'<script>',status:'Owned',type:'Rifle',photo:''}]})`);
 assert.ok(!h.el('cards').innerHTML.includes('<script>'));assert.match(h.el('cards').innerHTML,/&lt;script&gt;/);
 h.setNative(async()=>true);await h.el('exportButton').onclick();assert.equal(h.calls.at(-1).command,'export_backup');assert.equal(h.calls.at(-1).args,undefined);
});
test('frontend has no browser persistence, plaintext backup export, or remote fonts',()=>{
 for(const file of ['app.js','vault.js'])assert.doesNotMatch(fs.readFileSync(path.join(__dirname,'../frontend',file),'utf8'),/localStorage|sessionStorage|indexedDB|new Blob/);
 assert.doesNotMatch(fs.readFileSync(path.join(__dirname,'../frontend/styles.css'),'utf8'),/@import|https?:\/\//);
});

test('category navigation separates records, counts, filters and statistics',async()=>{
 const h=harness();await flush();h.run(`enterInventory({records:[
 {id:'legacy',make:'Legacy',model:'Firearm',type:'Rifle',status:'Owned',value:'200',serial:'00123'},
 {id:'ammo',category:'ammunition',make:'AmmoBrand',model:'Target load',type:'Rimfire',caliber:'.22 LR',quantity:'500',status:'Owned',value:'40'},
 {id:'optic',category:'optics',make:'OpticBrand',model:'Scope',type:'Rifle scope',magnification:'1–6×',reticle:'Test reticle',status:'Owned',value:'300'},
 {id:'gear',category:'accessories',make:'GearBrand',model:'Magazines',type:'Magazine',quantity:'3',compatibleWith:'Example rifle',status:'Owned',value:'60'}]})`);
 assert.match(h.el('cards').innerHTML,/00123/);assert.doesNotMatch(h.el('cards').innerHTML,/Target load|Scope|Magazines/);
 for(const id of ['navCount','ammunitionCount','opticsCount','accessoriesCount'])assert.equal(h.el(id).textContent,1);
 h.el('ammunitionNav').onclick();assert.equal(h.el('categoryTitle').textContent,'Ammunition');assert.equal(h.el('ownedStat').textContent,'500');assert.equal(h.el('valueStat').textContent,'$40');assert.match(h.el('cards').innerHTML,/Target load/);assert.doesNotMatch(h.el('cards').innerHTML,/00123|Scope/);
 h.el('searchInput').value='not found';h.el('searchInput').input();assert.equal(h.el('resultCount').textContent,0);
 h.el('opticsNav').onclick();assert.equal(h.el('searchInput').value,'');assert.match(h.el('typeFilter').innerHTML,/Red dot/);assert.match(h.el('cards').innerHTML,/Test reticle/);
 h.el('accessoriesNav').onclick();assert.equal(h.el('ownedStat').textContent,'3');assert.match(h.el('cards').innerHTML,/Example rifle/);
 h.run('clearPrivate()');assert.equal(h.el('cards').innerHTML,'');assert.equal(h.el('ammunitionCount').textContent,0);assert.equal(h.el('opticsCount').textContent,0);
});
test('saving, editing and deleting category records preserves unrelated categories',async()=>{
 const h=harness();await flush();h.run(`enterInventory({records:[{id:'legacy',make:'Legacy',model:'Keep me',type:'Rifle',status:'Owned',serial:'00001'}]});selectCategory('ammunition');openRecord();`);
 h.el('field-make').value='Example';h.el('field-model').value='Target load';h.el('field-quantity').value='100';
 await h.el('recordForm').submit({preventDefault(){}});
 assert.equal(h.run('records.length'),2);assert.equal(h.run("records.find(r=>r.id==='legacy').serial"),'00001');
 const saved=h.calls.findLast(call=>call.command==='save_inventory').args.inventory.records;assert.equal(saved.length,2);assert.equal(saved.find(r=>r.category==='ammunition').quantity,'100');assert.ok(!('barrel' in saved[0]));
 h.run("openRecord(records.find(r=>r.category==='ammunition').id)");h.el('tx-kind').value='usage';h.el('tx-amount').value='25';h.el('tx-date').value='2026-10-28';h.el('tx-note').value='Synthetic usage';await h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'transaction'}}}}});await h.el('recordForm').submit({preventDefault(){}});assert.equal(h.el('ownedStat').textContent,'75');
 h.run("openRecord(records.find(r=>r.category==='ammunition').id)");await h.el('deleteButton').onclick();assert.equal(h.run('records.length'),1);assert.equal(h.run('records[0].id'),'legacy');
});
test('each add form uses fields and defaults appropriate to its category',async()=>{
 const h=harness();await flush();h.run('enterInventory({records:[]});selectCategory("optics");openRecord()');assert.match(h.el('fieldSections').innerHTML,/Magnification|Reticle|Objective diameter/);assert.doesNotMatch(h.el('fieldSections').innerHTML,/Barrel length/);assert.equal(h.el('dialogTitle').textContent,'Add optic');
 h.run('selectCategory("accessories");openRecord()');assert.equal(h.el('field-quantity').value,'1');assert.match(h.el('fieldSections').innerHTML,/Compatible with/);
 h.run('selectCategory("ammunition");openRecord()');assert.equal(h.el('field-quantity').value,'0');assert.match(h.el('fieldSections').innerHTML,/Lot number|Rounds per box/);
 h.run('selectCategory("firearms");openRecord()');assert.match(h.el('fieldSections').innerHTML,/Barrel length/);assert.doesNotMatch(h.el('fieldSections').innerHTML,/Rounds per box/);
});
test('category searches treat imported labels as text',async()=>{
 const h=harness();await flush();h.run(`enterInventory({records:[{id:'ammo',category:'ammunition',make:'<script>',model:'Load',type:'Rifle',quantity:'0',lotNumber:'LOT-009',projectile:'<img onerror=alert(1)>',status:'Owned'}]});selectCategory('ammunition');`);
 assert.match(h.el('cards').innerHTML,/&lt;img/);assert.doesNotMatch(h.el('cards').innerHTML,/<script>|<img onerror/);
 h.el('searchInput').value='LOT-009';h.el('searchInput').input();assert.equal(h.el('resultCount').textContent,1);h.el('typeFilter').value='Shotgun';h.el('typeFilter').input();assert.equal(h.el('resultCount').textContent,0);
});

test('firearm caliber picker supports stored ammo labels and preserved custom values',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[{id:'ammo',category:'ammunition',make:'Example',model:'Lot',type:'Rifle',status:'Owned',quantity:'10',caliber:'.223 / 5.56'}]});selectCategory('firearms');openRecord()");
 assert.match(h.el('fieldSections').innerHTML,/Caliber from ammunition/);assert.match(h.el('fieldSections').innerHTML,/\.223 \/ 5\.56/);
 h.el('caliber-choice').value='catalog:0';h.run('RecordFeatures.syncCaliber()');assert.equal(h.el('field-caliber').value,'.223 / 5.56');assert.equal(h.el('caliber-custom').hidden,true);
 h.el('caliber-choice').value='custom';h.run('RecordFeatures.syncCaliber()');h.el('field-caliber').value='.300 BLK';h.el('field-make').value='Example';h.el('field-model').value='Custom';
 await h.el('recordForm').submit({preventDefault(){}});assert.equal(h.run("records.find(r=>r.category==='firearms').caliber"),'.300 BLK');
 h.run("openRecord(records.find(r=>r.category==='firearms').id)");assert.equal(h.el('caliber-choice').value,'custom');assert.equal(h.el('field-caliber').value,'.300 BLK');
});
test('equipment assignment selects real firearm IDs and accepts backend-normalized history',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[{id:'firearm',make:'Example',model:'Legacy',type:'Rifle',status:'Owned'}]});selectCategory('optics');openRecord()");
 assert.match(h.el('fieldSections').innerHTML,/Example Legacy/);assert.match(h.el('fieldSections').innerHTML,/value="firearm"/);
 h.el('field-make').value='Example';h.el('field-model').value='Scope';h.el('field-firearmId').value='firearm';
 h.setNative(async(command,args)=>command==='save_inventory'?{records:args.inventory.records.map(r=>r.category==='optics'?{...r,assignmentHistory:[{firearmId:'firearm',firearmLabel:'Example Legacy',changedAt:1}]}:r)}:undefined);
 await h.el('recordForm').submit({preventDefault(){}});assert.equal(h.run("records.find(r=>r.category==='optics').firearmId"),'firearm');assert.equal(h.run("records.find(r=>r.category==='optics').assignmentHistory.length"),1);
 h.run("selectCategory('firearms');openRecord('firearm')");assert.match(h.el('featurePanels').innerHTML,/Example Scope/);
 h.run('clearPrivate()');assert.equal(h.el('featurePanels').innerHTML,'');assert.equal(h.el('fieldSections').innerHTML,'');
});
test('document drafts enter only the encrypted save payload and export passes IDs only',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[]});openRecord()");
 h.el('field-make').value='Example';h.el('field-model').value='With receipt';
 const document={id:'doc1',name:'receipt.txt',mediaType:'text/plain',size:9,data:'c3ludGhldGlj',addedAt:1};
 h.setNative(async(command,args)=>command==='pick_document'?document:command==='save_inventory'?args.inventory:command==='export_document'?true:undefined);
 await h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'attach'}}}}});
 assert.match(h.el('featurePanels').innerHTML,/receipt\.txt/);assert.ok(!h.el('featurePanels').innerHTML.includes(document.data));
 await h.el('recordForm').submit({preventDefault(){}});const save=h.calls.findLast(c=>c.command==='save_inventory');assert.equal(save.args.inventory.records[0].documents[0].data,document.data);
 h.run('openRecord(records[0].id)');
 await h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'export',documentId:'doc1'}}}}});
 const exported=h.calls.findLast(c=>c.command==='export_document');assert.equal(exported.args.documentId,'doc1');assert.ok(!('data' in exported.args));assert.ok(!('path' in exported.args));
});
test('a document picker completing after lock cannot restore document data to the UI',async()=>{
 const h=harness();await flush();h.run('enterInventory({records:[]});openRecord()');
 let finish;h.setNative(()=>new Promise(resolve=>finish=resolve));
 const pending=h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'attach'}}}}});
 h.run('clearPrivate()');finish({id:'doc',name:'private-receipt.txt',mediaType:'text/plain',size:9,data:'c3ludGhldGlj',addedAt:1});await pending;
 assert.equal(h.el('featurePanels').innerHTML,'');assert.equal(h.el('fieldSections').innerHTML,'');assert.ok(!h.run("JSON.stringify(RecordFeatures.capture({}))").includes('private-receipt'));
});

test('undo removes only unsaved ammunition transactions',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[{id:'lot',category:'ammunition',make:'Example',model:'Lot',type:'Rifle',status:'Owned',quantity:'100',transactions:[{id:'opening',kind:'opening',delta:100,occurredOn:'2026-10-28',note:'Opening',createdAt:1}]}]});selectCategory('ammunition');openRecord('lot')");
 h.el('tx-kind').value='usage';h.el('tx-amount').value='20';h.el('tx-date').value='2026-10-28';h.el('tx-note').value='Test';
 await h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'transaction'}}}}});
 assert.equal(h.el('field-quantity').value,'80');assert.match(h.el('featurePanels').innerHTML,/Undo pending transaction/);
 await h.el('featurePanels').click({target:{closest(){return {dataset:{featureAction:'undo-transaction'}}}}});
 assert.equal(h.el('field-quantity').value,'100');await h.el('recordForm').submit({preventDefault(){}});
 assert.equal(h.run("records[0].transactions.length"),1);assert.equal(h.run("records[0].transactions[0].id"),'opening');
});

test('card pages bound rendered items and filters reset pagination',async()=>{
 const h=harness();await flush();h.run(`enterInventory({records:Array.from({length:121},(_,i)=>({id:'f'+i,make:'Synthetic',model:'Item '+i,type:'Rifle',status:'Owned',createdAt:1000-i}))})`);
 assert.equal((h.el('cards').innerHTML.match(/<article /g)||[]).length,50);assert.equal(h.el('resultCount').textContent,121);assert.equal(h.el('pageInfo').textContent,'Page 1 of 3');h.el('nextPage').onclick();assert.equal(h.el('pageInfo').textContent,'Page 2 of 3');h.el('nextPage').onclick();assert.equal((h.el('cards').innerHTML.match(/<article /g)||[]).length,21);h.el('searchInput').value='Item 120';h.el('searchInput').input();assert.equal(h.el('pageInfo').textContent,'Page 1 of 1');assert.equal((h.el('cards').innerHTML.match(/<article /g)||[]).length,1);
});
test('a photo completing after lock cannot restore sensitive image data',async()=>{
 const h=harness();await flush();let finish;h.setNative(command=>command==='load_photo'?new Promise(resolve=>finish=resolve):undefined);h.run(`enterInventory({records:[{id:'f1',make:'Synthetic',model:'Photo',type:'Rifle',status:'Owned',photo:'armory-photo'}]});openRecord('f1')`);
 assert.equal(h.el('photoPreview').src,'');h.run('clearPrivate()');finish('data:image/png;base64,iVBORw0KGgo=');await flush();assert.equal(h.el('photoPreview').src,'');assert.equal(h.run('photo'),'');
});


test('unsaved record navigation respects discard rejection and locking always clears drafts',async()=>{
 const h=harness();await flush();h.run("enterInventory({records:[]});openRecord();recordDirty=true;confirm=()=>false;");
 h.el('field-make').value='Unsaved brand';assert.equal(h.run('closeRecord()'),false);assert.equal(h.el('recordDialog').open,true);
 h.run("selectCategory('ammunition')");assert.equal(h.run('currentCategory'),'firearms');assert.equal(h.el('field-make').value,'Unsaved brand');
 h.run('clearPrivate()');assert.equal(h.el('recordDialog').open,false);assert.equal(h.el('field-make').value,'');assert.equal(h.run('recordDirty'),false);
});
test('save in flight blocks draft navigation while successful save can force close',async()=>{
 const h=harness();await flush();h.run('enterInventory({records:[]});openRecord();saveInProgress=true;');
 assert.equal(h.run('closeRecord()'),false);assert.equal(h.el('recordDialog').open,true);
 assert.equal(h.run('closeRecord(true)'),true);assert.equal(h.el('recordDialog').open,false);
});
test('editing a record with a stored photo previews it without re-sending the image',async()=>{
 const h=harness();await flush();let loads=0;h.setNative(async(command,args)=>{if(command==='load_photo'){loads++;return 'data:image/png;base64,iVBORw0KGgo='}if(command==='save_inventory')return args.inventory});
 h.run(`enterInventory({records:[{id:'f1',make:'Synthetic',model:'Photo',type:'Rifle',status:'Owned',photo:'armory-photo',createdAt:1,updatedAt:1}]});openRecord('f1')`);await flush();await flush();
 assert.equal(h.el('photoPreview').src,'data:image/png;base64,iVBORw0KGgo=');assert.equal(h.run('photo'),'armory-photo');
 await h.el('recordForm').submit({preventDefault(){}});assert.equal(h.calls.findLast(c=>c.command==='save_inventory').args.inventory.records[0].photo,'armory-photo');
 const before=loads;h.run("openRecord('f1')");await flush();assert.ok(loads>=before);
 h.run('clearPrivate()');assert.equal(h.run('photoCache.size'),0);assert.equal(h.run('photoShown'),'');
});
test('decrypted photos are cached between renders and dropped on lock',async()=>{
 const h=harness();await flush();let loads=0;h.setNative(async command=>{if(command==='load_photo'){loads++;return 'data:image/png;base64,iVBORw0KGgo='}});
 h.run(`enterInventory({records:[{id:'f1',make:'Synthetic',model:'Photo',type:'Rifle',status:'Owned',photo:'armory-photo',createdAt:1,updatedAt:1}]})`);
 await h.run('loadPhoto(records[0])');await h.run('loadPhoto(records[0])');assert.equal(loads,1);assert.equal(h.run('photoCache.size'),1);
 h.run('records[0].updatedAt=2');await h.run('loadPhoto(records[0])');assert.equal(loads,2);
 h.run('clearPrivate()');assert.equal(h.run('photoCache.size'),0);
 let finish;h.setNative(()=>new Promise(resolve=>finish=resolve));h.run(`enterInventory({records:[{id:'f2',make:'S',model:'P',type:'Rifle',status:'Owned',photo:'armory-photo',updatedAt:1}]})`);
 const pending=h.run('loadPhoto(records[0])');h.run('clearPrivate()');finish('data:image/png;base64,iVBORw0KGgo=');await pending;assert.equal(h.run('photoCache.size'),0);
});
test('JSON import keeps activity journal history and sanitizes timestamps',async()=>{
 const h=harness();await flush();h.setNative(async(command,args)=>command==='save_inventory'?args.inventory:undefined);
 const journal={id:'event',category:'journal',make:'Armory',model:'Range visit',type:'Range visit',status:'Archived',event:{id:'event',kind:'range',date:'2026-11-04',entries:[]}};
 h.context.__journal=journal;h.run('enterInventory({records:[__journal]})');
 const file={size:100,text:async()=>JSON.stringify({version:1,records:[{id:'f1',make:'Synthetic',model:'Import',type:'Rifle',status:'Owned',createdAt:-5,updatedAt:1.5}]})};
 await h.el('importFile').onchange({target:{files:[file],value:'x'}});
 const saved=h.calls.findLast(c=>c.command==='save_inventory').args.inventory.records;
 assert.equal(saved.length,2);assert.ok(saved.some(r=>r.id==='event'&&r.category==='journal'));
 const imported=saved.find(r=>r.id==='f1');assert.ok(Number.isSafeInteger(imported.createdAt)&&imported.createdAt>0);assert.ok(Number.isSafeInteger(imported.updatedAt));
});
