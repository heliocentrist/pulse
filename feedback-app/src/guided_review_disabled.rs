//! The feedback deliverable does not compile the guided-review prototype.
use crate::{model::Session,Review};
use eframe::egui;
use serde_json::Value;
#[derive(Default)]
pub struct State {pub preparing:bool,pub exporting:bool,pub auto_export:bool,pub target_confirmed:bool}
impl State {pub fn initial()->Self{Self::default()}}
pub fn scoped_scripts(_: &Value)->Vec<Value>{vec![]}
pub fn navigation_context(_: &Session)->Value{Value::Null}
impl Review {
    pub fn guided_tick(&mut self,_:&egui::Context){}
    pub fn guided_event(&mut self,_:Value){}
    pub fn guided_navigation(&mut self,_:Value){}
    pub fn guided_controls(&mut self,_:&egui::Context){}
}
