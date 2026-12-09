/* Record features use the native vault bridge; documents never enter browser storage. */
(function (root) {
  'use strict';
  var docs=[], ledger=[], source=null, kind='firearms', choices=[], busyEpoch=null, baseline=0;
  var M=root.InventoryModel;
  function esc(value) { return escapeHtml(value); }
  function panel(title,body) { return '<section class="record-feature"><h3>'+title+'</h3>'+body+'</section>'; }
  function sizeLabel(bytes) { return bytes>=1048576?(bytes/1048576).toFixed(1)+' MB':Math.ceil(bytes/1024)+' KB'; }
  function firearmSelect() {
    return '<select id="field-firearmId"><option value="">Unassigned</option>'+records.filter(function(r){return categoryOf(r)==='firearms';}).map(function(r){return '<option value="'+esc(r.id)+'">'+esc(M.firearmName(r))+' · '+esc(r.status)+'</option>';}).join('')+'</select><small class="field-hint">Assigns this entire equipment record. Split grouped accessories into separate records for different firearms.</small>';
  }
  function caliberSelect() {
    choices=M.caliberChoices(records);
    return '<select id="caliber-choice" aria-label="Caliber from ammunition"><option value="">Not specified</option>'+choices.map(function(value,index){return '<option value="catalog:'+index+'">'+esc(value)+'</option>';}).join('')+'<option value="custom">Custom / type manually…</option></select><div id="caliber-custom"><label for="field-caliber">Custom caliber / chambering</label><input id="field-caliber" maxlength="250" type="text"></div><small class="field-hint">Choices come from saved ammunition caliber labels. Custom entries remain available.</small>';
  }
  function syncCaliber() {
    var selected=$('caliber-choice').value;
    $('caliber-custom').hidden=selected!=='custom';
    if(selected==='')$('field-caliber').value='';
    else if(selected.indexOf('catalog:')===0)$('field-caliber').value=choices[Number(selected.slice(8))]||'';
  }
  function render() {
    var html='', assigned=source&&kind==='firearms'?M.linkedEquipment(records,source.id):[];
    if(kind==='firearms') {
      html+=panel('Linked equipment <span>'+assigned.length+'</span>',assigned.length?'<ul class="feature-list">'+assigned.map(function(r){return '<li><strong>'+esc(M.firearmName(r))+'</strong><small>'+esc(categories[categoryOf(r)].label)+' · '+esc(r.type)+' · '+esc(r.status)+(categoryOf(r)==='accessories'?' · '+esc(r.quantity)+' units':'')+'</small></li>';}).join('')+'</ul><p class="feature-hint">Change assignments from the equipment’s Optics or Accessories record.</p>':'<p class="feature-hint">Assign optics and accessories to this firearm from their equipment records. Save a new firearm before assigning equipment.</p>');
    }
    if(['optics','accessories'].includes(kind)) {
      var history=source&&source.assignmentHistory||[];
      html+=panel('Assignment history',history.length?'<ul class="feature-list">'+history.slice().reverse().map(function(entry){return '<li><strong>'+esc(entry.firearmLabel)+'</strong><small>'+esc(new Date(entry.changedAt).toLocaleString())+'</small></li>';}).join('')+'</ul>':'<p class="feature-hint">Assignment changes are recorded automatically when you save.</p>');
    }
    if(kind==='ammunition') {
      if(!source)html+=panel('Ammo transactions','<p class="feature-hint">Enter this lot’s opening quantity above, then save it. After that, use purchases, usage, and counted adjustments to update its balance.</p>');
      else {
        var count=0, rows=ledger.map(function(tx){count+=tx.delta;return '<tr><td>'+esc(tx.occurredOn)+'</td><td>'+esc(tx.kind)+'</td><td>'+esc((tx.delta>0?'+':'')+tx.delta)+'</td><td>'+esc(count)+'</td><td>'+esc(tx.note||'—')+'</td></tr>';}).reverse().join('');
        html+=panel('Ammo transactions <span>'+esc(M.balance(ledger))+' rounds</span>',
          '<div class="transaction-entry"><div class="field"><label for="tx-kind">Transaction</label><select id="tx-kind"><option value="purchase">Purchase / receive</option><option value="usage">Use / remove</option><option value="adjustment">Count adjustment</option></select></div><div class="field"><label id="tx-amount-label" for="tx-amount">Rounds</label><input id="tx-amount" type="number" min="1" max="1000000000" step="1"></div><div class="field"><label for="tx-date">Date</label><input id="tx-date" type="date" value="'+M.today()+'"></div><div class="field"><label for="tx-note">Note / reason</label><input id="tx-note" maxlength="1000" placeholder="Optional"></div></div><p id="transaction-error" class="error-message" role="alert" hidden></p><button class="button" type="button" data-feature-action="transaction">Add to history</button>'+(ledger.length>baseline?'<button class="button" type="button" data-feature-action="undo-transaction">Undo pending transaction</button>':'')+'<p class="feature-hint">Add a transaction, then save the record. Count adjustments use the actual rounds counted. Existing history is retained; correct mistakes with a new adjustment.</p><div class="ledger-scroll"><table class="ledger"><thead><tr><th>Date</th><th>Type</th><th>Change</th><th>Balance</th><th>Note</th></tr></thead><tbody>'+rows+'</tbody></table></div>');
      }
    }
    html+=panel('Documents <span>'+docs.length+' / 20</span>',
      '<p class="feature-hint">PDF, PNG, JPEG, UTF-8 text, or DOCX · 8 MB each · 20 per record. Encrypted with your record and included in backups. Original files stay in place.</p><button class="button" id="attach-document" type="button" data-feature-action="attach" '+(busyEpoch===formEpoch||docs.length>=20?'disabled':'')+'>'+(busyEpoch===formEpoch?'Reading document…':'Attach document')+'</button>'+
      (docs.length?'<ul class="document-list">'+docs.map(function(doc){var persisted=source&&(source.documents||[]).some(function(d){return d.id===doc.id;});return '<li><div><strong>'+esc(doc.name)+'</strong><small>'+sizeLabel(doc.size)+(persisted?'':' · save record to store')+'</small></div><div class="document-actions">'+(persisted?'<button class="text-button" type="button" data-feature-action="export" data-document-id="'+esc(doc.id)+'">Export decrypted copy</button>':'')+'<button class="text-button danger" type="button" data-feature-action="remove" data-document-id="'+esc(doc.id)+'">Remove</button></div></li>';}).join('')+'</ul>':'<p class="feature-hint">No documents attached.</p>'));
    $('featurePanels').innerHTML=html;
  }
  function open(record,category) {
    source=record||null;kind=category;docs=(record&&record.documents||[]).slice();ledger=[];busyEpoch=null;baseline=0;
    if(category==='ammunition'&&record) {
      ledger=(record.transactions||[M.opening(record.quantity)]).slice();baseline=ledger.length;
      $('field-quantity').readOnly=true;$('field-quantity').value=String(M.balance(ledger));$('field-quantity').title='Use the transaction history below to change this quantity.';
    }
    if(category==='firearms') {
      var value=$('field-caliber').value,index=choices.findIndex(function(c){return M.caliberKey(c)===M.caliberKey(value);});
      $('caliber-choice').value=value?(index>=0?'catalog:'+index:'custom'):(choices.length?'':'custom');
      $('caliber-custom').hidden=$('caliber-choice').value!=='custom';
    }
    render();
  }
  function clear() {docs=[];ledger=[];source=null;choices=[];busyEpoch=null;baseline=0;$('featurePanels').innerHTML='';}
  function capture(record) {
    if(docs.length)record.documents=docs.slice();else delete record.documents;
    if(kind==='ammunition') {
      record.transactions=source?ledger.slice():[M.opening(record.quantity)];
      record.quantity=String(M.balance(record.transactions));
    }
    return record;
  }
  $('fieldSections').addEventListener('change',function(event){if(event.target.id==='caliber-choice')syncCaliber();});
  $('featurePanels').addEventListener('change',function(event){
    if(event.target.id==='tx-kind'){$('tx-amount-label').textContent=event.target.value==='adjustment'?'Counted rounds':'Rounds';$('tx-amount').min=event.target.value==='adjustment'?'0':'1';}
  });
  $('featurePanels').addEventListener('click',async function(event){
    var button=event.target.closest('[data-feature-action]');if(!button||!vaultReady)return;
    var action=button.dataset.featureAction,epoch=formEpoch,vault=vaultEpoch;
    if(action==='transaction') {
      try{var tx=M.transaction(ledger,$('tx-kind').value,$('tx-amount').value,$('tx-date').value,$('tx-note').value);ledger=ledger.concat([tx]);recordDirty=true;$('field-quantity').value=String(M.balance(ledger));render();}
      catch(error){$('transaction-error').textContent=error.message;$('transaction-error').hidden=false;}
    } else if(action==='undo-transaction') {
      if(ledger.length>baseline){recordDirty=true;ledger=ledger.slice(0,-1);$('field-quantity').value=String(M.balance(ledger));render();}
    } else if(action==='remove') {
      recordDirty=true;docs=docs.filter(function(d){return d.id!==button.dataset.documentId;});render();
    } else if(action==='attach') {
      if(docs.length>=20||busyEpoch===epoch)return;busyEpoch=epoch;render();
      try{var doc=await window.__TAURI__.core.invoke('pick_document');if(doc&&vaultReady&&epoch===formEpoch&&vault===vaultEpoch){recordDirty=true;docs=docs.concat([doc]);}}
      catch(error){if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch)toast(String(error));}
      finally{if(busyEpoch===epoch){busyEpoch=null;if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch)render();}}
    } else if(action==='export'&&source) {
      var doc=docs.find(function(d){return d.id===button.dataset.documentId;});if(!doc)return;
      if(!confirm('Export a decrypted copy of "'+doc.name+'"? The exported file will not be encrypted.'))return;
      try{if(await window.__TAURI__.core.invoke('export_document',{recordId:source.id,documentId:doc.id}))if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch)toast('Decrypted document exported to your selected location.');}
      catch(error){if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch)toast(String(error));}
    }
  });
  root.RecordFeatures={open:open,clear:clear,capture:capture,firearmSelect:firearmSelect,caliberSelect:caliberSelect,syncCaliber:syncCaliber};
})(globalThis);
