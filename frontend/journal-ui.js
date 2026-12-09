/* Read-only collection details, compact inventory, and encrypted journal workflows. */
(function(){
'use strict';
const M=InventoryModel,esc=escapeHtml;
let detailId=null,tab='Overview',detailEpoch=0,table=false,journal=false,page=0;
let dirty=false,busy=false,epoch=0,docs=[],source=[],eventId='',kind='range';
const dialog=(id,title,body)=>`<dialog id="${id}" aria-labelledby="${id}Title"><div class="dialog-heading"><h2 id="${id}Title">${title}</h2><button class="close" data-close="${id}" aria-label="Close">×</button></div>${body}</dialog>`;
document.body.insertAdjacentHTML('beforeend',dialog('detailDialog','Record','<div class="form-body" id="detailBody"></div>')+dialog('eventDialog','Journal event','<form id="eventForm"><div class="form-body" id="eventBody"></div><div class="dialog-footer"><button class="button" type="button" id="attachEvent">Attach document</button><button class="button primary" id="eventSubmit">Save event</button></div></form>')+dialog('shortcutsDialog','Keyboard shortcuts','<div class="form-body"><p>Ctrl+K: Search inventory<br>Ctrl+N: Add record<br>Ctrl+S: Save active form<br>Ctrl+,: Open settings<br>Escape: Close current dialog</p></div>'));
document.querySelector('main').insertAdjacentHTML('beforeend','<section id="journalPage" class="content" hidden><div class="page-heading"><div><div class="eyebrow">COLLECTION JOURNAL</div><h1>Activity</h1><p>Range visits, maintenance, and their history.</p></div><div class="event-actions"><button class="button primary" id="newRange">Log range visit</button><button class="button" id="newMaintenance">Log maintenance</button></div></div><div id="reminders"></div><div id="journalList"></div><div class="card-pages"><button class="button" id="journalPrevious">Previous</button><span id="journalPageInfo"></span><button class="button" id="journalNext">Next</button></div></section>');
const events=()=>records.filter(r=>categoryOf(r)==='journal');
const name=r=>M.firearmName(r);
const usage=id=>events().reduce((sum,r)=>sum+(r.event.entries||[]).filter(u=>u.firearmId===id).reduce((n,u)=>n+u.rounds*(r.event.kind==='reversal'?-1:1),0),0);
const summary=r=>r.event.kind==='maintenance'?`${r.event.service} · ${r.event.firearmLabel}`:`${r.event.kind==='reversal'?'Reversed visit':'Range visit'} · ${r.event.entries.reduce((n,u)=>n+u.rounds,0)} rounds`;
const ordered=items=>items.slice().sort((a,b)=>b.event.date.localeCompare(a.event.date)||b.createdAt-a.createdAt);
function due(r){const e=r.event,n=Math.max(0,usage(e.firearmId)-e.baseline);return (e.dueDate&&e.dueDate<=M.today())||(e.interval&&n>=e.interval)?'Due':e.dueDate||e.interval?'Scheduled':'';}
function eventRows(items){return items.map(r=>`<button class="journal-row" data-detail="${esc(r.id)}"><span>${esc(r.event.date)}</span><strong>${esc(summary(r))}</strong><span>View event →</span></button>`).join('')||'<p>No activity recorded yet.</p>';}
function renderJournal(){
 const list=ordered(events());page=Math.min(page,Math.max(0,Math.ceil(list.length/50)-1));$('journalList').innerHTML=eventRows(list.slice(page*50,page*50+50));
 const latest=new Map();ordered(events().filter(r=>r.event.kind==='maintenance')).reverse().forEach(r=>latest.set(r.event.firearmId+'|'+r.event.service,r));
 $('reminders').innerHTML=[...latest.values()].filter(r=>due(r)).map(r=>`<button class="reminder" data-detail="${esc(r.id)}"><strong>${esc(due(r))} · ${esc(r.event.service)}</strong> ${esc(r.event.firearmLabel)}${r.event.dueDate?` · ${esc(r.event.dueDate)}`:''}${r.event.interval?` · ${Math.max(0,usage(r.event.firearmId)-r.event.baseline)} / ${r.event.interval} recorded rounds`:''}</button>`).join('');
 $('journalPrevious').disabled=page===0;$('journalNext').disabled=(page+1)*50>=list.length;$('journalPageInfo').textContent=list.length?`${page+1} / ${Math.ceil(list.length/50)}`:'0 events';
}
function closeEvent(force=false){if(!$('eventDialog').open)return true;if(busy&&!force)return false;if(!force&&dirty&&!confirm('Discard unsaved journal changes?'))return false;$('eventDialog').close();clearEvent();return true;}
function clearEvent(){epoch++;docs=[];source=[];dirty=false;$('eventBody').innerHTML='';}
function navigate(){if(!closeEvent())return false;$('detailDialog').close();journal=false;$('journalPage').hidden=true;document.querySelector('main>.content').hidden=false;$('journalNav').classList.remove('active');return true;}
function showJournal(){if(!vaultReady)return;if($('recordDialog').open&&!closeRecord())return;if(!closeEvent())return;$('detailDialog').close();journal=true;$('categoryBreadcrumb').textContent='Activity';document.querySelector('main>.content').hidden=true;$('journalPage').hidden=false;Object.values(categories).forEach(c=>$(c.nav).classList.remove('active'));$('journalNav').classList.add('active');renderJournal();}
function renderTable(visible){
 $('cards').hidden=table;$('tableWrap').hidden=!table;
 const quantities=['ammunition','accessories'].includes(currentCategory);
 $('tableWrap').innerHTML=table&&visible.length?`<table class="inventory-table"><thead><tr><th>Record</th><th>Type</th><th>Status</th><th>${quantities?'Quantity':'Serial number'}</th><th>Location</th><th>Value</th></tr></thead><tbody>${visible.map(r=>`<tr><td><button class="text-button" data-detail="${esc(r.id)}">${esc(name(r))}</button></td><td>${esc(r.type)}</td><td>${esc(r.status)}</td><td>${quantities?quantityOf(r):privateMode?'••••••':esc(r.serial||'—')}</td><td>${privateMode?'••••••':esc(r.location||'—')}</td><td>${privateMode?'••••':money(r.value)}</td></tr>`).join('')}</tbody></table>`:'';
 if(journal)renderJournal();
}
function documentList(r){return (r.documents||[]).map(d=>`<div class="document-row"><strong>${esc(d.name)}</strong><button class="button" data-export="${esc(d.id)}">Export decrypted copy</button></div>`).join('')||'<p>No documents attached.</p>';}
function detail(id){if(!vaultReady||!records.some(r=>r.id===id))return;if($('recordDialog').open&&!closeRecord())return;if(!closeEvent())return;detailId=id;tab='Overview';paintDetail();if(!$('detailDialog').open)$('detailDialog').showModal();}
function paintDetail(){
 const r=records.find(r=>r.id===detailId);if(!r)return;const stamp=++detailEpoch,ve=vaultEpoch;
 $('detailDialogTitle').textContent=categoryOf(r)==='journal'?summary(r):name(r);
 let html='';
 if(categoryOf(r)==='journal'){
  const e=r.event;html=`<p>${esc(e.date)} · ${privateMode&&e.location?'••••••':esc(e.location)}</p><p class="notes">${esc(e.notes)}</p>`;
  if(e.kind==='maintenance')html+=`<dl class="detail-fields"><div><dt>Firearm</dt><dd>${esc(e.firearmLabel)}</dd></div><div><dt>Next due date</dt><dd>${esc(e.dueDate||'Not set')}</dd></div><div><dt>Recorded-round interval</dt><dd>${e.interval||'Not set'} · baseline ${e.baseline}</dd></div></dl>`;
  else html+=`<ul class="feature-list">${e.entries.map(u=>`<li><strong>${esc(u.firearmLabel)} · ${u.rounds} rounds</strong><small>${esc(u.ammoLabel)}</small></li>`).join('')}</ul><p>${e.kind==='reversal'?`Reverses visit ${esc(e.reverses)}`:'Reverse a visit to return its rounds, then log a replacement to correct it.'}</p>${e.kind==='range'&&!events().some(x=>x.event.reverses===r.id)?'<button class="button" id="reverseVisit">Reverse this visit</button>':''}`;
  html+=`<h3>Documents</h3>${documentList(r)}`;
 }else{
  html=`<div class="detail-actions"><button class="button primary" id="editDetail">Edit record</button>${categoryOf(r)==='firearms'?'<button class="button" id="detailRange">Log range visit</button><button class="button" id="detailMaintenance">Log maintenance</button>':''}</div><div class="detail-tabs" role="tablist" aria-label="Record sections">${['Overview','Equipment','Activity','Documents'].map(t=>`<button class="button ${tab===t?'primary':'subtle'}" role="tab" aria-selected="${tab===t}" tabindex="${tab===t?0:-1}" data-tab="${t}">${t}</button>`).join('')}</div><section role="tabpanel" aria-label="${tab}">`;
  if(tab==='Overview'){
   if(r.photo)html+='<img id="detailPhoto" class="detail-photo" alt="Record cover" hidden>';
   if(categoryOf(r)==='firearms'){
    const recent=ordered(events().filter(x=>x.event.firearmId===r.id&&x.event.kind==='maintenance'))[0];
    html+=`<div class="usage-summary"><strong>${usage(r.id).toLocaleString()} recorded rounds</strong><small>From journal visits · lifetime usage may be higher</small>${recent?`<small>Last maintenance: ${esc(recent.event.service)} · ${esc(recent.event.date)}</small>`:''}</div>`;
   }
   html+='<dl class="detail-fields">'+categories[categoryOf(r)].sections.flatMap(([,fields])=>fields).filter(([key])=>r[key]&&key!=='firearmId').map(([key,label])=>`<div><dt>${esc(label)}</dt><dd>${privateMode&&['serial','location','price','value','fees','insurance','source'].includes(key)?'••••••':esc(r[key])}</dd></div>`).join('')+'</dl>';
  }
  if(tab==='Equipment'){
   if(categoryOf(r)==='firearms')html+=M.linkedEquipment(records,r.id).map(x=>`<button class="journal-row" data-detail="${esc(x.id)}"><strong>${esc(name(x))}</strong><span>${esc(x.type)} · ${esc(x.status)}</span></button>`).join('')||'<p>No equipment assigned. Assign items from their equipment records.</p>';
   else {const assigned=records.find(x=>x.id===r.firearmId);html+=`<p>Assigned to: ${assigned?esc(name(assigned)):'Unassigned'}</p><ul class="feature-list">${(r.assignmentHistory||[]).slice().reverse().map(x=>`<li>${esc(x.firearmLabel)}<small>${esc(new Date(x.changedAt).toLocaleString())}</small></li>`).join('')}</ul>`;}
  }
  if(tab==='Activity')html+=categoryOf(r)==='firearms'?eventRows(ordered(events().filter(x=>x.event.firearmId===r.id||x.event.entries.some(u=>u.firearmId===r.id))).slice(0,50)):categoryOf(r)==='ammunition'?'<ul class="feature-list">'+(r.transactions||[]).slice().reverse().slice(0,50).map(x=>`<li>${esc(x.occurredOn)} · ${esc(x.kind)} · ${x.delta>0?'+':''}${x.delta}<small>${esc(x.note)}</small></li>`).join('')+'</ul>':'<p>Assignment changes appear in Equipment.</p>';
  if(tab==='Documents')html+=documentList(r);html+='</section>';
 }
 $('detailBody').innerHTML=html;
 if($('detailPhoto')){if(validPhoto(r.photo)){$('detailPhoto').src=r.photo;$('detailPhoto').hidden=false;}else loadPhoto(r).then(photo=>{if(vaultReady&&ve===vaultEpoch&&stamp===detailEpoch&&$('detailPhoto')&&validPhoto(photo)){$('detailPhoto').src=photo;$('detailPhoto').hidden=false;}}).catch(error=>{if(ve===vaultEpoch)toast(String(error))});}
}
function field(id,label,input){return `<div class="field"><label${id?` for="${id}"`:''}>${label}</label>${input}</div>`;}
function options(category){return source.filter(r=>categoryOf(r)===category&&['Owned','Loaned'].includes(r.status)).map(r=>`<option value="${esc(r.id)}">${esc(name(r))}${category==='ammunition'?` · ${quantityOf(r)} rounds`:''}</option>`).join('');}
function usageRow(){return `<div class="usage-row">${field('','Firearm','<select class="usage-firearm" aria-label="Firearm" required><option value="">Choose firearm</option>'+options('firearms')+'</select>')}${field('','Ammunition lot','<select class="usage-ammo" aria-label="Ammunition lot" required><option value="">Choose lot</option>'+options('ammunition')+'</select>')}${field('','Rounds','<input class="usage-rounds" aria-label="Rounds" type="number" min="1" max="1000000000" step="1" required>')}<button class="button" data-remove-row type="button" aria-label="Remove usage entry">×</button></div>`;}
function rows(){return [...document.querySelectorAll('.usage-row')].map(row=>({firearmId:row.querySelector('.usage-firearm').value,ammoId:row.querySelector('.usage-ammo').value,rounds:M.rounds(row.querySelector('.usage-rounds').value)}));}
function preview(){if(kind!=='range')return;try{const totals=new Map();rows().forEach(u=>{if(u.ammoId)totals.set(u.ammoId,(totals.get(u.ammoId)||0)+u.rounds)});$('usagePreview').textContent=[...totals].map(([id,n])=>{const lot=source.find(r=>r.id===id);return `${name(lot)}: ${quantityOf(lot)} - ${n} = ${quantityOf(lot)-n} rounds`}).join(' · ')||'Deductions appear here before saving.';}catch{$('usagePreview').textContent='Choose items and whole round counts to preview deductions.';}}
function openEvent(nextKind,firearmId=''){
 if(!vaultReady||busy)return;if($('recordDialog').open&&!closeRecord())return;if(!closeEvent())return;$('detailDialog').close();kind=nextKind;eventId=crypto.randomUUID();docs=[];epoch++;source=records.slice();
 $('eventDialogTitle').textContent=kind==='range'?'Log range visit':'Log maintenance';
 $('eventBody').innerHTML=`<div class="fields">${field('eventDate','Date','<input id="eventDate" type="date" required value="'+M.today()+'">')}${kind==='range'?field('eventLocation','Location','<input id="eventLocation" maxlength="1000">'):field('maintenanceFirearm','Firearm','<select id="maintenanceFirearm" required><option value="">Choose firearm</option>'+options('firearms')+'</select>')}</div>`+(kind==='range'?'<p>Select the actual firearm and lot used. Caliber labels do not establish compatibility.</p><div id="usageRows">'+usageRow()+'</div><button type="button" class="button" id="addUsage">Add firearm / lot</button><div class="usage-summary" id="usagePreview" aria-live="polite"></div>':`<div class="fields">${field('maintenanceService','Service','<select id="maintenanceService"><option>Cleaning</option><option>Inspection</option><option>Professional service</option><option>Battery replacement</option></select>')}${field('maintenanceDate','Next due date (optional)','<input id="maintenanceDate" type="date">')}${field('maintenanceInterval','Recorded rounds until reminder (optional)','<input id="maintenanceInterval" type="number" min="1" max="1000000000" step="1">')}</div><p>These are your own reminders, measured from recorded rounds when you save.</p>`)+field('eventNotes','Notes','<textarea id="eventNotes" maxlength="10000"></textarea>')+'<div id="eventDocuments"></div><p class="error-message" role="alert" id="eventError" hidden></p>';
 if(firearmId){if(kind==='range')document.querySelector('.usage-firearm').value=firearmId;else $('maintenanceFirearm').value=firearmId;}
 dirty=false;$('eventSubmit').disabled=false;$('eventDialog').showModal();preview();
}
function renderDocs(){$('eventDocuments').innerHTML=docs.map((d,i)=>`<div class="document-row">${esc(d.name)}<button type="button" class="button" data-remove-doc="${i}">Remove</button></div>`).join('');}
async function submit(e){e.preventDefault();if(busy||!vaultReady||saveInProgress)return;const ve=vaultEpoch,stamp=epoch;
 try{
  const request={id:eventId,kind,date:$('eventDate').value,notes:$('eventNotes').value,documents:docs};
  if(kind==='range'){request.location=$('eventLocation').value;request.entries=rows().map(u=>{const lot=source.find(r=>r.id===u.ammoId);if(!lot||!u.firearmId||u.rounds<1)throw Error('Choose a firearm, lot, and positive count for each entry.');return {...u,expectedQuantity:quantityOf(lot),expectedTransactions:(lot.transactions||[]).length};});if(!request.entries.length)throw Error('Add at least one usage entry.');}
  else Object.assign(request,{firearmId:$('maintenanceFirearm').value,service:$('maintenanceService').value,dueDate:$('maintenanceDate').value,interval:$('maintenanceInterval').value?M.rounds($('maintenanceInterval').value):0});
  busy=true;$('eventSubmit').disabled=true;const result=await window.__TAURI__.core.invoke('journal_event',{request});
  if(!vaultReady||ve!==vaultEpoch||stamp!==epoch)return;records=result.records;dirty=false;closeEvent(true);render();showJournal();toast('Journal event saved.');
 }catch(error){if(ve===vaultEpoch&&stamp===epoch){$('eventError').textContent=String(error);$('eventError').hidden=false;}}finally{busy=false;$('eventSubmit').disabled=false;}
}
async function reverse(){const r=records.find(x=>x.id===detailId);if(!r||busy||saveInProgress||!confirm('Reverse this visit and return its rounds to the original lots? Its history will be retained.'))return;const ve=vaultEpoch;busy=true;try{const result=await window.__TAURI__.core.invoke('journal_event',{request:{id:crypto.randomUUID(),kind:'reversal',date:M.today(),reverses:r.id,notes:'Visit reversed; original history retained.'}});if(vaultReady&&ve===vaultEpoch){records=result.records;$('detailDialog').close();render();showJournal();}}catch(error){if(ve===vaultEpoch)toast(String(error))}finally{busy=false;}}
function clear(){detailEpoch++;detailId=null;['detailDialog','eventDialog','shortcutsDialog'].forEach(id=>{if($(id).open)$(id).close()});$('detailBody').innerHTML='';$('detailDialogTitle').textContent='Record';$('eventDialogTitle').textContent='Journal event';clearEvent();['tableWrap','journalList','reminders'].forEach(id=>$(id).innerHTML='');journal=false;page=0;$('journalPage').hidden=true;document.querySelector('main>.content').hidden=false;$('journalNav').classList.remove('active');$(categories[currentCategory].nav).classList.add('active');$('categoryBreadcrumb').textContent=categories[currentCategory].label;}
$('eventForm').addEventListener('submit',submit);$('eventForm').addEventListener('input',()=>{dirty=true;preview()});$('eventDialog').addEventListener('cancel',e=>{e.preventDefault();closeEvent()});$('eventDialog').addEventListener('close',()=>{if(!$('eventDialog').open)clearEvent()});$('detailDialog').addEventListener('close',()=>{if(!$('detailDialog').open){detailEpoch++;detailId=null;$('detailBody').innerHTML='';}});
$('attachEvent').onclick=async()=>{if(busy||docs.length>=20)return;const stamp=epoch,ve=vaultEpoch;try{const doc=await window.__TAURI__.core.invoke('pick_document');if(doc&&vaultReady&&stamp===epoch&&ve===vaultEpoch){docs.push(doc);dirty=true;renderDocs();}}catch(error){if(ve===vaultEpoch)toast(String(error))}};
document.addEventListener('click',async e=>{
 const b=e.target.closest('button');if(!b)return;
 if(b.dataset.close){if(b.dataset.close==='eventDialog')closeEvent();else $(b.dataset.close).close();}
 if(b.dataset.detail)detail(b.dataset.detail);if(b.dataset.tab){tab=b.dataset.tab;paintDetail();}
 if(b.id==='editDetail'){const id=detailId;$('detailDialog').close();openRecord(id);}
 if(b.id==='detailRange')openEvent('range',detailId);if(b.id==='detailMaintenance')openEvent('maintenance',detailId);if(b.id==='reverseVisit')reverse();
 if(b.id==='addUsage'&&document.querySelectorAll('.usage-row').length<100){$('usageRows').insertAdjacentHTML('beforeend',usageRow());dirty=true;}
 if(b.hasAttribute('data-remove-row')){b.closest('.usage-row').remove();dirty=true;preview();}
 if(b.dataset.removeDoc!==undefined){docs.splice(Number(b.dataset.removeDoc),1);dirty=true;renderDocs();}
 if(b.dataset.export){const r=records.find(x=>x.id===detailId),ve=vaultEpoch;if(!r||!confirm('Export a decrypted copy? The saved file will not be encrypted.'))return;try{await window.__TAURI__.core.invoke('export_document',{recordId:r.id,documentId:b.dataset.export});}catch(error){if(ve===vaultEpoch)toast(String(error))}}
});
$('journalNav').onclick=showJournal;$('newRange').onclick=()=>openEvent('range');$('newMaintenance').onclick=()=>openEvent('maintenance');$('journalPrevious').onclick=()=>{page--;renderJournal()};$('journalNext').onclick=()=>{page++;renderJournal()};
function setView(value){table=value;$('cardsView').setAttribute('aria-pressed',!value);$('tableView').setAttribute('aria-pressed',value);render();}
$('cardsView').onclick=()=>setView(false);$('tableView').onclick=()=>setView(true);$('clearFilters').onclick=()=>{['searchInput','typeFilter','statusFilter'].forEach(id=>$(id).value='');$('sortSelect').value='newest';cardPage=0;render()};$('shortcutHelp').onclick=()=>$('shortcutsDialog').showModal();
document.addEventListener('keydown',e=>{
 if(e.target.dataset.tab&&['ArrowLeft','ArrowRight','Home','End'].includes(e.key)){
  e.preventDefault();const tabs=['Overview','Equipment','Activity','Documents'],i=tabs.indexOf(tab);
  tab=e.key==='Home'?tabs[0]:e.key==='End'?tabs[3]:tabs[(i+(e.key==='ArrowRight'?1:3))%4];paintDetail();document.querySelector('[data-tab="'+tab+'"]').focus();return;
 }
 if(!vaultReady||!e.ctrlKey||e.altKey||e.metaKey)return;const key=e.key.toLowerCase();if(key==='s'){if($('eventDialog').open){e.preventDefault();$('eventForm').requestSubmit()}else if($('recordDialog').open){e.preventDefault();$('recordForm').requestSubmit()}}else if(key==='k'&&!document.querySelector('dialog[open]')){e.preventDefault();if(journal)selectCategory(currentCategory);$('searchInput').focus()}else if(key==='n'&&!document.querySelector('dialog[open]')){e.preventDefault();openRecord()}});
window.JournalUI={navigate,renderTable,detail,clear,tableMode:()=>table,setView,show:showJournal};
})();
