let recordDirty=false;
let vaultReady=false, vaultEpoch=0, saveInProgress=false;
let records=[],editingId=null,photo='',photoShown='',privateMode=false,currentCategory='firearms',formCategory='firearms',formEpoch=0;
const $=id=>document.getElementById(id);
const ownershipFields=[['status','Status',['Owned','Loaned','Sold','Archived']],['location','Storage location'],['condition','Condition',['','New','Excellent','Very good','Good','Fair','Poor']],['acquired','Acquisition date','date'],['source','Seller / source'],['price','Purchase price — total (USD)','number'],['fees','Taxes and fees (USD)','number'],['value','Estimated value — total (USD)','number'],['valuationDate','Valuation date','date'],['insurance','Insurance reference']];
const noteFields=[['tags','Tags (comma separated)'],['notes','Notes','textarea']];
const categories={
 firearms:{label:'Firearms',singular:'firearm',nav:'inventoryNav',count:'navCount',description:'Every detail. One place.',total:'Total firearms',owned:'Owned',ownedHint:'In your collection',types:['Handgun','Rifle','Shotgun','Other'],search:'Search brand, model, caliber, or tags…',sections:[
  ['Identification',[['make','Brand','text',true],['model','Model','text',true],['manufacturer','Manufacturer'],['importer','Importer'],['serial','Serial number'],['nickname','Nickname']]],
  ['Classification & specifications',[['type','Firearm type',['Handgun','Rifle','Shotgun','Other']],['action','Action',['','Bolt action','Semi-automatic','Lever action','Pump action','Revolver','Single shot','Break action','Other']],['caliber','Caliber / chambering'],['additionalCalibers','Additional chamberings'],['country','Country of manufacture'],['year','Manufacture year'],['barrel','Barrel length (inches)','number'],['length','Overall length (inches)','number'],['weight','Weight (lb)','number'],['capacity','Capacity','number'],['finish','Finish'],['material','Frame / receiver material'],['handedness','Handedness',['','Right','Left','Ambidextrous']]]],
  ['Ownership & storage',ownershipFields],['Configuration & notes',[['optics','Optics notes'],['accessories','Accessory notes'],...noteFields]]
 ]},
 ammunition:{label:'Ammunition',singular:'ammunition lot',nav:'ammunitionNav',count:'ammunitionCount',description:'Your supply, down to the round.',total:'Ammunition lots',owned:'Rounds on hand',ownedHint:'Rounds in owned lots',types:['Handgun','Rifle','Shotgun','Rimfire','Other'],search:'Search brand, load, caliber, lot, or tags…',sections:[
  ['Identification',[['make','Brand','text',true],['model','Product / load','text',true],['manufacturer','Manufacturer'],['lotNumber','Lot number']]],
  ['Ammunition details',[['type','Ammunition type',['Handgun','Rifle','Shotgun','Rimfire','Other']],['caliber','Caliber / gauge'],['quantity','Quantity (rounds)','integer',true],['roundsPerBox','Rounds per box','integer'],['bulletWeight','Bullet weight (grains)','number'],['projectile','Projectile / shot description'],['casing','Case material',['','Brass','Steel','Aluminum','Polymer','Other']]]],
  ['Acquisition & storage',ownershipFields.filter(([key])=>!['condition','insurance'].includes(key))],['Notes',noteFields]
 ]},
 optics:{label:'Optics',singular:'optic',nav:'opticsNav',count:'opticsCount',description:'Sights, scopes, and their assignments.',total:'Total optics',owned:'Owned',ownedHint:'In your collection',types:['Rifle scope','Red dot','Holographic sight','Prism sight','Magnifier','Spotting scope','Binoculars','Other'],search:'Search brand, model, reticle, serial, or tags…',sections:[
  ['Identification',[['make','Brand','text',true],['model','Model','text',true],['manufacturer','Manufacturer'],['serial','Serial number']]],
  ['Optic specifications',[['type','Optic type',['Rifle scope','Red dot','Holographic sight','Prism sight','Magnifier','Spotting scope','Binoculars','Other']],['magnification','Magnification'],['objectiveDiameter','Objective diameter (mm)','number'],['reticle','Reticle'],['focalPlane','Focal plane',['','First focal plane','Second focal plane','Not applicable']],['mountInterface','Mount / interface'],['batteryType','Battery type'],['firearmId','Assigned firearm','firearm'],['mountedOn','Additional assignment notes']]],
  ['Ownership & storage',ownershipFields],['Notes',noteFields]
 ]},
 accessories:{label:'Accessories',singular:'accessory',nav:'accessoriesNav',count:'accessoriesCount',description:'The details that complete your setup.',total:'Total accessories',owned:'Units owned',ownedHint:'Across owned records',types:['Magazine','Mount / rail','Handguard','Stock / brace','Grip','Bipod / rest','Light','Sling','Case / storage','Cleaning gear','Other'],search:'Search brand, item, compatibility, or tags…',sections:[
  ['Identification',[['make','Brand','text',true],['model','Model / item','text',true],['manufacturer','Manufacturer'],['serial','Serial number (if applicable)']]],
  ['Accessory details',[['type','Accessory type',['Magazine','Mount / rail','Handguard','Stock / brace','Grip','Bipod / rest','Light','Sling','Case / storage','Cleaning gear','Other']],['quantity','Quantity (units)','integer',true],['compatibleWith','Compatible with'],['firearmId','Assigned firearm','firearm'],['mountedOn','Additional assignment notes'],['material','Material'],['finish','Finish'],['capacity','Capacity (if applicable)','integer']]],
  ['Ownership & storage',ownershipFields],['Notes',noteFields]
 ]}
};
const categoryOf=record=>record.category??'firearms';
const escapeHtml=value=>String(value??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const money=value=>new Intl.NumberFormat('en-US',{style:'currency',currency:'USD',maximumFractionDigits:0}).format(Number(value)||0);
const quantityOf=record=>Number(record.quantity??(categoryOf(record)==='accessories'?1:0))||0;
function toast(message){$('toast').textContent=message;$('toast').hidden=false;clearTimeout(toast.timer);toast.timer=setTimeout(()=>$('toast').hidden=true,4500)}
// Decrypted cover photos for the current session, keyed by record ID and update time so
// re-rendering (every search keystroke) does not re-decrypt and re-transfer each image.
// Bounded in size and cleared whenever the vault locks.
const photoCache=new Map(),PHOTO_CACHE_LIMIT=48*1024*1024;let photoCacheSize=0;
function clearPhotoCache(){photoCache.clear();photoCacheSize=0}
async function loadPhoto(record){
 const key=record.id+'|'+(record.updatedAt??''),hit=photoCache.get(key);
 if(hit){photoCache.delete(key);photoCache.set(key,hit);return hit}
 const epoch=vaultEpoch,value=await window.__TAURI__.core.invoke('load_photo',{recordId:record.id});
 if(epoch===vaultEpoch&&vaultReady&&validPhoto(value)&&value.length<=PHOTO_CACHE_LIMIT){
  photoCache.set(key,value);photoCacheSize+=value.length;
  for(const [k,v] of photoCache){if(photoCacheSize<=PHOTO_CACHE_LIMIT)break;photoCache.delete(k);photoCacheSize-=v.length}
 }
 return value;
}
async function save(next){
 if(!vaultReady){toast('Unlock your vault first.');return false}
 if(saveInProgress){toast('A save is in progress. Please wait.');return false}
 const epoch=vaultEpoch;saveInProgress=true;
 try{const normalized=await window.__TAURI__.core.invoke('save_inventory',{inventory:{records:next}});if(epoch!==vaultEpoch)return false;records=normalized?.records||next;render();return true}
 catch(error){if(epoch===vaultEpoch)toast(String(error));return false}finally{saveInProgress=false}
}
function selectCategory(category){
 if(!Object.hasOwn(categories,category))return;
 if($('recordDialog').open&&!closeRecord())return;
 if(window.JournalUI&&!window.JournalUI.navigate())return;
 cardPage=0;currentCategory=category;const config=categories[category];
 $('searchInput').value='';$('searchInput').placeholder=config.search;$('typeFilter').innerHTML='<option value="">All types</option>'+config.types.map(type=>`<option>${escapeHtml(type)}</option>`).join('');$('typeFilter').value='';$('statusFilter').value='';
 $('categoryBreadcrumb').textContent=config.label;$('categoryTitle').textContent=config.label;$('categoryDescription').textContent=config.description;
 $('collectionLabel').textContent=category==='ammunition'?'Ammunition':`${config.label}`;
 $('statTotalLabel').textContent=config.total;$('statOwnedLabel').textContent=config.owned;$('statOwnedHint').textContent=config.ownedHint;
 $('addButton').textContent=`Add ${config.singular}`;$('emptyAdd').textContent=`Add ${config.singular}`;
 for(const [key,item] of Object.entries(categories)){$(item.nav).classList.toggle('active',key===category);$(item.nav).setAttribute('aria-current',key===category?'page':'false')}
 render();
}
function cardDetails(record){
 const category=categoryOf(record);
 const first=category==='ammunition'?['ROUNDS',quantityOf(record).toLocaleString('en-US')]:category==='accessories'?['QUANTITY',quantityOf(record).toLocaleString('en-US')]:['SERIAL NUMBER',privateMode?'••••••':record.serial||'—'];
 return `<div><small>${first[0]}</small>${escapeHtml(first[1])}</div><div><small>STORAGE LOCATION</small>${privateMode?'••••••':escapeHtml(record.location||'—')}</div>`;
}
function cardSubtitle(record){
 switch(categoryOf(record)){
  case 'ammunition':return [record.caliber||'Caliber not recorded',record.bulletWeight?`${record.bulletWeight} gr`:'',record.projectile].filter(Boolean).join(' · ');
  case 'optics':return [record.magnification||'Magnification not recorded',record.reticle].filter(Boolean).join(' · ');
  case 'accessories':return record.compatibleWith||record.mountedOn||'Compatibility not recorded';
  default:return [record.caliber||'Caliber not recorded',record.action].filter(Boolean).join(' · ');
 }
}
let cardPage=0,cardRenderEpoch=0;
function render(){
 for(const [key,config] of Object.entries(categories))$(config.count).textContent=records.filter(r=>categoryOf(r)===key).length;
 const categoryRecords=records.filter(r=>categoryOf(r)===currentCategory),owned=categoryRecords.filter(r=>r.status==='Owned');
 $('totalStat').textContent=categoryRecords.length;$('ownedStat').textContent=['ammunition','accessories'].includes(currentCategory)?owned.reduce((sum,r)=>sum+quantityOf(r),0).toLocaleString('en-US'):owned.length;
 $('valueStat').textContent=privateMode?'••••':money(categoryRecords.filter(r=>r.status==='Owned'||r.status==='Loaned').reduce((sum,r)=>sum+(Number(r.value)||0),0));
 $('locationStat').textContent=new Set(categoryRecords.filter(r=>r.location).map(r=>r.location.trim().toLowerCase())).size;
 const query=$('searchInput').value.toLowerCase().trim();
 const filtered=categoryRecords.filter(r=>(!$('typeFilter').value||r.type===$('typeFilter').value)&&(!$('statusFilter').value||r.status===$('statusFilter').value)&&(!query||['make','model','caliber','tags','nickname','manufacturer','lotNumber','serial','reticle','compatibleWith','mountedOn'].map(key=>r[key]||'').join(' ').toLowerCase().includes(query)));
 filtered.sort((a,b)=>$('sortSelect').value==='name'?`${a.make} ${a.model}`.localeCompare(`${b.make} ${b.model}`):$('sortSelect').value==='value'?(Number(b.value)||0)-(Number(a.value)||0):b.createdAt-a.createdAt);
 $('resultCount').textContent=filtered.length;
 cardPage=Math.min(cardPage,Math.max(0,Math.ceil(filtered.length/50)-1));
 const visible=filtered.slice(cardPage*50,cardPage*50+50),renderEpoch=++cardRenderEpoch,tableMode=!!window.JournalUI?.tableMode?.();
 $('pageInfo').textContent=filtered.length?'Page '+(cardPage+1)+' of '+Math.ceil(filtered.length/50):'';
 $('previousPage').disabled=cardPage===0;$('nextPage').disabled=(cardPage+1)*50>=filtered.length;$('cardPages').hidden=filtered.length<=50;
 $('cards').innerHTML=tableMode?'':visible.map(r=>`<article class="card" tabindex="0" role="button" aria-label="View ${escapeHtml(r.make)} ${escapeHtml(r.model)}" data-id="${escapeHtml(r.id)}"><div class="card-image">${r.photo==='armory-photo'?`<img data-photo-id="${escapeHtml(r.id)}" hidden alt="${escapeHtml(r.make)} ${escapeHtml(r.model)}">`:validPhoto(r.photo)?`<img src="${r.photo}" alt="${escapeHtml(r.make)} ${escapeHtml(r.model)}">`:`<span class="placeholder">${escapeHtml(r.make.slice(0,2).toUpperCase())}</span>`}<span class="type-badge">${escapeHtml(r.type)}</span></div><div class="card-body"><div class="card-kicker">${escapeHtml(r.make)}</div><h3>${escapeHtml(r.model)}</h3><div class="caliber">${escapeHtml(cardSubtitle(r))}</div><div class="card-details">${cardDetails(r)}</div><div class="card-bottom"><span class="status ${r.status==='Owned'?'':'other'}">${escapeHtml(r.status)}</span><span>View record</span></div></div></article>`).join('');
 if(!tableMode)loadVisiblePhotos(renderEpoch);
 if(window.JournalUI)window.JournalUI.renderTable(visible);
 $('empty').hidden=filtered.length>0;
 if(!filtered.length){$('empty').querySelector('h2').textContent=categoryRecords.length?'No matching items':`No ${categories[currentCategory].label.toLowerCase()} yet`;$('empty').querySelector('p').textContent=categoryRecords.length?'Try another search or adjust your filters.':`Add your first ${categories[currentCategory].singular}.`;$('emptyAdd').hidden=categoryRecords.length>0}
}
async function loadVisiblePhotos(epoch){
 if(!$('cards').querySelectorAll)return;
 const byId=new Map(records.map(r=>[r.id,r]));
 for(const img of $('cards').querySelectorAll('[data-photo-id]')){
  if(epoch!==cardRenderEpoch||!vaultReady)return;const record=byId.get(img.dataset.photoId);if(!record)continue;
  try{const value=await loadPhoto(record);if(epoch!==cardRenderEpoch||!vaultReady)return;if(validPhoto(value)){img.src=value;img.hidden=false}}
  catch(error){if(epoch===cardRenderEpoch&&vaultReady)toast(String(error));return}
 }
}
$('previousPage').onclick=()=>{if(cardPage>0){cardPage--;render()}};
$('nextPage').onclick=()=>{cardPage++;render()};
function validPhoto(value){return typeof value==='string'&&/^data:image\/(jpeg|png|webp);base64,[A-Za-z0-9+/=]+$/.test(value)}
function updatePhoto(){const src=validPhoto(photo)?photo:photo==='armory-photo'&&validPhoto(photoShown)?photoShown:'';$('photoPreview').hidden=!src;$('photoPreview').src=src;$('photoText').hidden=!!photo;$('removePhoto').hidden=!photo}
function renderFields(category) {
 $('fieldSections').innerHTML=categories[category].sections.map(function(section){
  return '<details class="field-section" '+(section[1].some(f=>f[3])?'open':'')+'><summary>'+escapeHtml(section[0])+'</summary><div class="fields">'+section[1].map(function(field){
   var key=field[0],label=field[1],type=field[2]||'text',required=field[3]||false,input;
   if(type==='firearm')input=RecordFeatures.firearmSelect();
   else if(key==='caliber'&&category==='firearms')input=RecordFeatures.caliberSelect();
   else if(Array.isArray(type))input='<select id="field-'+key+'">'+type.map(function(value){return '<option value="'+escapeHtml(value)+'">'+escapeHtml(value||'Not specified')+'</option>';}).join('')+'</select>';
   else if(type==='textarea')input='<textarea id="field-'+key+'" maxlength="10000"></textarea>';
   else input='<input id="field-'+key+'" type="'+(type==='integer'?'number':type)+'" '+(required?'required ':'')+(['number','integer'].includes(type)?'min="0" step="'+(type==='integer'?'1':'any')+'" '+(type==='integer'?'max="1000000000"':''):'maxlength="250"')+'>';
   return '<div class="field '+(type==='textarea'?'full':'')+'"><label for="'+(key==='caliber'&&category==='firearms'?'caliber-choice':'field-'+key)+'">'+escapeHtml(label)+(required?' *':'')+'</label>'+input+'</div>';
  }).join('')+'</div></details>';
 }).join('');
}
function openRecord(id=null){
 if(!vaultReady)return;if($('recordDialog').open&&!closeRecord())return;if(saveInProgress){toast("Wait for the current save to finish.");return}formEpoch++;editingId=id;const record=records.find(r=>r.id===id);formCategory=record?categoryOf(record):currentCategory;
 renderFields(formCategory);$('recordForm').reset();$('dialogTitle').textContent=`${record?'Edit':'Add'} ${categories[formCategory].singular}`;$('saveRecordButton').textContent=`Save ${categories[formCategory].singular}`;
 $('recordFormNote').textContent=formCategory==='ammunition'?'Enter the brand, product, and round count.':formCategory==='accessories'?'Enter the brand and item. Use quantity for identical items.':'Brand and model are required. Everything else is optional.';
 $('deleteButton').hidden=!record;photo=record?.photo||'';photoShown='';updatePhoto();
 for(const [,fields] of categories[formCategory].sections)for(const [key,,type] of fields)$('field-'+key).value=record?.[key]??(key==='status'?'Owned':key==='quantity'?(formCategory==='accessories'?'1':'0'):Array.isArray(type)?type[0]:'');
 RecordFeatures.open(record,formCategory);
 if(record?.photo==='armory-photo'){const epoch=formEpoch,vault=vaultEpoch;loadPhoto(record).then(value=>{if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch&&photo==='armory-photo'&&validPhoto(value)){photoShown=value;updatePhoto()}}).catch(error=>{if(vaultReady&&epoch===formEpoch&&vault===vaultEpoch)toast(String(error))})}
 recordDirty=false;$('recordDialog').showModal();
}
function clearRecordDraft(){recordDirty=false;formEpoch++;$('recordForm').reset();photo='';photoShown='';editingId=null;updatePhoto();RecordFeatures.clear();$('fieldSections').innerHTML=''}
function closeRecord(force=false){if(!force&&saveInProgress){toast("Wait for the current save to finish.");return false}if(!force&&recordDirty&&!confirm('Discard unsaved record changes?'))return false;$('recordDialog').close();clearRecordDraft();return true}
$('recordForm').addEventListener('input',()=>{recordDirty=true});
$('recordDialog').addEventListener('cancel',event=>{event.preventDefault();closeRecord()});
$('recordForm').addEventListener('invalid',event=>{const section=event.target.closest('details');if(section)section.open=true},true);
$('recordDialog').addEventListener('close',()=>{if(!$('recordDialog').open)clearRecordDraft()});
$('recordForm').addEventListener('submit',async event=>{
 event.preventDefault();if(!vaultReady)return;
 const previous=records.find(r=>r.id===editingId),editEpoch=formEpoch;
 const record={...previous,id:editingId||crypto.randomUUID(),category:formCategory,createdAt:previous?.createdAt||Date.now(),updatedAt:Date.now(),photo};
 for(const [,fields] of categories[formCategory].sections)for(const [key,,type] of fields){const value=$('field-'+key).value.trim();record[key]=type==='integer'&&value!==''?String(Number(value)):value}
 if(!record.make||!record.model){toast('Enter a brand and model or item name.');return}
 try{RecordFeatures.capture(record)}catch(error){toast(String(error));return}
 if(record.serial&&records.some(r=>r.id!==record.id&&r.serial?.toLowerCase()===record.serial.toLowerCase())&&!confirm('Another record has this serial number. Save this record anyway?'))return;
 const next=previous?records.map(r=>r.id===record.id?record:r):[record,...records];
 if(await save(next)){if(editEpoch===formEpoch)closeRecord(true);toast(previous?'Record updated.':`${categories[formCategory].label} record added.`)}
});
$('photoInput').addEventListener('change',event=>{const file=event.target.files[0];if(!file)return;if(!['image/jpeg','image/png','image/webp'].includes(file.type)||file.size>4*1024*1024){toast('Choose a JPEG, PNG, or WebP under 4 MB.');event.target.value='';return}const epoch=vaultEpoch,editEpoch=formEpoch;const reader=new FileReader();reader.onload=()=>{if(!vaultReady||epoch!==vaultEpoch||editEpoch!==formEpoch)return;photo=reader.result;recordDirty=true;updatePhoto()};reader.onerror=()=>toast('Unable to read this photo.');reader.readAsDataURL(file)});
$('photoLabel').addEventListener('keydown',event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();$('photoInput').click()}});
$('removePhoto').onclick=()=>{recordDirty=true;photo='';$('photoInput').value='';updatePhoto()};
for(const id of ['addButton','emptyAdd'])$(id).onclick=()=>openRecord();
for(const id of ['cancelButton','closeDialog'])$(id).onclick=()=>closeRecord();
$('deleteButton').onclick=async()=>{const editEpoch=formEpoch;if(confirm('Permanently delete this record, its photo, documents, and transaction history? Any equipment assigned to a deleted firearm will be unassigned. You can set its status to Archived instead.'))if(await save(records.filter(r=>r.id!==editingId))){if(editEpoch===formEpoch)closeRecord(true);toast('Record deleted.')}};
$('cards').onclick=event=>{const card=event.target.closest('[data-id]');if(card)(window.JournalUI?window.JournalUI.detail:openRecord)(card.dataset.id)};
$('cards').onkeydown=event=>{if(event.key==='Enter'||event.key===' '){const card=event.target.closest('[data-id]');if(card){event.preventDefault();(window.JournalUI?window.JournalUI.detail:openRecord)(card.dataset.id)}}};
for(const id of ['searchInput','typeFilter','statusFilter','sortSelect'])$(id).addEventListener('input',()=>{cardPage=0;render()});
for(const [key,config] of Object.entries(categories))$(config.nav).onclick=()=>selectCategory(key);
$('privacyButton').onclick=()=>{privateMode=!privateMode;$('privacyButton').textContent=privateMode?'Show private details':'Hide private details';$('privacyButton').setAttribute('aria-pressed',privateMode);render()};
$('exportButton').onclick=async()=>{if(!vaultReady)return;try{if(await window.__TAURI__.core.invoke('export_backup'))toast('Encrypted backup saved. It contains every category.')}catch(error){toast(String(error))}};
document.querySelector?.('.import-label')?.addEventListener('keydown',event=>{if(event.key==='Enter'||event.key===' '){event.preventDefault();$('importFile').click()}});
$('importFile').onchange=async event=>{const file=event.target.files[0];if(!file||!vaultReady)return;const epoch=vaultEpoch;try{if(file.size>256*1024*1024)throw Error();const data=JSON.parse(await file.text());if(data.version!==1||!Array.isArray(data.records))throw Error();if(data.records.some(r=>r&&["documents","transactions","assignmentHistory","firearmId"].some(key=>Object.hasOwn(r,key)))){toast("Use encrypted backup restore for records containing documents, assignments, or transaction histories.");return}const ids=new Set();const cleaned=data.records.map(r=>{
 if(!r||typeof r.id!=='string'||!r.id||ids.has(r.id)||typeof r.make!=='string'||!r.make.trim()||typeof r.model!=='string'||!r.model.trim())throw Error();ids.add(r.id);
 const category=categoryOf(r);if(!Object.hasOwn(categories,category))throw Error();
 const stamp=value=>Number.isSafeInteger(Number(value))&&Number(value)>0?Number(value):Date.now();const clean={id:r.id,category,createdAt:stamp(r.createdAt),updatedAt:stamp(r.updatedAt),photo:validPhoto(r.photo)?r.photo:''};
 for(const [,fields] of categories[category].sections)for(const [key,,type] of fields){clean[key]=typeof r[key]==='string'?r[key]:'';if(Array.isArray(type)&&!type.includes(clean[key]))clean[key]=type[0]}
 return clean;
 });if(!vaultReady||epoch!==vaultEpoch)return;const journal=records.filter(r=>categoryOf(r)==='journal');if(confirm(`Import ${cleaned.length} records? This replaces ALL inventory categories and their documents, links, and histories, including ammunition, optics, and accessories. Activity journal history is kept. Export an encrypted backup first if needed. The source JSON remains unencrypted until you remove it.`))if(await save([...cleaned,...journal])){clearPhotoCache();toast('Inventory imported.')}}catch{toast('Unable to import: select a valid Armory JSON export.')}finally{event.target.value=''}};
selectCategory('firearms');
