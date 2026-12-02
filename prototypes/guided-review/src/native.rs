//! Small native front end for file-based, prepared browser reviews.
use crate::{model::*, object_ui as o, report_view, platform, Message, Review};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::{io::{BufRead,BufReader,Write},process::{Child,ChildStdin,Command,Stdio},time::{Instant,Duration}};

#[derive(Default)]
pub struct State {
    pub input: String,
    pub notice: String,
    pub preparing: bool,
    pub exporting: bool,
    pub auto_export: bool,
    pub target_confirmed: bool,
    busy: bool,
    child: Option<Child>,
    input_pipe: Option<ChildStdin>,
    last_poll: Option<Instant>,
    auto_load: bool,
    pending_voice: Option<Value>,
    pending_show: Option<(String, usize, Option<usize>)>,
    browser_generation: u64,
    request_sequence: u64,
    active_request: Option<(u64, Instant, Duration)>,
    context_ready: bool,
}
impl State {
    pub fn initial()->Self {
        let args:Vec<_>=std::env::args().collect();
        let input=args.windows(2).find(|p|p[0]=="--handover").map(|p|p[1].clone()).unwrap_or_default();
        let mut state=Self::default();state.auto_load=!input.is_empty();state.input=input;state
    }
    fn send(&mut self,v:Value)->Result<(),String>{
        let pipe=self.input_pipe.as_mut().ok_or("Open a scenario first.")?;
        writeln!(pipe,"{v}").and_then(|_|pipe.flush()).map_err(|e|e.to_string())
    }
    fn request(&mut self,mut v:Value,timeout:Duration)->Result<(),String>{
        self.request_sequence+=1;v["request_id"]=json!(self.request_sequence);
        self.send(v)?;
        self.active_request=Some((self.request_sequence,Instant::now(),timeout));self.busy=true;Ok(())
    }
    fn close_browser(&mut self){
        self.browser_generation+=1;self.context_ready=false;self.busy=false;self.active_request=None;
        if let Some(mut pipe)=self.input_pipe.take(){let _=writeln!(pipe,"{{\"type\":\"stop\"}}");}
        if let Some(mut child)=self.child.take(){std::thread::spawn(move||{
            let began=Instant::now();
            while matches!(child.try_wait(),Ok(None))&&began.elapsed()<Duration::from_secs(3){std::thread::sleep(Duration::from_millis(50));}
            if matches!(child.try_wait(),Ok(None)){let _=child.kill();}let _=child.wait();
        });}
    }
}
impl Drop for State {
    fn drop(&mut self){
        self.close_browser();
    }
}

pub fn scoped_scripts(plan:&Value)->Vec<Value>{
    let selected=plan["selected_change_ids"].as_array().cloned().unwrap_or_default();
    plan["scripts"].as_array().into_iter().flatten().filter(|s|s["change_ids"].as_array().is_some_and(|ids|!ids.is_empty()&&ids.iter().all(|id|selected.contains(id)))).cloned().collect()
}

/// Small semantic catalog for the completed-speech worker, never the topic model.
pub fn navigation_context(session:&Session)->Value {
    let scripts=scoped_scripts(&session.review_plan);
    if scripts.is_empty(){return Value::Null;}
    let selected=session.review_plan["selected_change_ids"].as_array().cloned().unwrap_or_default();
    let scenarios:Vec<_>=scripts.iter().map(|s|json!({"id":s["id"],"title":s["title"],"change_ids":s["change_ids"],"purpose":s["review_prompt"]})).collect();
    let changes:Vec<_>=session.review_plan["handover"]["changes"].as_array().into_iter().flatten()
        .filter(|c|selected.contains(&c["id"])).map(|c|json!({"id":c["id"],"title":c["title"]})).collect();
    let handled:Vec<_>=session.review_navigation_events.iter().map(|e|e["note_id"].clone()).collect();
    json!({"scenarios":scenarios,"changes":changes,
        "current_script_id":session.review_context_events.last().map(|c|c["script_id"].clone()),
        "revision":session.review_plan["navigation"]["revision"].as_u64().unwrap_or(0),
        "handled_source_ids":handled.into_iter().rev().take(12).collect::<Vec<_>>()})
}

