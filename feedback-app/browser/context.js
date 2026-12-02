(() => {
  if (globalThis.__pulseReviewContext) return;
  globalThis.__pulseReviewContext = true;
  let enabled=false, pointer={x:0,y:0}, last=0, timer, signal=null;
  const describe = el => {
    if (!(el instanceof Element) || el.matches('input[type=password]')) return null;
    const r=el.getBoundingClientRect();
    if (r.width<=0 || r.height<=0 || r.bottom<0 || r.top>innerHeight || r.right<0 || r.left>innerWidth) return null;
    const text=(el.getAttribute('aria-label') || el.innerText || '').trim().slice(0,200);
    const container=el.closest('section,[role=region],header,footer,dialog,form,article,nav,main');
    const heading=container?.querySelector('h1,h2,h3,[role=heading]');
    const section=(container?.getAttribute('aria-label') || heading?.textContent || container?.tagName || '').trim().slice(0,120);
    return {tag:el.tagName.toLowerCase(),role:el.getAttribute('role'),name:text,id:el.id,
      rect:[r.x,r.y,r.width,r.height],section,focused:el===document.activeElement,
      expanded:el.getAttribute('aria-expanded'),selected:el.getAttribute('aria-selected')};
  };
  function send() {
    if (!enabled || document.hidden) return;
    if (Date.now()-last<300) {
      clearTimeout(timer); timer=setTimeout(send,310-(Date.now()-last)); return;
    }
    last=Date.now();
    const nodes=Array.from(document.querySelectorAll('button,a,h1,h2,h3,label,[role],input:not([type=password]),textarea,select')).slice(0,200).map(describe).filter(Boolean).slice(0,100);
    chrome.runtime.sendMessage({pulseContext:{title:document.title,url:location.origin+location.pathname,viewport:[innerWidth,innerHeight],scroll:[scrollX,scrollY],device_pixel_ratio:devicePixelRatio,pointer,pointed:describe(document.elementFromPoint(pointer.x,pointer.y)),selection:String(getSelection()||'').slice(0,1000),elements:nodes,signal}}).catch(()=>{});
  }
  function changed(kind) {
    if (!enabled || document.hidden) return;
    if (!signal || signal.kind!=='overlay' || Date.now()-signal.at_ms>300)
      signal={kind,at_ms:Date.now()};
    send();
  }
  function overlay(el) {
    if (!(el instanceof Element)) return false;
    const candidates=[el,...el.querySelectorAll('[role=menu],[role=listbox],[role=dialog],dialog,[popover],[aria-modal=true]')].slice(0,20);
    return candidates.some(node=>{
      const r=node.getBoundingClientRect(); if(r.width<24 || r.height<20 || r.bottom<0 || r.top>innerHeight)return false;
      const s=getComputedStyle(node);
      return s.visibility!=='hidden' && s.display!=='none' &&
        (node.matches('[role=menu],[role=listbox],[role=dialog],dialog[open],[aria-modal=true]') ||
          node.matches(':popover-open') || ['fixed','absolute'].includes(s.position));
    });
  }
  const observer=new MutationObserver(records=>{
    if(!enabled || document.hidden)return;
    let appeared=false;
    for(const record of records.slice(0,30)) {
      if(record.type==='attributes') appeared ||= overlay(record.target);
      else for(const node of Array.from(record.addedNodes).slice(0,10)) appeared ||= overlay(node);
    }
    changed(appeared?'overlay':'mutation');
  });
  observer.observe(document.documentElement,{subtree:true,childList:true,attributes:true,
    attributeFilter:['role','aria-expanded','aria-hidden','aria-modal','hidden','open','popover','class','style']});
  addEventListener('pointermove',e=>{pointer={x:e.clientX,y:e.clientY};send();},{passive:true});
  addEventListener('scroll',()=>changed('scroll'),{passive:true});
  addEventListener('pointerup',()=>changed('interaction'),{passive:true});
  addEventListener('keyup',()=>changed('interaction'),{passive:true});
  addEventListener('focusin',()=>changed('focus'));
  addEventListener('toggle',()=>changed('overlay'),true);
  addEventListener('selectionchange',send);
  addEventListener('visibilitychange',()=>{if(!document.hidden)changed('navigation');});
  addEventListener('popstate',()=>changed('navigation'));
  setInterval(()=>{if(enabled)send();},800);
  chrome.runtime.onMessage.addListener(m=>{if(m.pulseStart){enabled=true;changed('navigation');}if(m.pulseRefresh){last=0;send();}if(m.pulseStop){enabled=false;clearTimeout(timer);}});
})();
