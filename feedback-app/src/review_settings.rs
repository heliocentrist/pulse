use crate::{capture_settings::CaptureMode, object_ui as o, review_target::Target, Message};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
#[derive(Default)]
pub struct Settings {
    pub open: bool,
    pub targets: Vec<Target>,
    pub status: String,
    pub checking: bool,
    pub codex_connected: bool,
    pub backend: String,
    pub begin_review: bool,
    selected: Option<Target>,
    mode: Option<CaptureMode>,
    pub thumbnail_epoch: Arc<AtomicU64>,
    loading: bool,
    thumbnails: HashMap<usize, egui::TextureHandle>,
    unavailable: HashSet<usize>,
}
#[derive(Default)]
pub struct Action {
    pub target: Option<Target>,
    pub refresh: bool,
    pub check: bool,
    pub backend: Option<String>,
    pub start: bool,
}
impl Settings {
    pub fn refresh_targets(&mut self, targets: Vec<Target>) {
        self.cancel_thumbnails();
        self.targets = targets;
        self.loading = false;
        self.thumbnails.clear();
        self.unavailable.clear();
        self.selected = None;
    }
    pub fn cancel_thumbnails(&mut self) {
        self.thumbnail_epoch.fetch_add(1, Ordering::Relaxed);
    }
    pub fn thumbnail(
        &mut self,
        epoch: u64,
        index: usize,
        image: Result<egui::ColorImage, String>,
        ctx: &egui::Context,
    ) {
        if self.open && epoch == self.thumbnail_epoch.load(Ordering::Relaxed) {
            match image {
                Ok(image) => {
                    self.thumbnails.insert(
                        index,
                        ctx.load_texture(
                            format!("target-{epoch}-{index}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        ),
                    );
                }
                Err(_) => {
                    self.unavailable.insert(index);
                }
            }
        }
    }
    pub fn prepare_thumbnails(&mut self, tx: mpsc::Sender<Message>, ctx: egui::Context) {
        if !self.open || self.loading {
            return;
        }
        self.loading = true;
        let targets = self.targets.clone();
        let cancel = self.thumbnail_epoch.clone();
        let epoch = cancel.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            crate::platform::background_priority();
            for (index, target) in targets.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) != epoch {
                    break;
                }
                if target.mode != CaptureMode::SelectedWindow {
                    continue;
                }
                let image = crate::platform::target_thumbnail(&target);
                if cancel.load(Ordering::Relaxed) != epoch {
                    break;
                }
                let _ = tx.send(Message::TargetThumbnail(epoch, index, image));
                ctx.request_repaint();
            }
            crate::platform::release_capture();
        });
    }
    pub fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::default();
        if !self.open {
            return action;
        }
        let start = self.begin_review;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("review-settings"),
            egui::ViewportBuilder::default().with_title(if start{"Pulse — Choose what to review"}else{"Pulse — Review settings"})
                .with_inner_size([720.,600.]).with_min_inner_size([580.,480.]).with_window_level(egui::WindowLevel::AlwaysOnTop),|ctx,_|{
            if ctx.input(|i|i.viewport().close_requested()||i.key_pressed(egui::Key::Escape)){
                self.open=false;self.begin_review=false;self.cancel_thumbnails();ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));return;
            }
            egui::TopBottomPanel::bottom("target-picker-actions").frame(egui::Frame::NONE.fill(o::PANEL).inner_margin(egui::Margin::symmetric(24,14))).show(ctx,|ui|{
                ui.horizontal(|ui|{
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if start{
                            let ready=self.selected.as_ref().is_some_and(|t|t.mode!=CaptureMode::SelectedWindow||self.targets.iter().position(|x|x==t).is_some_and(|i|self.thumbnails.contains_key(&i)));
                            if o::button(ui,"Start review",ready,true).clicked()&&ready{action.target=self.selected.clone();action.start=true;}
                            if o::button(ui,"Cancel",true,false).clicked(){self.open=false;self.begin_review=false;self.cancel_thumbnails();}
                        }else if o::button(ui,"Done",true,true).clicked(){self.open=false;self.cancel_thumbnails();}
                    });
                });
                if !self.status.is_empty(){ui.add_space(6.);ui.add(egui::Label::new(egui::RichText::new(&self.status).font(o::body(12.)).color(o::MUTED)).wrap());}
            });
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(o::PAPER).inner_margin(24)).show(ctx,|ui|{
                o::enter(ui,"picker-enter",crate::platform::reduce_motion());
                ui.label(egui::RichText::new(if start{"Choose what to review"}else{"Review settings"}).font(o::display(22.)).color(o::INK));
                ui.add_space(4.);ui.label(egui::RichText::new("Pulse sees only what you choose.").font(o::body(12.)).color(o::MUTED));ui.add_space(16.);
                let mut mode=self.mode.unwrap_or(CaptureMode::SelectedWindow);
                ui.horizontal(|ui|{
                    for(value,label)in [(CaptureMode::SelectedWindow,"Window"),(CaptureMode::FullScreen,"Screen"),(CaptureMode::BrowserTab,"Browser tab")]{if cfg!(target_os="macos")&&value==CaptureMode::BrowserTab{continue;}if o::tab(ui,label,mode==value).clicked(){mode=value;}}
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if o::button(ui,"Refresh",true,false).clicked(){action.refresh=true;}});
                });if self.mode.unwrap_or(CaptureMode::SelectedWindow)!=mode{self.selected=None;}self.mode=Some(mode);ui.add_space(14.);
                let entries:Vec<_>=self.targets.iter().enumerate().filter(|(_,t)|t.mode==mode).map(|(i,t)|(i,t.clone())).collect();
                let extra=if start{0.}else{82.};
                egui::ScrollArea::vertical().id_salt("target-thumbnails").max_height((ui.available_height()-extra).max(140.)).auto_shrink([false,false]).show(ui,|ui|{
                    let width=(ui.available_width()-14.)/2.;
                    for row in entries.chunks(2){ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=14.;for(index,target)in row{
                        ui.push_id(index,|ui|{
                            let height=width*0.56+38.;
                            let(rect,response)=ui.allocate_exact_size(Vec2::new(width,height),egui::Sense::click());
                            response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::Button,true,self.selected.as_ref()==Some(target),&target.title));
                            let selected=self.selected.as_ref()==Some(target);
                            let hover=ctx.animate_bool_with_time(response.id.with("hover"),response.hovered(),0.10);
                            let down=ctx.animate_bool_with_time(response.id.with("press"),response.is_pointer_button_down_on(),0.06);
                            let preview=Rect::from_min_size(rect.min+Vec2::new(1.,1.+down),Vec2::new(width-2.,width*0.56));
                            ui.painter().rect_filled(preview,5.,o::mix(o::PANEL,Color32::WHITE,hover*0.8));
                            if let Some(texture)=self.thumbnails.get(index){
                                let size=texture.size_vec2();let scale=(preview.width()/size.x).min(preview.height()/size.y);
                                ui.painter().image(texture.id(),Rect::from_center_size(preview.center(),size*scale),Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
                            }else{ui.painter().text(preview.center(),egui::Align2::CENTER_CENTER,match mode{CaptureMode::SelectedWindow if self.unavailable.contains(index)=>"Preview unavailable",CaptureMode::SelectedWindow=>"Loading preview…",CaptureMode::BrowserTab=>"Browser tab",_=>"Entire screen"},o::body(13.),o::MUTED);}
                            ui.painter().rect_stroke(preview.expand(1.),6.,Stroke::new(if selected{1.5}else{1_f32},if selected{o::INK}else{o::mix(o::LINE,o::MUTED,hover)}),egui::StrokeKind::Inside);
                            if selected{let c=preview.right_top();ui.painter().add(egui::Shape::convex_polygon(vec![c-Vec2::new(28.,0.),c,c+Vec2::new(0.,28.)],o::ORANGE,Stroke::NONE));o::icon(ui.painter(),Rect::from_center_size(c+Vec2::new(-8.,8.),Vec2::splat(12.)),o::Icon::Check,Color32::WHITE);}
                            let title=target.title.trim_end_matches(" - Google Chrome");
                            ui.painter().with_clip_rect(Rect::from_min_max(Pos2::new(rect.left()+2.,preview.bottom()+6.),rect.max-Vec2::new(3.,0.))).text(Pos2::new(rect.left()+3.,preview.bottom()+18.),egui::Align2::LEFT_CENTER,title,o::body(12.),o::INK);
                            if response.has_focus(){ui.painter().rect_stroke(preview.expand(3.),7.,Stroke::new(1_f32,o::ORANGE),egui::StrokeKind::Outside);}
                            if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&target.title).clicked(){self.selected=Some(target.clone());if !start{action.target=Some(target.clone());}}
                        });
                    }});ui.add_space(12.);}
                    if entries.is_empty(){ui.add_space(20.);ui.label(if mode==CaptureMode::BrowserTab{"Enable the Pulse extension on the tab, then refresh."}else{if cfg!(target_os="macos"){"No available windows. Allow Pulse Screen Recording in System Settings, open or restore your window, then Refresh."}else{"No available windows. Open or restore the window, then refresh."}});}
                });
                if !start{
                    ui.add_space(10.);egui::CollapsingHeader::new("AI connection").show(ui,|ui|{
                        ui.horizontal(|ui|{if ui.selectable_label(self.backend!="codex","OpenRouter").clicked(){action.backend=Some("openrouter".into());}if ui.selectable_label(self.backend=="codex","Codex · ChatGPT plan").clicked()&&self.codex_connected{action.backend=Some("codex".into());}});
                        if ui.add_enabled(!self.checking,egui::Button::new(if self.checking{"Checking Codex…"}else{"Check local Codex connection"})).clicked(){action.check=true;self.checking=true;}
                        if self.codex_connected{ui.small("Pulse chooses a tested model for each task automatically.");if ui.button(if self.backend=="codex"{"Reconnect Codex"}else{"Use Codex for review models"}).clicked(){action.backend=Some("codex".into());}}
                        ui.small("Codex uses your local sign-in and plan limits. Speech remains on AssemblyAI.");
                    });
                }
            });
        });
        action
    }
}
