#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui::{self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use serde_json::Value;
use std::{sync::Arc, time::{Duration, Instant}};
include!(concat!(env!("OUT_DIR"), "/frames.rs"));

const BG: Color32 = Color32::from_rgb(11,12,15);
const BAR: Color32 = Color32::from_rgb(22,24,21);
const FIELD: Color32 = Color32::from_rgb(22,23,26);
const LINE: Color32 = Color32::from_rgb(51,52,56);
const FG: Color32 = Color32::from_rgb(231,232,233);
const MUTED: Color32 = Color32::from_rgb(168,170,173);
const WHITE: Color32 = Color32::from_rgb(222,223,222);
const ERROR: Color32 = Color32::from_rgb(229,184,180);
const LOCALES: [&str;5] = ["en","pt-BR","fr","ko","es-419"];
const LOCALE_NAMES: [&str;5] = ["English","Português (Brasil)","Français","한국어","Español (Latinoamérica)"];

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Step { Language, Graphics, Options, Confirm, Progress, Finished, Cancelled }
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Mode { Install, Remove }
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Graphics { Auto, Full, Light }
impl Graphics { fn key(self)-> &'static str { match self {Self::Auto=>"auto",Self::Full=>"full",Self::Light=>"light"} } }

struct Session {
    mode: Mode, step: Step, locale: usize, graphics: Graphics, directory: String,
    desktop: bool, startup: bool, purge: bool, progress: u8, began: Option<Instant>,
}
impl Session {
    fn new(mode:Mode,locale:usize)->Self {
        let base=std::env::var("LOCALAPPDATA").unwrap_or_else(|_|r"C:\Users\User\AppData\Local".into());
        Self{mode,step:if mode==Mode::Install{Step::Language}else{Step::Options},locale,graphics:Graphics::Auto,
            directory:format!("{base}\\Programs\\Mochy Desktop"),desktop:true,startup:false,purge:false,progress:0,began:None}
    }
    fn start(&mut self) {self.step=Step::Progress;self.progress=0;self.began=Some(Instant::now());}
    fn cancel(&mut self) {
        if self.step==Step::Progress && (self.mode==Mode::Install || self.progress<30) {
            self.step=Step::Cancelled;self.began=None;
        }
    }
    fn tick(&mut self) {
        if self.step==Step::Progress {
            // This executable is deliberately a visual preview. It never touches installation or user data.
            self.progress=(self.began.map(|t| t.elapsed().as_millis()*100/4800).unwrap_or(0)).min(100) as u8;
            if self.progress==100 {self.step=Step::Finished;self.began=None;}
        }
    }
    fn begin_remove(&mut self){if self.purge {self.step=Step::Confirm;}else{self.start();}}
}

struct App {
    s:Session, installer:Value, remove:Value, motion:bool, changed:Instant, previous:Step,
    texture:Option<egui::TextureHandle>, logo:egui::TextureHandle, frame_key:(u8,usize),
}
impl App {
    fn new(cc:&eframe::CreationContext<'_>)->Self{
        let mut fonts=FontDefinitions::default();
        fn add(def:&mut FontDefinitions,name:&str,bytes:&'static [u8]) {
            def.font_data.insert(name.into(),Arc::new(FontData::from_static(bytes)));
        }
        add(&mut fonts,"Inter",include_bytes!("../assets/inter-400Regular.ttf"));
        add(&mut fonts,"InterBold",include_bytes!("../assets/inter-700Bold.ttf"));
        add(&mut fonts,"Korean",include_bytes!("../assets/kr.ttf"));
        add(&mut fonts,"KoreanBold",include_bytes!("../assets/kr-bold.ttf"));
        let normal=fonts.families.get_mut(&FontFamily::Proportional).unwrap();
        normal.insert(0,"Korean".into());normal.insert(0,"Inter".into());
        fonts.families.insert(FontFamily::Name("bold".into()),vec!["InterBold".into(),"KoreanBold".into(),"Inter".into(),"Korean".into()]);
        cc.egui_ctx.set_fonts(fonts);
        let mut visuals=egui::Visuals::dark();
        visuals.panel_fill=BG;visuals.override_text_color=Some(FG);
        visuals.widgets.inactive.bg_fill=FIELD;visuals.widgets.inactive.bg_stroke=Stroke::new(1.,LINE);
        visuals.widgets.hovered.bg_fill=Color32::from_rgb(40,41,43);
        visuals.widgets.active.bg_fill=Color32::from_rgb(51,52,54);
        cc.egui_ctx.set_visuals(visuals);
        let args=std::env::args().collect::<Vec<_>>();
        let mode=if args.iter().any(|a|a=="--uninstall-preview"){Mode::Remove}else{Mode::Install};
        let locale=args.iter().find_map(|a|a.strip_prefix("--locale=")).and_then(|l|LOCALES.iter().position(|v|*v==l)).unwrap_or(0);
        let s=Session::new(mode,locale);
        let logo=load_texture(&cc.egui_ctx,"logo",include_bytes!("../assets/installer/logo.png")).expect("valid logo");
        Self{s,installer:serde_json::from_str(include_str!("../assets/installer/messages.json")).unwrap(),
            remove:serde_json::from_str(include_str!("../assets/uninstaller/messages.json")).unwrap(),
            motion:!args.iter().any(|a|a=="--reduced-motion"), changed:Instant::now(),previous:s_initial(mode),texture:None,logo,frame_key:(255,0)}
    }
    fn dict(&self)->&Value{let data=if self.s.mode==Mode::Install{&self.installer}else{&self.remove};&data[LOCALES[self.s.locale]]}
    fn render_mascot(&mut self,ctx:&egui::Context,ui:&egui::Ui){
        let (kind,frames,once) = match (self.s.mode,self.s.step){
            (Mode::Remove,Step::Finished)=>(4,FAREWELL,true),
            (Mode::Install,Step::Finished)=>(3,FINISH,true),
            (_,Step::Progress)=>(2,PROGRESS,false),
            (Mode::Install,Step::Graphics|Step::Options)=>(1,SETUP,false),
            _=>(0,GREET,false)
        };
        let elapsed=self.changed.elapsed().as_secs_f32();
        let i=if !self.motion{0}else if once{((elapsed*15.) as usize).min(frames.len()-1)}else{(elapsed*15.) as usize%frames.len()};
        if self.frame_key!=(kind,i) {
            if let Ok(tex)=load_texture(ctx,"mascot",frames[i]){self.texture=Some(tex);self.frame_key=(kind,i);}
        }
        if let Some(tex)=&self.texture {
            ui.painter().image(tex.id(),rect(0.,37.,390.,522.),Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
        }
        if self.motion{ctx.request_repaint_after(Duration::from_millis(66));}
    }
}
fn s_initial(mode:Mode)->Step{if mode==Mode::Install{Step::Language}else{Step::Options}}
fn load_texture(ctx:&egui::Context,name:&str,bytes:&[u8])->Result<egui::TextureHandle,image::ImageError>{
    let im=image::load_from_memory(bytes)?.to_rgba8();let size=[im.width() as usize,im.height() as usize];
    Ok(ctx.load_texture(name,egui::ColorImage::from_rgba_unmultiplied(size,im.as_raw()),egui::TextureOptions::LINEAR))
}
fn rect(x:f32,y:f32,w:f32,h:f32)->Rect{Rect::from_min_size(Pos2::new(x,y),Vec2::new(w,h))}
fn tr<'a>(d:&'a Value,k:&'a str)->&'a str{d[k].as_str().unwrap_or(k)}
fn bold(size:f32)->FontId{FontId::new(size,FontFamily::Name("bold".into()))}
fn text(ui:&mut egui::Ui,r:Rect,t:&str,size:f32,color:Color32,strong:bool){
    ui.allocate_ui_at_rect(r,|ui| {
        ui.set_width(r.width());
        let label=RichText::new(t).color(color).font(if strong{bold(size)}else{FontId::proportional(size)});
        ui.add(egui::Label::new(label).wrap());
    });
}
fn button(ui:&mut egui::Ui,r:Rect,t:&str,main:bool,enabled:bool)->bool{
    let b=egui::Button::new(RichText::new(t).font(bold(13.)).color(if main{Color32::from_rgb(23,25,26)}else{FG}))
        .fill(if main{WHITE}else{BG}).stroke(Stroke::new(1.,if main{WHITE}else{LINE})).corner_radius(egui::CornerRadius::same(24));
    ui.allocate_ui_at_rect(r,|ui|ui.add_enabled_ui(enabled,|ui|ui.add_sized(r.size(),b)).inner.clicked()).inner
}
fn title(ui:&mut egui::Ui,d:&Value,t:&str,desc:&str){
    text(ui,rect(409.,135.,522.,78.),tr(d,t),31.,FG,true);
    text(ui,rect(410.,201.,520.,53.),tr(d,desc),15.,MUTED,false);
}
fn progress_bar(ui:&mut egui::Ui,v:u8){
    let r=rect(410.,345.,520.,10.);
    ui.painter().rect_filled(r,egui::CornerRadius::same(5),LINE);
    ui.painter().rect_filled(Rect::from_min_size(r.min,Vec2::new(r.width()*v as f32/100.,10.)),egui::CornerRadius::same(5),WHITE);
}
fn footer(ui:&mut egui::Ui){ui.painter().line_segment([Pos2::new(409.,480.),Pos2::new(930.,480.)],Stroke::new(1.,LINE));}
fn step_index(s:&Session)->usize{
    match (s.mode,s.step) {
        (Mode::Install,Step::Language)=>0,(Mode::Install,Step::Graphics)=>1,(Mode::Install,Step::Options|Step::Confirm)=>2,
        (Mode::Install,Step::Progress|Step::Cancelled)=>3,(Mode::Install,Step::Finished)=>4,
        (Mode::Remove,Step::Options|Step::Confirm|Step::Language|Step::Graphics)=>0,
        (Mode::Remove,Step::Progress|Step::Cancelled)=>1,(Mode::Remove,Step::Finished)=>2
    }
}
impl eframe::App for App {
    fn update(&mut self,ctx:&egui::Context,_frame:&mut eframe::Frame){
        self.s.tick();
        if self.previous!=self.s.step{self.changed=Instant::now();self.previous=self.s.step;}
        // A user can open either scenario without registry access or changing any files.
        let d=self.dict().clone();
        let preview_label=if self.s.mode==Mode::Install{tr(&d,"demo")}else{tr(&d,"demo")};
        egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(egui::Margin::same(0))).show(ctx,|ui|{
            ui.set_min_size(Vec2::new(960.,560.));
            ui.painter().rect_filled(rect(0.,0.,960.,37.),egui::CornerRadius::same(0),BAR);
            ui.painter().image(self.logo.id(),rect(14.,9.,19.,20.),Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
            ui.painter().text(Pos2::new(40.,18.),Align2::LEFT_CENTER,"Mochy Desktop",bold(13.),FG);
            let bar_title=if self.s.mode==Mode::Install{tr(&d,"installer")}else{tr(&d,"window")};
            ui.painter().text(Pos2::new(151.,18.),Align2::LEFT_CENTER,bar_title,FontId::proportional(12.),MUTED);
            let drag=ui.interact(rect(0.,0.,790.,37.),egui::Id::new("drag"),egui::Sense::drag());
            if drag.drag_started(){ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);}
            if ui.put(rect(794.,3.,28.,30.),egui::Button::new(if self.motion{"Ⅱ"}else{"▶"}).frame(false)).clicked(){self.motion=!self.motion;}
            if ui.put(rect(862.,3.,40.,30.),egui::Button::new("–").frame(false)).clicked(){ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));}
            if ui.put(rect(911.,3.,40.,30.),egui::Button::new("×").frame(false)).clicked(){ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
            self.render_mascot(ctx,ui);
            if let Some(steps)=d["steps"].as_array(){
                let n=steps.len();let w=(520.-10.*(n as f32-1.))/n as f32;
                for (i,s) in steps.iter().enumerate(){
                    let x=410.+i as f32*(w+10.);let current=step_index(&self.s);
                    ui.painter().rect_filled(rect(x,72.,w,3.),egui::CornerRadius::same(2),if i==current{FG}else if i<current{MUTED}else{LINE});
                    text(ui,rect(x,83.,w,40.),s.as_str().unwrap_or(""),11.,if i==current{FG}else{MUTED},i==current);
                }
            }
            footer(ui);
            match self.s.step {
                Step::Language=>{
                    title(ui,&d,"choose","choose1");
                    text(ui,rect(410.,237.,520.,35.),tr(&d,"choose2"),14.,MUTED,false);
                    text(ui,rect(410.,286.,520.,22.),tr(&d,"appLanguage"),13.,MUTED,true);
                    ui.allocate_ui_at_rect(rect(410.,314.,520.,52.),|ui|{
                        egui::ComboBox::from_id_salt("language").width(500.).selected_text(LOCALE_NAMES[self.s.locale]).show_ui(ui,|ui|{
                            for (i,name) in LOCALE_NAMES.iter().enumerate(){ui.selectable_value(&mut self.s.locale,i,*name);}
                        });
                    });
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"cancel"),false,true){ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
                    if button(ui,rect(785.,496.,145.,45.),tr(&d,"next"),true,true){self.s.step=Step::Graphics;}
                }
                Step::Graphics=>{
                    title(ui,&d,"graphicsTitle","graphicsFallback");
                    for (i,mode) in [Graphics::Auto,Graphics::Full,Graphics::Light].into_iter().enumerate(){
                        let y=240.+i as f32*64.;let k=mode.key();
                        let rr=rect(410.,y,520.,59.);
                        ui.painter().rect_filled(rr,egui::CornerRadius::same(10),FIELD);
                        let chosen=self.s.graphics==mode;
                        ui.painter().circle_stroke(Pos2::new(433.,y+20.),8.,Stroke::new(1.,if chosen{WHITE}else{MUTED}));
                        if chosen{ui.painter().circle_filled(Pos2::new(433.,y+20.),4.,WHITE);}
                        text(ui,rect(450.,y+5.,473.,20.),tr(&d,&format!("{k}Title")),14.,FG,true);
                        text(ui,rect(450.,y+24.,473.,31.),tr(&d,&format!("{k}Hint")),11.,MUTED,false);
                        if ui.interact(rr,egui::Id::new(("mode",i)),egui::Sense::click()).clicked(){self.s.graphics=mode;}
                    }
                    text(ui,rect(410.,436.,520.,34.),tr(&d,"graphicsLater"),12.,MUTED,false);
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"back"),false,true){self.s.step=Step::Language;}
                    if button(ui,rect(785.,496.,145.,45.),tr(&d,"next"),true,true){self.s.step=Step::Options;}
                }
                Step::Options if self.s.mode==Mode::Install=>{
                    title(ui,&d,"installTitle","ready");
                    text(ui,rect(410.,248.,520.,22.),tr(&d,"location"),13.,MUTED,true);
                    ui.allocate_ui_at_rect(rect(410.,274.,380.,35.),|ui|{ui.add_sized([375.,35.],egui::TextEdit::singleline(&mut self.s.directory));});
                    if button(ui,rect(798.,273.,132.,36.),tr(&d,"browse"),false,true){
                        if let Some(folder)=rfd::FileDialog::new().pick_folder(){self.s.directory=folder.display().to_string();}
                    }
                    ui.painter().rect_filled(rect(410.,323.,520.,113.),egui::CornerRadius::same(10),FIELD);
                    ui.allocate_ui_at_rect(rect(424.,335.,490.,28.),|ui|{ui.checkbox(&mut self.s.desktop,tr(&d,"shortcut"));});
                    ui.allocate_ui_at_rect(rect(424.,369.,490.,28.),|ui|{ui.checkbox(&mut self.s.startup,tr(&d,"startup"));});
                    text(ui,rect(425.,404.,490.,24.),tr(&d,"startMenu"),12.,MUTED,false);
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"back"),false,true){self.s.step=Step::Graphics;}
                    if button(ui,rect(785.,496.,145.,45.),tr(&d,"install"),true,!self.s.directory.trim().is_empty()){self.s.start();}
                }
                Step::Options=>{
                    title(ui,&d,"title","intro");
                    ui.painter().rect_filled(rect(410.,254.,520.,69.),egui::CornerRadius::same(10),FIELD);
                    text(ui,rect(423.,263.,493.,22.),tr(&d,"musicTitle"),14.,FG,true);
                    text(ui,rect(423.,286.,493.,34.),tr(&d,"musicBody"),12.,MUTED,false);
                    ui.allocate_ui_at_rect(rect(410.,339.,520.,31.),|ui|{ui.checkbox(&mut self.s.purge,tr(&d,"purge"));});
                    text(ui,rect(433.,372.,490.,33.),tr(&d,"purgeDetail"),13.,MUTED,false);
                    text(ui,rect(410.,407.,520.,53.),tr(&d,"keepNote"),12.,MUTED,false);
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"cancel"),false,true){ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
                    if button(ui,rect(745.,496.,185.,45.),tr(&d,"uninstall"),true,true){self.s.begin_remove();}
                }
                Step::Confirm=>{
                    title(ui,&d,"confirmTitle","confirmText");
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"back"),false,true){self.s.step=Step::Options;}
                    if button(ui,rect(670.,496.,260.,45.),tr(&d,"confirm"),true,true){self.s.start();}
                }
                Step::Progress=>{
                    title(ui,&d,"progressTitle","wait");
                    let v=self.s.progress;
                    text(ui,rect(410.,277.,520.,60.),&format!("{v}%"),40.,FG,true);
                    progress_bar(ui,v);
                    let phase=if v<20{0}else if v<85{1}else if v<94{2}else{3};
                    text(ui,rect(410.,373.,520.,30.),d["statuses"][phase].as_str().unwrap_or(""),15.,MUTED,false);
                    let can=self.s.mode==Mode::Install||v<30;
                    let label=if self.s.mode==Mode::Install{"canCancel"}else if can{"cancelSafe"}else{"cannotCancel"};
                    text(ui,rect(410.,411.,520.,47.),tr(&d,label),13.,MUTED,false);
                    if button(ui,rect(410.,496.,160.,45.),tr(&d,"cancel"),false,can){self.s.cancel();}
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                Step::Finished=>{
                    // Do not show success claims from production: preview only.
                    text(ui,rect(410.,153.,520.,64.),tr(&d,"done"),32.,FG,true);
                    text(ui,rect(410.,229.,520.,80.),preview_label,15.,MUTED,false);
                    if self.s.mode==Mode::Remove{text(ui,rect(410.,315.,520.,60.),tr(&d,"thanks"),15.,MUTED,false);}
                    if self.s.mode==Mode::Install && self.motion && self.changed.elapsed().as_secs_f32() < 1.7 {
                        let t=self.changed.elapsed().as_secs_f32();
                        let colors=[WHITE,Color32::from_rgb(145,177,153),Color32::from_rgb(218,211,184),Color32::from_rgb(173,183,195)];
                        for i in 0..34 {
                            let x=395.+((i*127)%540) as f32;
                            let y=-22.+((i*37)%160) as f32 + t*(95.+((i*11)%70) as f32);
                            ui.painter().rect_filled(rect(x+((i as f32)*1.7+t*2.).sin()*14.,y,4.,7.),egui::CornerRadius::same(1),colors[i%4]);
                        }
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                    if button(ui,rect(410.,496.,160.,45.),tr(&d,"close"),false,true){ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
                    let restart=if self.s.mode==Mode::Install{"restart"}else{"restartDemo"};
                    if button(ui,rect(680.,496.,250.,45.),tr(&d,restart),true,true){self.s=Session::new(self.s.mode,self.s.locale);}
                }
                Step::Cancelled=>{
                    text(ui,rect(410.,159.,520.,70.),tr(&d,"cancelled"),31.,ERROR,true);
                    text(ui,rect(410.,236.,520.,60.),preview_label,15.,MUTED,false);
                    if button(ui,rect(410.,496.,130.,45.),tr(&d,"close"),false,true){ctx.send_viewport_cmd(egui::ViewportCommand::Close);}
                    if button(ui,rect(785.,496.,145.,45.),tr(&d,"retry"),true,true){self.s.step=Step::Options;}
                }
            }
            ui.painter().rect_filled(rect(0.,535.,390.,25.),egui::CornerRadius::same(0),BAR);
            // Preview is permanently marked, including every step.
            ui.painter().text(Pos2::new(11.,547.),Align2::LEFT_CENTER,"PREVIEW · Rust · No changes to files",FontId::proportional(11.),MUTED);
        });
    }
}
fn main()->eframe::Result<()> {
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([960.,560.]).with_resizable(false).with_decorations(false),renderer:eframe::Renderer::Glow,..Default::default()};
    eframe::run_native("Mochy Desktop — Native Rust preview",options,Box::new(|cc|Ok(Box::new(App::new(cc)))))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn installer_starts_in_english_and_automatic(){let s=Session::new(Mode::Install,0);assert_eq!(s.step,Step::Language);assert_eq!(s.graphics,Graphics::Auto);}
    #[test]fn purge_requires_confirmation(){let mut s=Session::new(Mode::Remove,2);assert!(!s.purge);s.purge=true;s.begin_remove();assert_eq!(s.step,Step::Confirm);}
    #[test]fn removal_cancel_only_while_preparing(){let mut s=Session::new(Mode::Remove,0);s.start();s.progress=40;s.cancel();assert_eq!(s.step,Step::Progress);s.progress=10;s.cancel();assert_eq!(s.step,Step::Cancelled);}
    #[test]fn catalogue_has_five_locales(){for payload in [include_str!("../assets/installer/messages.json"),include_str!("../assets/uninstaller/messages.json")]{let v:Value=serde_json::from_str(payload).unwrap();for locale in LOCALES{assert!(v[locale]["steps"].is_array());}}}
}
