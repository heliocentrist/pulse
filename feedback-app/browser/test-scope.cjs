// Offline contract test: wrong tabs/connections never cause canvas extraction.
const fs=require('node:fs'),vm=require('node:vm'),assert=require('node:assert/strict');
let listener,draws=0,stops=0,requested;
const video={videoWidth:640,videoHeight:360,play:async()=>{},srcObject:null};
const stream={getTracks:()=>[{stop:()=>stops++}]};
const context={document:{querySelector:()=>video,createElement:()=>({getContext:()=>({drawImage:()=>draws++}),toDataURL:()=> 'data:image/png;base64,fixture'})},
  navigator:{mediaDevices:{getUserMedia:async options=>{requested=options;return stream}}},
  chrome:{runtime:{onMessage:{addListener:fn=>listener=fn}}}};
vm.runInNewContext(fs.readFileSync(__dirname+'/offscreen.js','utf8'),context);
function send(message){return new Promise(resolve=>listener(message,{},resolve));}
(async()=>{
  assert((await send({pulseFrame:true,tabId:7,browserId:'a'})).error);assert.equal(draws,0);
  assert((await send({pulseStartStream:true,streamId:'chosen-stream',tabId:7,browserId:'a'})).ok);
  assert.equal(requested.audio,false);assert.equal(requested.video.mandatory.chromeMediaSourceId,'chosen-stream');
  assert((await send({pulseFrame:true,tabId:8,browserId:'a'})).error);
  assert((await send({pulseFrame:true,tabId:7,browserId:'b'})).error);assert.equal(draws,0);
  assert((await send({pulseFrame:true,tabId:7,browserId:'a'})).image);assert.equal(draws,1);
  await send({pulseStopStream:true});assert.equal(stops,1);
  assert((await send({pulseFrame:true,tabId:7,browserId:'a'})).error);assert.equal(draws,1);
  console.log('Passed: explicit stream binding, no audio, wrong-tab/browser rejection, stop prevents extraction.');
})().catch(error=>{console.error(error);process.exit(1)});