#[derive(Debug, PartialEq)]
enum Destination { Show(String,Option<usize>), Stay, Boundary(&'static str) }

fn destination(plan:&Value,current:Option<&str>,command:&Value)->Result<Destination,String>{
    let scripts=scoped_scripts(plan);
    let ids:Vec<_>=scripts.iter().filter_map(|s|s["id"].as_str()).collect();
    let history=plan["navigation"]["history"].as_array().cloned().unwrap_or_default();
    let cursor=plan["navigation"]["cursor"].as_u64().map(|i|i as usize).filter(|&i|i<history.len());
    let show=|id:&str,cursor| Ok(Destination::Show(id.to_owned(),cursor));
    match command["action"].as_str().unwrap_or("") {
        "stay"=>Ok(Destination::Stay),
        "next"=>{
            let next=current.and_then(|c|ids.iter().position(|id|*id==c)).map_or(0,|i|i+1);
            if let Some(id)=ids.get(next){show(id,None)}else{Ok(Destination::Boundary("That’s the last prepared situation. You can keep exploring or finish the review."))}
        },
        "back"=>{
            if let Some(i)=cursor.filter(|i|*i>0){
                if let Some(id)=history[i-1].as_str().filter(|id|ids.contains(id)){return show(id,Some(i-1));}
            }
            Ok(Destination::Boundary("We’re at the first situation in this review."))
        },
        "repeat"=>current.filter(|id|ids.contains(id)).map(|id|Destination::Show(id.to_owned(),None)).ok_or("Open a review situation first.".into()),
        "show"=>{
            let target=command["target_id"].as_str().ok_or("Missing review destination.")?;
            if ids.contains(&target){return show(target,None);}
            let matching:Vec<_>=scripts.iter().filter(|s|s["change_ids"].as_array().is_some_and(|c|c.iter().any(|id|id==target)))
                .filter_map(|s|s["id"].as_str()).collect();
            let recent=history.iter().take(cursor.map_or(0,|i|i+1)).rev().filter_map(Value::as_str).find(|id|matching.contains(id));
            recent.or_else(||matching.first().copied()).map(|id|Destination::Show(id.to_owned(),None)).ok_or("That change is outside this review’s selection.".into())
        },
        _=>Err("Unknown review navigation action.".into())
    }
}
pub fn record_context(session:&mut Session,mut context:Value){
    let at=context["at_ms"].as_u64().unwrap_or_else(now);
    context["observed_until_ms"]=json!(at);
    if let Some(last)=session.review_context_events.last_mut(){
        let same=["script_id","url","build_id","dom"].iter().all(|key|last[*key]==context[*key]);
        // A capture gap is not proof that the browser stayed unchanged.
        if same&&at.saturating_sub(last["observed_until_ms"].as_u64().unwrap_or(0))<4500{
            last["observed_until_ms"]=json!(at);return;
        }
    }
    session.review_context_events.push(context);
}

impl Review {
    fn guided_process(&self,command:&str)->Command{
        let mut cmd=Command::new(self.project.join(".venv/Scripts/python.exe"));
        cmd.env("PYTHONPATH",self.project.join("feedback-app/scripts"));
        cmd.arg("-u").arg(self.project.join("prototypes/guided-review/scripts/review_handover.py")).arg(command);
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());platform::no_console(&mut cmd);cmd
    }
    fn guided_reader(&self,child:&mut Child,ctx:&egui::Context){
        let send=self.tx.clone();let context=ctx.clone();let epoch=self.session.started_at_ms;
        let generation=self.guided.browser_generation;
        if let Some(stdout)=child.stdout.take(){std::thread::spawn(move||{
            for line in BufReader::new(stdout).lines().map_while(Result::ok){
                if let Ok(mut v)=serde_json::from_str::<Value>(&line){v["_browser_generation"]=json!(generation);let _=send.send(Message::Guided(epoch,v));context.request_repaint();}
            }
            let _=send.send(Message::Guided(epoch,json!({"type":"worker_closed","_browser_generation":generation})));context.request_repaint();
        });}
    }
    fn prepare_handover(&mut self,ctx:&egui::Context){
        if !self.paused||report_view::has_content(&self.session)||self.guided.preparing{return;}
        let path=std::path::PathBuf::from(self.guided.input.trim());
        let result=(||->Result<(),String>{
            let plan:Value=if path.is_dir(){Value::Null}else{serde_json::from_slice(&std::fs::read(&path).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?};
            if plan["scripts"].is_array()&&plan["handover"]["build_id"].is_string(){
                self.session.review_plan=plan;self.save();self.guided.notice="Choose the changes, then open a scenario. The microphone stays paused.".into();return Ok(());
            }
            self.guided.preparing=true;
            let mut cmd=self.guided_process("prepare");
            cmd.arg(&path).arg("--output").arg(self.folder.join("prepared"));
            let send=self.tx.clone();let context=ctx.clone();let epoch=self.session.started_at_ms;
            std::thread::spawn(move||{
                match cmd.spawn(){
                    Ok(mut child)=>{
                        if let Some(stdout)=child.stdout.take(){for line in BufReader::new(stdout).lines().map_while(Result::ok){if let Ok(v)=serde_json::from_str::<Value>(&line){let _=send.send(Message::Guided(epoch,v));context.request_repaint();}}}
                        let status=child.wait();
                        let _=send.send(Message::Guided(epoch,json!({"type":"prepare_closed","success":status.is_ok_and(|s|s.success())})));context.request_repaint();
                    },Err(e)=>{let _=send.send(Message::Guided(epoch,json!({"type":"error","message":e.to_string()})));context.request_repaint();}
                }
            });Ok(())
        })();
        if let Err(e)=result{self.guided.preparing=false;self.guided.notice=e;}
    }
    fn show_scenario(&mut self,id:&str,ctx:&egui::Context){
        self.cancel_voice_navigation("Replaced by a manual selection.");
        self.open_scenario(id,None,None,ctx);
    }
    fn open_scenario(&mut self,id:&str,cursor:Option<usize>,event:Option<usize>,ctx:&egui::Context){
        if self.drawing||self.hold_mode||self.guided.busy{return;}
        let result=(||->Result<(),String>{
            if !scoped_scripts(&self.session.review_plan).iter().any(|s|s["id"]==id){return Err("This scenario includes changes outside your selection.".into());}
            self.save();
            if self.guided.child.is_none(){
                let mut cmd=self.guided_process("serve");cmd.arg(&self.folder).stdin(Stdio::piped());
                let mut child=cmd.spawn().map_err(|e|e.to_string())?;
                self.guided.input_pipe=child.stdin.take();self.guided_reader(&mut child,ctx);self.guided.child=Some(child);
            }
            self.guided.context_ready=false;
            self.guided.request(json!({"type":"show","script_id":id,"selected_change_ids":self.session.review_plan["selected_change_ids"]}),Duration::from_secs(30))?;
            let revision=self.session.review_plan["navigation"]["revision"].as_u64().unwrap_or(0)+1;
            if !self.session.review_plan["navigation"].is_object(){self.session.review_plan["navigation"]=json!({});}
            self.session.review_plan["navigation"]["revision"]=json!(revision);
            let next_cursor=cursor.unwrap_or_else(||self.session.review_plan["navigation"]["cursor"].as_u64().map_or(0,|i|i as usize+1));
            self.guided.pending_show=Some((id.into(),next_cursor,event));
            self.guided.busy=true;self.guided.notice="Opening the review situation…".into();Ok(())
        })();if let Err(e)=result{if let Some(i)=event{self.finish_navigation(i,"failed",&e);}self.guide_message(e);}
    }

    fn finish_navigation(&mut self,i:usize,status:&str,message:&str){
        if let Some(e)=self.session.review_navigation_events.get_mut(i){e["status"]=json!(status);e["message"]=json!(message);e["updated_at_ms"]=json!(now());self.dirty=true;}
    }
    fn cancel_voice_navigation(&mut self,message:&str){
        if let Some(v)=self.guided.pending_voice.take(){if let Some(i)=v["_event"].as_u64(){self.finish_navigation(i as usize,"canceled",message);}}
    }
    fn guide_message(&mut self,text:String){
        self.session.agent_updates.retain(|u|u.kind!="guide");
        self.session.agent_updates.push(AgentUpdate{id:format!("guide-{}",now()),at_ms:now(),text:text.clone(),item_id:None,kind:"guide".into(),in_reply_to:None,frame_id:None,confirmed:false});
        self.guided.notice=text;self.dirty=true;
    }
    pub fn guided_navigation(&mut self,mut command:Value){
        let id=command["note_id"].as_str().unwrap_or("");let quote=command["quote"].as_str().unwrap_or("");
        if quote.trim().is_empty()||self.session.review_navigation_events.iter().any(|e|e["note_id"]==id)
            ||!command["_fresh_ids"].as_array().is_some_and(|ids|ids.iter().any(|i|i==id))
            ||!self.session.transcript.iter().any(|t|t.note_id.as_deref()==Some(id)&&t.text.contains(quote)){return;}
        if destination(&self.session.review_plan,self.session.review_context_events.last().and_then(|c|c["script_id"].as_str()),&command).is_err(){return;}
        self.cancel_voice_navigation("Replaced by a newer spoken request.");
        let event=self.session.review_navigation_events.len();
        self.session.review_navigation_events.push(json!({"at_ms":now(),"note_id":id,"quote":quote,"action":command["action"],"target_id":command["target_id"],"status":"pending"}));
        command["_event"]=json!(event);self.dirty=true;
        if command["_eligible"]!=true {self.finish_navigation(event,"canceled","The conversation moved on before navigation was ready.");return;}
        self.guided.pending_voice=Some(command);
    }

    fn voice_navigation_tick(&mut self,ctx:&egui::Context){
        let Some(command)=self.guided.pending_voice.as_ref()else{return;};
        let context=navigation_context(&self.session);
        if self.paused||self.session.ended_at_ms.is_some()||self.ending.is_some()
            ||command["_epoch"]!=self.voice_epoch||command["_input_revision"]!=self.partner.input_revision
            ||command["_context"]["revision"]!=context["revision"]
            ||command["_context"]["scenarios"]!=context["scenarios"]
            ||now().saturating_sub(command["_dispatched_at_ms"].as_u64().unwrap_or(0))>10000 {
            self.cancel_voice_navigation("Navigation expired or the review changed.");return;
        }
        if self.drawing||self.hold_mode||self.guided.busy||!self.partner.partial.is_empty()||self.conversation.speech.is_some(){return;}
        let command=self.guided.pending_voice.take().unwrap();let event=command["_event"].as_u64().unwrap()as usize;
        let current=self.session.review_context_events.last().and_then(|c|c["script_id"].as_str());
        match destination(&self.session.review_plan,current,&command){
            Ok(Destination::Show(id,cursor))=>{self.finish_navigation(event,"opening","Opening the requested situation.");self.open_scenario(&id,cursor,Some(event),ctx);},
            Ok(Destination::Stay)=>{self.finish_navigation(event,"completed","Stayed on this situation.");self.guide_message("Sure, let’s stay here.".into());},
            Ok(Destination::Boundary(text))=>{self.finish_navigation(event,"completed",text);self.guide_message(text.into());},
            Err(e)=>{self.finish_navigation(event,"failed",&e);self.guide_message(e);}
        }
    }
    pub fn guided_export(&mut self,ctx:&egui::Context){
        if self.guided.exporting||self.session.ended_at_ms.is_none(){return;}
        self.guided.auto_export=false;self.save();self.guided.exporting=true;self.guided.notice="Preparing feedback for the builders…".into();
        let mut cmd=self.guided_process("export");cmd.arg(&self.folder);
        let send=self.tx.clone();let context=ctx.clone();let epoch=self.session.started_at_ms;
        std::thread::spawn(move||{
            match cmd.output(){
                Ok(out)=>{
                    for line in String::from_utf8_lossy(&out.stdout).lines(){if let Ok(v)=serde_json::from_str::<Value>(line){let _=send.send(Message::Guided(epoch,v));}}
                    let _=send.send(Message::Guided(epoch,json!({"type":"export_closed","success":out.status.success()})));
                },Err(e)=>{let _=send.send(Message::Guided(epoch,json!({"type":"error","message":e.to_string()})));}
            }context.request_repaint();
        });
    }
    pub fn guided_event(&mut self,v:Value){
        if v["_browser_generation"].as_u64().is_some_and(|g|g!=self.guided.browser_generation){return;}
        if let Some(id)=v["request_id"].as_u64(){
            if self.guided.active_request.as_ref().is_none_or(|(current,_,_)|*current!=id){return;}
        }
        if matches!(v["type"].as_str(),Some("context"|"idle"|"error"|"worker_closed")){
            self.guided.active_request=None;
        }
        match v["type"].as_str().unwrap_or(""){
            "prepared"=>{self.guided.preparing=false;self.session.review_plan=v["plan"].clone();self.guided.notice="Your review is ready. Choose changes and open a scenario.".into();self.dirty=true;}
            "context"=>{
                if self.guided.pending_show.as_ref().is_some_and(|(id,_,_)|v["context"]["script_id"]==*id){
                    let (id,cursor,event)=self.guided.pending_show.take().unwrap();
                    let mut history=self.session.review_plan["navigation"]["history"].as_array().cloned().unwrap_or_default();
                    history.truncate(cursor);history.push(json!(id));
                    // Going back keeps forward history; only a new destination branches it.
                    let old=self.session.review_plan["navigation"]["history"].as_array().cloned().unwrap_or_default();
                    if old.get(cursor)==Some(&json!(id)){history=old;}
                    self.session.review_plan["navigation"]["history"]=json!(history);
                    self.session.review_plan["navigation"]["cursor"]=json!(cursor);
                    if let Some(i)=event{self.finish_navigation(i,"completed","Review situation opened.");}
                }
                let changed=self.session.review_context_events.last().is_none_or(|e|e["script_id"]!=v["context"]["script_id"]);
                if changed {
                    let text=v["context"]["prompt"].as_str().unwrap_or("").to_owned();
                    self.session.agent_updates.retain(|u|u.kind!="guide");
                    self.session.agent_updates.push(AgentUpdate{id:format!("guide-{}",now()),item_id:None,kind:"guide".into(),in_reply_to:None,at_ms:now(),text:text.clone(),frame_id:None,confirmed:false});
                    self.session.review_events.push(ReviewEvent{at_ms:now(),kind:"scenario".into(),text,related_id:None});
                }
                self.guided.context_ready=true;self.guided.busy=false;self.guided.last_poll=Some(Instant::now());self.guided.notice=v["context"]["prompt"].as_str().unwrap_or("").into();record_context(&mut self.session,v["context"].clone());self.dirty=true;}
            "idle"=>{self.guided.busy=false;self.guided.context_ready=false;self.guided.last_poll=Some(Instant::now());}
            "progress"=>self.guided.notice=v["message"].as_str().unwrap_or("").into(),
            "error"=>{if let Some((_,_,Some(i)))=self.guided.pending_show.take(){self.finish_navigation(i,"failed",v["message"].as_str().unwrap_or("Navigation failed."));}if v["build_mismatch"].is_object(){record_context(&mut self.session,v["build_mismatch"].clone());self.dirty=true;}self.guided.context_ready=false;self.guided.busy=false;self.guided.preparing=false;self.guided.exporting=false;self.guide_message(v["message"].as_str().unwrap_or("Could not complete the review action.").into());}
            "exported"=>{self.session.review_plan["feedback_handoff_path"]=v["path"].clone();self.session.review_plan["feedback_items"]=v["feedback"]["items"].clone();self.dirty=true;self.guided.exporting=false;self.guided.notice=format!("Feedback ready: {}",v["path"].as_str().unwrap_or(""));}
            "prepare_closed"=>{self.guided.preparing=false;if v["success"]==false&&self.guided.notice.is_empty(){self.guided.notice="Preparation did not finish. Try again.".into();}}
            "export_closed"=>self.guided.exporting=false,
            "worker_closed"=>{if let Some((_,_,Some(i)))=self.guided.pending_show.take(){self.finish_navigation(i,"failed","The review browser closed.");}self.guided.target_confirmed=false;if !self.paused{self.paused=true;self.stop_speech();}self.guided.close_browser();self.guide_message("The review browser closed. Your feedback is saved; open a situation to continue.".into());}
            _=>{}
        }
    }
    pub fn guided_tick(&mut self,ctx:&egui::Context){
        if self.guided.active_request.as_ref().is_some_and(|(_,at,timeout)|at.elapsed()>*timeout){
            let message="The preview stopped responding. Your feedback is saved. Reopen a situation, then resume the review.";
            if let Some((_,_,Some(i)))=self.guided.pending_show.take(){self.finish_navigation(i,"failed",message);}
            self.cancel_voice_navigation(message);self.guided.target_confirmed=false;
            self.guided.close_browser();
            if !self.paused{self.paused=true;self.stop_speech();}
            self.guide_message(message.into());
        }
        if self.guided.active_request.is_some(){ctx.request_repaint_after(Duration::from_millis(100));}
        self.voice_navigation_tick(ctx);
        if self.guided.auto_export && self.session.ended_at_ms.is_some() && self.session.final_report.is_object() && !self.model_busy && !self.final_report_pending && !self.guided.exporting {self.guided_export(ctx);}
        if self.guided.auto_load{self.guided.auto_load=false;self.prepare_handover(ctx);}
        if self.guided.child.is_some()&&self.guided.context_ready&&!self.guided.busy&&!self.drawing&&!self.hold_mode&&!self.paused&&self.session.ended_at_ms.is_none()
            &&self.guided.last_poll.is_none_or(|t|t.elapsed()>Duration::from_secs(2)){
            if let Err(e)=self.guided.request(json!({"type":"observe"}),Duration::from_secs(8)){
                self.guided_event(json!({"type":"error","message":e}));
            }
            self.guided.last_poll=Some(Instant::now());
        }
    }
    pub fn guided_controls(&mut self,ctx:&egui::Context){
        let plan=self.session.review_plan.clone();let locked=report_view::has_started(&self.session)||self.guided.child.is_some();
        let mut show=None;let mut prepare=false;let mut export=false;
        egui::TopBottomPanel::top("prepared-review-agenda").frame(egui::Frame::NONE.fill(o::PAPER).inner_margin(16.)).show(ctx,|ui|{
            if plan["scripts"].is_array(){
                ui.horizontal(|ui|{ui.label(RichText::new("Prepared review").font(o::display(18.)).color(o::INK));ui.small(format!("Build {}",plan["handover"]["build_id"].as_str().unwrap_or("unverified")));});
                let changes=plan["handover"]["changes"].as_array().cloned().unwrap_or_default();
                let mut selected=plan["selected_change_ids"].as_array().cloned().unwrap_or_default();
                ui.add_enabled_ui(!locked,|ui|{ui.horizontal_wrapped(|ui|{
                    if ui.small_button("All changes").clicked(){selected=changes.iter().map(|c|c["id"].clone()).collect();}
                    for c in changes{let mut checked=selected.contains(&c["id"]);if ui.checkbox(&mut checked,c["title"].as_str().unwrap_or("Change")).changed(){if checked{selected.push(c["id"].clone());}else{selected.retain(|id|id!=&c["id"]);}}}
                });});
                if selected!=plan["selected_change_ids"].as_array().cloned().unwrap_or_default(){self.session.review_plan["selected_change_ids"]=json!(selected);self.dirty=true;}
                let scripts=scoped_scripts(&self.session.review_plan);
                ui.horizontal_wrapped(|ui|{for s in &scripts{if report_view::button(ui,s["title"].as_str().unwrap_or("Show scenario"),!self.guided.busy,false).clicked()&&!self.guided.busy{show=s["id"].as_str().map(str::to_owned);}}});
                if scripts.is_empty(){ui.small("Select changes with a prepared scenario, or prepare a broader review.");}
                else{ui.small("While listening: say ‘show me the next thing’, ‘go back’, or name a flow.");}
                if let Some(c)=self.session.review_context_events.last(){
                    let title=plan["scripts"].as_array().into_iter().flatten().find(|s|s["id"]==c["script_id"]).and_then(|s|s["title"].as_str()).unwrap_or("Exploring");
                    ui.small(format!("Now: {title} · {}",c["url"].as_str().unwrap_or("")));
                }
                if self.session.ended_at_ms.is_some()&&!self.model_busy&&!self.final_report_pending{
                    if report_view::button(ui,"Export feedback for builders",!self.guided.exporting,true).clicked()&&!self.guided.exporting{export=true;}
                }
                if self.session.review_plan["feedback_items"].is_array(){
                    egui::CollapsingHeader::new("Feedback by change").show(ui,|ui|{egui::ScrollArea::vertical().max_height(140.).show(ui,|ui|{
                        for item in self.session.review_plan["feedback_items"].as_array().into_iter().flatten(){
                            ui.label(RichText::new(item["title"].as_str().unwrap_or("Feedback")).font(o::body(13.)));
                            let names:Vec<_>=item["change_ids"].as_array().into_iter().flatten().filter_map(|id|plan["handover"]["changes"].as_array().into_iter().flatten().find(|c|c["id"]==*id).and_then(|c|c["title"].as_str())).collect();
                            ui.small(if names.is_empty(){format!("{} · Unassigned",item["scope"].as_str().unwrap_or(""))}else{names.join(", ")});
                        }
                    });});
                }
                egui::CollapsingHeader::new("Preparation notes").show(ui,|ui|{for n in plan["preparation_notes"].as_array().into_iter().flatten(){ui.small(n.as_str().unwrap_or(""));}if plan["handover"]["build_probe"].is_null(){ui.small("The preview does not expose a build marker. Its revision cannot be verified automatically.");}});
            }else{
                egui::CollapsingHeader::new("Review an implementation handover").default_open(!self.guided.input.is_empty()).show(ui,|ui|{
                    ui.horizontal(|ui|{ui.add_enabled(!locked,egui::TextEdit::singleline(&mut self.guided.input).hint_text("Handover file or inbox folder from your agent").desired_width(450.));
                        if report_view::button(ui,"Prepare review",!locked&&!self.guided.preparing,true).clicked()&&!locked&&!self.guided.preparing{prepare=true;}});
                    ui.small("Pulse explores the preview and prepares a few situations for your review. Start the microphone when you are ready.");
                });
            }
            if !self.guided.notice.is_empty(){ui.add_space(5.);ui.label(RichText::new(&self.guided.notice).font(o::body(12.)).color(o::MUTED));}
        });
        if prepare{self.prepare_handover(ctx);}if let Some(id)=show{self.show_scenario(&id,ctx);}if export{self.guided_export(ctx);}
    }
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn mixed_scenario_does_not_broaden_selection(){
        let p=json!({"selected_change_ids":["a"],"scripts":[{"id":"one","change_ids":["a"]},{"id":"both","change_ids":["a","b"]}]});
        assert_eq!(scoped_scripts(&p).len(),1);
    }
    #[test]fn unchanged_context_is_coalesced_but_drawing_gaps_are_not_filled(){
        let mut s=Session::default();
        for at in [1000,3000,12000]{record_context(&mut s,json!({"at_ms":at,"script_id":"a","url":"u","dom":"same","build_id":"v1"}));}
        assert_eq!(s.review_context_events.len(),2);assert_eq!(s.review_context_events[0]["observed_until_ms"],3000);
    }
    #[test]fn browser_failure_and_idle_unlock_controls_and_stop_context_polls(){
        let mut r=crate::feedback_checks::review();r.guided.busy=true;r.guided.context_ready=true;
        r.guided.active_request=Some((2,Instant::now(),Duration::from_secs(8)));
        r.guided_event(json!({"type":"error","request_id":2,"message":"I couldn’t reach the preview."}));
        assert!(!r.guided.busy&&!r.guided.context_ready&&r.guided.active_request.is_none());
        assert_eq!(r.session.agent_updates.last().unwrap().text,"I couldn’t reach the preview.");
        r.guided.busy=true;r.guided.active_request=Some((3,Instant::now(),Duration::from_secs(8)));
        r.guided_event(json!({"type":"idle","request_id":3}));
        assert!(!r.guided.busy&&r.guided.active_request.is_none());
    }
    #[test]fn stalled_browser_times_out_and_old_replies_cannot_revive_it(){
        let mut r=crate::feedback_checks::review();r.guided.busy=true;r.guided.context_ready=true;
        r.guided.active_request=Some((7,Instant::now()-Duration::from_secs(9),Duration::from_secs(8)));
        r.guided.pending_show=Some(("a".into(),0,Some(0)));
        r.session.review_navigation_events.push(json!({"status":"opening"}));
        r.guided_tick(&egui::Context::default());
        assert!(r.paused&&!r.guided.busy&&r.guided.active_request.is_none());
        assert_eq!(r.session.review_navigation_events[0]["status"],"failed");
        assert!(r.guided.notice.contains("stopped responding"));
        r.guided_event(json!({"type":"context","_browser_generation":0,"request_id":7,"context":{"script_id":"a"}}));
        assert!(r.session.review_context_events.is_empty()&&!r.guided.context_ready);
        r.guided_event(json!({"type":"worker_closed","_browser_generation":0}));
        assert!(r.guided.notice.contains("stopped responding"));
    }
    fn plan()->Value{
        json!({"handover":{"changes":[{"id":"invites","title":"Invite collaborators"},{"id":"pricing","title":"Annual pricing"}]},
            "selected_change_ids":["invites","pricing"],"scripts":[
                {"id":"a","title":"Invitation confirmation","review_prompt":"Is the confirmation clear?","change_ids":["invites"]},
                {"id":"b","title":"Existing member","review_prompt":"Is the guidance useful?","change_ids":["invites"]},
                {"id":"c","title":"Annual billing","review_prompt":"Is the price clear?","change_ids":["pricing"]}],
            "navigation":{"revision":3,"history":["a","b","c"],"cursor":2}})
    }
    #[test]fn navigation_uses_selected_agenda_and_real_visit_history(){
        let p=plan();
        assert_eq!(destination(&p,None,&json!({"action":"next"})),Ok(Destination::Show("a".into(),None)));
        assert_eq!(destination(&p,Some("a"),&json!({"action":"next"})),Ok(Destination::Show("b".into(),None)));
        assert_eq!(destination(&p,Some("c"),&json!({"action":"back"})),Ok(Destination::Show("b".into(),Some(1))));
        let mut back=p.clone();back["navigation"]["cursor"]=json!(1);
        assert_eq!(destination(&back,Some("b"),&json!({"action":"back"})),Ok(Destination::Show("a".into(),Some(0))));
        assert_eq!(destination(&p,Some("c"),&json!({"action":"show","target_id":"invites"})),Ok(Destination::Show("b".into(),None)));
        assert_eq!(destination(&p,Some("c"),&json!({"action":"repeat"})),Ok(Destination::Show("c".into(),None)));
        assert!(matches!(destination(&p,Some("c"),&json!({"action":"next"})),Ok(Destination::Boundary(_))));
        back["selected_change_ids"]=json!(["pricing"]);
        assert!(destination(&back,Some("c"),&json!({"action":"show","target_id":"invites"})).is_err());
    }
    fn request(r:&mut Review,text:&str,action:&str,target:Value)->Value{
        r.session.add_note(text.into(),"Idea".into(),"You",None,None,"Generated navigation test");
        let id=r.session.notes.last().unwrap().id.clone();
        r.session.transcript.push(Transcript{note_id:Some(id.clone()),text:text.into(),at_ms:now(),started_at_ms:now(),ended_at_ms:now(),in_reply_to:None,frame_id:None,confidence:1.,words:vec![],visual_frames:vec![]});
        json!({"action":action,"target_id":target,"note_id":id,"quote":text,"_eligible":true,
            "_context":navigation_context(&r.session),"_fresh_ids":[id],"_input_revision":r.partner.input_revision,
            "_epoch":r.voice_epoch,"_dispatched_at_ms":now()})
    }
    #[test]fn spoken_navigation_defers_during_drawing_and_cancels_on_new_intent(){
        let mut r=crate::feedback_checks::review();r.session.review_plan=plan();r.drawing=true;
        let command=request(&mut r,"Show me the next thing.","next",Value::Null);
        r.guided_navigation(command.clone());r.voice_navigation_tick(&egui::Context::default());
        assert!(r.guided.pending_voice.is_some()&&r.guided.child.is_none());
        r.guided_navigation(command);assert_eq!(r.session.review_navigation_events.len(),1);
        r.partner.input_revision+=1;r.voice_navigation_tick(&egui::Context::default());
        assert!(r.guided.pending_voice.is_none()&&r.guided.child.is_none());
        assert_eq!(r.session.review_navigation_events[0]["status"],"canceled");
        assert_eq!(r.session.transcript[0].text,"Show me the next thing.");
    }
    #[test]fn pause_scope_revision_and_expiry_each_cancel_a_queued_command(){
        for guard in 0..4 {
            let mut r=crate::feedback_checks::review();r.session.review_plan=plan();r.drawing=true;
            let mut command=request(&mut r,"Show invitations.","show",json!("invites"));
            if guard==3{command["_dispatched_at_ms"]=json!(now()-11000);}
            r.guided_navigation(command);
            match guard{0=>r.paused=true,1=>r.session.review_plan["navigation"]["revision"]=json!(4),
                2=>r.session.review_plan["selected_change_ids"]=json!(["pricing"]),_=>{}}
            r.voice_navigation_tick(&egui::Context::default());
            assert!(r.guided.pending_voice.is_none()&&r.guided.child.is_none());
            assert_eq!(r.session.review_navigation_events[0]["status"],"canceled");
        }
    }
    #[test]fn completed_back_navigation_preserves_history_and_acknowledges_only_success(){
        let mut r=crate::feedback_checks::review();r.session.review_plan=plan();
        r.guided.pending_show=Some(("b".into(),1,Some(0)));
        r.session.review_navigation_events.push(json!({"status":"opening"}));
        r.guided_event(json!({"type":"context","context":{"script_id":"b","at_ms":now(),"prompt":"Check the member warning."}}));
        assert_eq!(r.session.review_plan["navigation"]["history"],json!(["a","b","c"]));
        assert_eq!(r.session.review_plan["navigation"]["cursor"],1);
        assert_eq!(r.session.review_navigation_events[0]["status"],"completed");
        r.guided.pending_show=Some(("a".into(),0,Some(0)));
        r.guided_event(json!({"type":"error","message":"The preview build changed."}));
        assert_eq!(r.session.review_plan["navigation"]["cursor"],1);
        assert_eq!(r.session.review_navigation_events[0]["status"],"failed");
    }
    #[test]
    #[ignore="Opens the generated Playwright preview; set PULSE_GUIDED_PLAN to its prepared plan."]
    fn browser_executes_native_spoken_commands(){
        let path=std::env::var("PULSE_GUIDED_PLAN").expect("Set PULSE_GUIDED_PLAN");
        let mut r=crate::feedback_checks::review();r.project=crate::runtime_paths::project();
        r.session.review_plan=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let ctx=egui::Context::default();
        for (speech,action,target,expected) in [
            ("Show me the next thing.","next",Value::Null,"invite-confirmation"),
            ("Take me to annual pricing.","show",json!("annual-pricing"),"annual-trial"),
            ("Go back to the invitation flow.","show",json!("invite-flow"),"invite-confirmation"),
            ("Go back to the previous situation.","back",Value::Null,"annual-trial"),
        ] {
            let command=request(&mut r,speech,action,target);r.guided_navigation(command);r.voice_navigation_tick(&ctx);
            let began=Instant::now();
            while r.guided.busy&&began.elapsed()<Duration::from_secs(25){
                if let Ok(Message::Guided(_,v))=r.rx.recv_timeout(Duration::from_millis(200)){r.guided_event(v);}
            }
            assert!(!r.guided.busy,"Browser did not finish: {}",r.guided.notice);
            assert_eq!(r.session.review_context_events.last().unwrap()["script_id"],expected);
            assert_eq!(r.session.review_navigation_events.last().unwrap()["status"],"completed","{}",r.guided.notice);
            if expected=="annual-trial"{assert!(r.session.review_context_events.last().unwrap()["url"].as_str().unwrap().contains("pricing"));}
        }
        let count=r.session.review_navigation_events.len();
        assert_eq!(count,4);r.guided=State::default();let _=std::fs::remove_dir_all(&r.folder);
    }
}
