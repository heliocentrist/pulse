// One explicitly enabled tab per browser connection. No all-tabs permission.
let port, enabledTab, browserId=crypto.randomUUID(), context, capturing=false;
function forward(message){
  if(!port){
    port=chrome.runtime.connectNative('com.pulse.review');
    port.onDisconnect.addListener(()=>{port=undefined;});
    port.onMessage.addListener(async request=>{
      if(!request.capture || capturing || request.browser_id!==browserId || request.tab_id!==enabledTab)return;
      capturing=true;
      try{
        const tab=await chrome.tabs.get(enabledTab);
        if(!tab.active || !context)throw Error('Selected tab is not active. Capture is paused.');
        const frame=await chrome.runtime.sendMessage({pulseFrame:true,tabId:enabledTab,browserId});
        const after=await chrome.tabs.get(enabledTab);
        if(!after.active || frame.error)throw Error(frame.error||'Selected tab changed during capture.');
        forward({type:'tab_frame',active:true,tab_id:enabledTab,browser_id:browserId,
          request_ms:request.at_ms,captured_at_ms:Date.now(),image:frame.image,context:{...context,tab_id:enabledTab,browser_id:browserId,active:true}});
      }catch(error){forward({type:'tab_frame',active:true,tab_id:enabledTab,browser_id:browserId,request_ms:request.at_ms,error:error.message});}
      finally{capturing=false;}
    });
  }
  port.postMessage(message);
}
async function stop(){
  if(enabledTab!==undefined){
    await chrome.tabs.sendMessage(enabledTab,{pulseStop:true}).catch(()=>{});
    await chrome.action.setBadgeText({tabId:enabledTab,text:''}).catch(()=>{});
  }
  enabledTab=undefined;context=undefined;
  await chrome.runtime.sendMessage({pulseStopStream:true}).catch(()=>{});
  forward({active:false,browser_id:browserId});
}
chrome.action.onClicked.addListener(async tab=>{
  if(!tab.id)return;
  if(enabledTab===tab.id){await stop();return;}
  // getMediaStreamId is invoked directly from the user's extension action.
  try{
    const streamId=await chrome.tabCapture.getMediaStreamId({targetTabId:tab.id});
    await stop();
    const contexts=await chrome.runtime.getContexts({contextTypes:['OFFSCREEN_DOCUMENT']});
    if(!contexts.length)await chrome.offscreen.createDocument({url:'offscreen.html',reasons:['USER_MEDIA'],justification:'Capture only the tab you selected for your Pulse review.'});
    const ready=await chrome.runtime.sendMessage({pulseStartStream:true,streamId,tabId:tab.id,browserId});
    if(ready?.error)throw Error(ready.error);
    enabledTab=tab.id;
    await chrome.scripting.executeScript({target:{tabId:tab.id},files:['context.js']});
    await chrome.action.setBadgeText({tabId:tab.id,text:'ON'});
    await chrome.tabs.sendMessage(tab.id,{pulseStart:true});
  }catch(error){await stop();await chrome.action.setBadgeText({tabId:tab.id,text:'!'});console.warn('Pulse:',error.message);}
});
chrome.runtime.onMessage.addListener((message,sender)=>{
  if(sender.tab?.id===enabledTab && message.pulseContext){
    context=message.pulseContext;
    forward({...context,active:true,tab_id:enabledTab,browser_id:browserId});
  }
});
chrome.tabs.onActivated.addListener(async info=>{
  if(enabledTab===undefined)return;
  if(info.tabId!==enabledTab)forward({active:false,tab_id:enabledTab,browser_id:browserId});
  else await chrome.tabs.sendMessage(enabledTab,{pulseRefresh:true}).catch(()=>{});
});
chrome.tabs.onRemoved.addListener(id=>{if(id===enabledTab)void stop();});
chrome.tabs.onUpdated.addListener(async(id,change)=>{
  if(id===enabledTab&&change.status==='complete'){
    await chrome.scripting.executeScript({target:{tabId:id},files:['context.js']}).catch(()=>{});
    await chrome.tabs.sendMessage(id,{pulseStart:true}).catch(()=>{});
  }
});
