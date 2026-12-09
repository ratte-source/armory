/* Native vault bridge. Credentials and keys are never persisted by the web UI. */
const native=window.__TAURI__?.core;
let gateMode='unlock', gateBusy=false, knownVault=false;
function errorAt(id,error){$(id).textContent=String(error);$(id).hidden=false}
function clearCredentials(){for(const id of ['vaultCredential','newPassphrase','confirmPassphrase','oldPassphrase','changedPassphrase','changedConfirm'])$(id).value=''}
function gate(mode){
 gateMode=mode;clearCredentials();$('gateError').hidden=true;$('recoveryPanel').hidden=true;$('recoveryOutput').value='';$('vaultForm').hidden=false;
 const create=mode==='create',recover=mode==='recover',restore=mode==='restore',recoveryRestore=restore&&$('restoreWithRecovery').checked;
 $('gateTitle').textContent=create?'Create your private vault':recover?'Recover your vault':restore?'Restore encrypted backup':'Welcome back';
 $('gateDescription').textContent=create?'Choose a unique passphrase of at least 16 characters. Next, we’ll generate your recovery key.':recover?'Enter your Armory recovery key and choose a new passphrase.':restore?'Enter the backup’s credential, then choose its file. Restoring replaces this PC’s current inventory.':'Unlock to view your collection. Everything stays on this PC.';
 $('credentialField').hidden=create;$('vaultCredential').required=!create;
 $('credentialLabel').textContent=recover||recoveryRestore?'Armory recovery key':'Master passphrase';
 $('newPassField').hidden=!(create||recover||recoveryRestore);$('confirmPassField').hidden=!(create||recover||recoveryRestore);
 $('newPassphrase').required=create||recover||recoveryRestore;$('confirmPassphrase').required=create||recover||recoveryRestore;
 $('restoreRecoveryField').hidden=!restore;
 $('gateSubmit').textContent=create?'Create encrypted vault':recover?'Recover & set passphrase':restore?'Choose backup & restore':'Unlock vault';
 $('unlockMode').hidden=mode===(knownVault?'unlock':'create');$('recoverMode').hidden=!knownVault||recover;$('restoreMode').hidden=restore;
 document.body.classList.add('locked');$('vaultGate').hidden=false;
 setTimeout(()=>$(create?'newPassphrase':'vaultCredential').focus(),0);
}
function clearPrivate(){
 if(window.JournalUI)window.JournalUI.clear();
 vaultEpoch++;formEpoch++;cardRenderEpoch++;cardPage=0;vaultReady=false;records=[];photo='';photoShown='';clearPhotoCache();editingId=null;RecordFeatures.clear();$('fieldSections').innerHTML='';
 if($('recordDialog').open)$('recordDialog').close();if($('securityDialog').open)$('securityDialog').close();globalThis.ArmorySettings?.close?.();
 $('recordForm').reset();$('securityForm').reset();clearCredentials();$('photoInput').value='';$('importFile').value='';updatePhoto();
 $('recoveryOutput').value='';$('recoverySaved').checked=false;$('finishSetup').disabled=true;
 $('searchInput').value='';$('typeFilter').value='';$('statusFilter').value='';$('toast').hidden=true;
 $('gateError').hidden=true;$('securityError').hidden=true;render();gate(knownVault?'unlock':'create');
}
function enterInventory(inventory){records=inventory.records;vaultReady=true;render();$('recoveryOutput').value='';$('vaultGate').hidden=true;document.body.classList.remove('locked');clearCredentials();lastActivity=Date.now();globalThis.ArmorySettings?.start?.();}
async function lockNow(){clearPrivate();try{await native.invoke('lock_vault')}catch(error){errorAt('gateError',error)}}
$('lockButton').onclick=lockNow;
$('unlockMode').onclick=()=>gate(knownVault?'unlock':'create');$('recoverMode').onclick=()=>gate('recover');$('restoreMode').onclick=()=>gate('restore');
$('restoreWithRecovery').onchange=()=>gate('restore');
$('vaultForm').onsubmit=async event=>{
 event.preventDefault();if(gateBusy||!native)return;
 const credential=$('vaultCredential').value,newPassphrase=$('newPassphrase').value,confirmation=$('confirmPassphrase').value;
 const recoveryMode=gateMode==='recover'||(gateMode==='restore'&&$('restoreWithRecovery').checked);
 if((gateMode==='create'||recoveryMode)&&newPassphrase!==confirmation){errorAt('gateError','Passphrases do not match.');return}
 if(gateMode==='restore'&&knownVault&&!confirm('Replace this PC’s inventory with the selected encrypted backup? The previous storage reference will be retained. Export a backup first to preserve its current contents.'))return;
 gateBusy=true;$('gateSubmit').disabled=true;$('gateLinks').hidden=true;$('gateError').hidden=true;clearCredentials();
 const epoch=vaultEpoch;
 try{
  if(gateMode==='create'){
   const created=await native.invoke('create_vault',{passphrase:newPassphrase});knownVault=true;
   if(epoch!==vaultEpoch){await native.invoke('lock_vault');return}
   records=created.inventory.records;vaultReady=true;render();$('vaultForm').hidden=true;$('recoveryPanel').hidden=false;$('gateTitle').textContent='Save your recovery key';$('gateDescription').textContent='Your encrypted vault is ready. Keep this key safe before continuing.';$('recoveryOutput').value=created.recoveryKey;$('gateLinks').hidden=true;
  }else{
   const inventory=gateMode==='unlock'?await native.invoke('unlock_vault',{passphrase:credential}):gateMode==='recover'?await native.invoke('recover_vault',{recoveryKey:credential,newPassphrase}):await native.invoke('restore_backup',{credential,recoveryMode,newPassphrase});
   if(inventory&&epoch===vaultEpoch){knownVault=true;enterInventory(inventory)}else if(inventory){await native.invoke('lock_vault')}
  }
 }catch(error){errorAt('gateError',error)}finally{gateBusy=false;$('gateSubmit').disabled=false;if($('recoveryPanel').hidden)$('gateLinks').hidden=false}
};
$('recoverySaved').onchange=()=>{$('finishSetup').disabled=!$('recoverySaved').checked};
$('finishSetup').onclick=()=>{if($('recoverySaved').checked&&vaultReady)enterInventory({records})};
$('securityButton').onclick=()=>{if(!vaultReady)return;$('securityForm').reset();$('securityError').hidden=true;$('securityDialog').showModal()};
$('closeSecurity').onclick=()=>{$('securityForm').reset();$('securityDialog').close()};
$('securityDialog').addEventListener('close',()=>$('securityForm').reset());
$('securityForm').onsubmit=async event=>{event.preventDefault();if(!vaultReady)return;const oldPassphrase=$('oldPassphrase').value,newPassphrase=$('changedPassphrase').value;if(newPassphrase!==$('changedConfirm').value){errorAt('securityError','Passphrases do not match.');return}clearCredentials();$('changeSubmit').disabled=true;const epoch=vaultEpoch;try{await native.invoke('change_passphrase',{oldPassphrase,newPassphrase});if(epoch===vaultEpoch){$('securityDialog').close();toast('Passphrase updated. Export a new encrypted backup.')}}catch(error){if(epoch===vaultEpoch)errorAt('securityError',error)}finally{$('changeSubmit').disabled=false}};
let lastActivity=Date.now(),lastTouch=0;
for(const event of ['pointerdown','pointermove','keydown','wheel','touchstart'])document.addEventListener(event,()=>{
 if(!vaultReady)return;lastActivity=Date.now();if(lastActivity-lastTouch<5000)return;lastTouch=lastActivity;
 native.invoke('touch_vault').catch(()=>{if(vaultReady)clearPrivate()});
},{passive:true});
setInterval(()=>{if(vaultReady&&Date.now()-lastActivity>=300000)lockNow()},1000);
// Keep a just-created vault open while its one-time recovery key is on screen, so switching to a
// password manager to save it cannot erase the key. Idle and Windows-lock locking still apply.
document.addEventListener('visibilitychange',()=>{if(document.hidden&&vaultReady&&$('recoveryPanel').hidden)lockNow()});
(async()=>{
 if(!native){$('gateTitle').textContent='Open the Windows application';$('gateDescription').textContent='This build requires the native Armory executable. It does not store records in a web browser.';$('gateLinks').hidden=true;return}
 try{
  await globalThis.ArmorySettings?.load?.();
  await window.__TAURI__.event.listen('vault-locked',()=>{if(vaultReady||gateBusy)clearPrivate()});
  const status=await native.invoke('vault_status');knownVault=status.exists;$('vaultPath').textContent='Vault location: '+status.vaultPath;gate(knownVault?'unlock':'create');
 }catch(error){$('gateTitle').textContent='Unable to open local storage';errorAt('gateError',error);$('gateLinks').hidden=true}
})();
