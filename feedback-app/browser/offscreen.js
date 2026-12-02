let stream,tabId,browserId;
const video=document.querySelector('video');
function stop(){stream?.getTracks().forEach(t=>t.stop());stream=undefined;video.srcObject=null;}
chrome.runtime.onMessage.addListener((m,_,respond)=>{
  if(m.pulseStartStream){
    (async()=>{stop();stream=await navigator.mediaDevices.getUserMedia({audio:false,video:{mandatory:{chromeMediaSource:'tab',chromeMediaSourceId:m.streamId,maxFrameRate:4}}});tabId=m.tabId;browserId=m.browserId;video.srcObject=stream;await video.play();respond({ok:true});})().catch(error=>respond({error:error.message}));return true;
  }
  if(m.pulseStopStream){stop();respond({ok:true});return;}
  if(m.pulseFrame){
    if(!stream || tabId!==m.tabId || browserId!==m.browserId || !video.videoWidth){respond({error:'Selected tab stream is unavailable.'});return;}
    const canvas=document.createElement('canvas');canvas.width=video.videoWidth;canvas.height=video.videoHeight;
    canvas.getContext('2d').drawImage(video,0,0);respond({image:canvas.toDataURL('image/png')});
  }
});
