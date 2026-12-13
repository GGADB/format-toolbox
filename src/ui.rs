use crate::{editor::{self,Draft},look::*,presets::{self,Category,Preset,PRESETS,CATEGORIES},worker::{self,Queue,State,Job,Task,Params}};
use egui::*;
use rfd::FileDialog;
use serde::{Serialize,Deserialize};
use std::{collections::{HashSet,HashMap},path::{Path,PathBuf},process::Command,sync::mpsc::{self,Receiver},time::{Duration,Instant},fs};
const CLEAR:Color32=Color32::TRANSPARENT;
#[derive(Clone,Serialize,Deserialize)]#[serde(default)]
struct Prefs {ff:String,folder:Option<PathBuf>,parallel:usize,open_done:bool,notify:bool,theme:usize,defaults:HashMap<String,Params>,favorites:Vec<String>,last:String,compact:bool}
impl Default for Prefs{fn default()->Self{Self{ff:String::new(),folder:Some(worker::default_dir()),parallel:2,notify:true,open_done:false,theme:0,defaults:Default::default(),favorites:vec![],last:"v_mp4".into(),compact:false}}}
fn store()->PathBuf{std::env::var_os("RSF_DATA").or_else(||std::env::var_os("LOCALAPPDATA")).map(PathBuf::from).unwrap_or_else(worker::root).join("FormatToolbox").join("settings.json")}
impl Prefs{
    fn load()->Self{let mut this:Self=fs::read(store()).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();this.parallel=this.parallel.clamp(1,4);this.theme=this.theme.min(2);this}
    fn save(&self)->worker::Result<()>{let p=store();let temp=worker::Temp::new(p.parent().unwrap())?;let t=temp.0.join("config.tmp");fs::write(&t,serde_json::to_vec_pretty(self).map_err(|e|e.to_string())?).and_then(|_|fs::rename(t,p)).map_err(|e|e.to_string())}
    fn engine(&self)->String{if self.ff.trim().is_empty(){worker::engine()}else{self.ff.trim().into()}}
}
#[derive(Clone,Copy,PartialEq)]enum Dialog{None,Options,Help,Clear,Stop,Exit,Details(u64),Record}
#[derive(Clone,Copy,PartialEq)]enum Filter{All,Pending,Running,Done,Failed}
impl Filter{fn matches(self,t:&Task)->bool{match self{Self::All=>true,Self::Pending=>t.state==State::Pending,Self::Running=>t.state==State::Running,Self::Done=>t.state==State::Done,Self::Failed=>matches!(t.state,State::Failed|State::Canceled)}}}
#[derive(Clone,Copy)]enum Action{Choose(&'static Preset),Remove,RemoveOne(u64),Retry,RetryOne(u64),Edit(u64),Detail(u64),Preview(u64),Reveal(u64),Open(u64),Cancel(u64),Finish(u64),Move(u64,i32),EditSelected,Start,Add(bool),Quick(&'static str),SetOutput,Save,Load,Options,Help,Clear,Stop}
struct ThumbPool{recent:std::collections::VecDeque<PathBuf>,requests:mpsc::SyncSender<(PathBuf,String)>,responses:Receiver<(PathBuf,Option<ColorImage>)>,cache:HashMap<PathBuf,Option<TextureHandle>>}
impl ThumbPool{
    fn new(ctx:&Context)->Self{let (tx,rx)=mpsc::sync_channel::<(PathBuf,String)>(12);let (rtx,rrx)=mpsc::sync_channel(8);let ctx=ctx.clone();std::thread::spawn(move||{
        for (path,ff) in rx{let image=(||{worker::bundle::media(&ff).ok()?;let data=worker::hidden(Command::new(ff).args(["-loglevel","error","-nostdin","-threads","1","-protocol_whitelist","file,pipe,crypto,data","-i"]).arg(&path).args(["-frames:v","1","-vf","scale=128:80:force_original_aspect_ratio=decrease,pad=128:80:(ow-iw)/2:(oh-ih)/2:color=0x1d2737","-threads","1","-f","image2pipe","-vcodec","png","-"])).output().ok()?;
            let img=image::load_from_memory(&data.stdout).ok()?.into_rgba8();Some(ColorImage::from_rgba_unmultiplied([img.width()as usize,img.height()as usize],&img))})();if rtx.send((path,image)).is_err(){break}ctx.request_repaint();}
    });Self{recent:Default::default(),requests:tx,responses:rrx,cache:HashMap::new()}}
    fn update(&mut self,ctx:&Context){while let Ok((path,img))=self.responses.try_recv(){if !self.cache.contains_key(&path){continue}self.cache.insert(path,img.map(|im|ctx.load_texture("preview",im,TextureOptions::LINEAR)));}}
    fn get(&mut self,p:&Path,ff:&str)->Option<&TextureHandle>{
        if let Some(pos)=self.recent.iter().rposition(|v|v==p){
            let path=self.recent.remove(pos).unwrap();
            self.recent.push_back(path);
        }else{
            if self.recent.len()>=72{
                if let Some(old)=self.recent.pop_front(){self.cache.remove(&old);}
            }
            self.recent.push_back(p.into());
            self.cache.insert(p.into(),None);
            if presets::find("i_jpg").unwrap().for_input(p){if self.requests.try_send((p.into(),ff.into())).is_err(){self.cache.remove(p);self.recent.pop_back();}}
        }
        self.cache.get(p)?.as_ref()
    }
}
pub struct App{
    manager:components::Manager,
    home_query:String,
    batch:HashSet<u64>,
    welcome_open:bool,home:bool,suggest:Vec<PathBuf>,launches:Vec<Receiver<worker::Result<()>>>,art:Art,prefs:Prefs,settings:Prefs,ff:String,queue:Queue,checked:HashSet<u64>,category:Category,selected:&'static Preset,filter:Filter,search:String,favorites:bool,
    draft:Option<Draft>,dialog:Dialog,toast:String,toast_at:Instant,started:Option<Instant>,elapsed:f64,thumbs:ThumbPool,exit_wait:bool,asked_search:bool,last_click:Option<u64>,
    #[cfg(feature="preview")] shot:Option<(PathBuf,Instant)>,
}
impl App{
    pub fn new(ctx:&Context,paths:Vec<PathBuf>)->Self{
        init(ctx);let prefs=Prefs::load();let selected=presets::find(&prefs.last).filter(|p|!p.external()&&!p.no_file()).unwrap_or(&PRESETS[0]);let ff=prefs.engine();
        let mut app=Self{manager:Default::default(),home_query:String::new(),batch:HashSet::new(),welcome_open:true,home:true,suggest:vec![],launches:vec![],art:Art::new(ctx),settings:prefs.clone(),prefs,ff,queue:Queue::default(),checked:HashSet::new(),category:selected.cat,selected,filter:Filter::All,search:String::new(),favorites:false,draft:None,dialog:Dialog::None,toast:String::new(),toast_at:Instant::now(),started:None,elapsed:0.,thumbs:ThumbPool::new(ctx),exit_wait:false,asked_search:false,last_click:None,
        #[cfg(feature="preview")]shot:std::env::var_os("RSF_SCREENSHOT").map(|p|(p.into(),Instant::now()))};
        let auto=std::env::var_os("RSF_AUTOSTART").is_some();
        let demo=cfg!(feature="preview")&&std::env::var_os("RSF_SAMPLE_UI").is_some();
        if !paths.is_empty()&&!auto&&!demo{app.suggest=paths}else if !paths.is_empty(){app.welcome_open=false;let p=presets::find("v_mp4").unwrap();let mut d=app.draft_for(p,vec![]);d.add(paths);if d.scan.is_none(){match d.jobs(HashSet::new()){Ok(jobs)=>{for j in jobs{app.queue.add(j)}if std::env::var_os("RSF_AUTOSTART").is_some(){app.start()}},Err(e)=>{d.error=e;app.draft=Some(d)}}}else{app.draft=Some(d)}}
        #[cfg(feature="preview")] {if let Ok(v)=std::env::var("RSF_SAMPLE_UI"){match v.as_str(){"components"=>app.manager.show(),"options"=>app.dialog=Dialog::Options,"advanced"=>{let mut d=app.draft_for(presets::find("v_mp4").unwrap(),app.queue.tasks.iter().flat_map(|t|t.job.inputs.clone()).collect());d.advanced=true;app.draft=Some(d)},"docs"=>{app.home=false;app.category=Category::Document},"suggest"=>{app.welcome_open=true;app.suggest=app.queue.tasks.iter().take(1).flat_map(|t|t.job.inputs.clone()).collect();app.queue.tasks.clear()},"edit"=>app.perform(Action::EditSelected),"help"=>app.dialog=Dialog::Help,_=>if let Some(p)=presets::find(&v){app.category=p.cat;app.draft=Some(app.draft_for(p,app.queue.tasks.iter().flat_map(|t|t.job.inputs.clone()).collect()))}}}}
        app
    }
    fn tip(&mut self,msg:impl Into<String>){self.toast=msg.into();self.toast_at=Instant::now()}
    fn save(&mut self){if let Err(e)=self.prefs.save(){self.tip(format!("设置未保存  {e}"))}}
    fn start(&mut self){self.welcome_open=false;if self.queue.paused{self.queue.paused=false;return}if self.queue.running||self.queue.count(State::Pending)==0{return}self.started=Some(Instant::now());self.elapsed=0.;self.batch.clear();self.queue.running=true;self.filter=Filter::All;self.toast.clear()}
    fn folder(&self)->PathBuf{self.prefs.folder.clone().or_else(||self.queue.tasks.last().and_then(|t|t.job.output.parent().map(Path::to_path_buf))).unwrap_or_else(worker::default_dir)}
    fn draft_for(&self,p:&'static Preset,files:Vec<PathBuf>)->Draft{let dir=if p.cat==Category::Disc||p.no_file()||p.id=="t_tts"{Some(self.folder())}else{self.prefs.folder.clone()};Draft::new(p,files,self.prefs.defaults.get(p.id).cloned().unwrap_or_default(),dir)}
    fn checked_files(&self)->Vec<PathBuf>{self.queue.tasks.iter().filter(|t|self.checked.contains(&t.serial)).flat_map(|t|t.job.inputs.clone()).collect()}
    fn choose(&mut self,p:&'static Preset,files:Vec<PathBuf>){
        if components::missing(p).is_some(){self.manager.pending=Some((p,files));self.manager.show();return}
        if p.external(){if let Some(f)=files.first().cloned().or_else(||FileDialog::new().pick_file()){self.launch(f,p.id=="t_edit")}return}
        let mut draft=self.draft_for(p,vec![]);if !p.no_file(){draft.add(files)}self.draft=Some(draft);
    }
    fn queue_file(&mut self,save:bool)->worker::Result<()>{let dialog=FileDialog::new().add_filter("任务列表",&["json"]);
        if !save&&self.queue.running{return Err("请在当前任务全部结束后再加载列表".into())}if save{if let Some(path)=dialog.set_file_name("转换任务.json").save_file(){let jobs:Vec<_>=self.queue.tasks.iter().map(|t|t.job.safe_export()).collect();fs::write(path,serde_json::to_vec_pretty(&jobs).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;self.tip("已保存任务列表，密码不会写入文件")}}
        else if let Some(path)=dialog.pick_file(){let mut jobs:Vec<Job>=serde_json::from_slice(&fs::read(path).map_err(|e|e.to_string())?).map_err(|e|format!("任务列表格式有误  {e}"))?;let mut reserved=self.queue.reserved(&HashSet::new());
            for j in &mut jobs{let Some(p)=presets::find(&j.id)else{return Err(format!("未知任务 {}",j.id))};if p.external()||!j.output.is_absolute()||j.inputs.iter().any(|x|!x.is_absolute()){return Err("任务列表含有无效的路径或操作".into())}j.cfg.remove("password");j.output=worker::unique(&j.output,&mut reserved,p.directory());}
            let n=jobs.len();self.welcome_open=false;for job in jobs{self.queue.add(job)}self.filter=Filter::All;self.tip(format!("已载入 {n} 项，带密码的任务需重新填写密码"))}
        Ok(())
    }
    fn perform(&mut self,act:Action){use Action::*;match act{
        Choose(p)=>{let files=if p.multi()||p.external(){self.checked_files()}else{vec![]};self.choose(p,files)},
        Quick(id)=>self.choose(presets::find(id).unwrap(),self.checked_files()),
        Add(files)=>{let f=editor::pick(files);if !f.is_empty(){self.suggest=f}},
        Options=>{self.settings=self.prefs.clone();self.dialog=Dialog::Options},Help=>self.dialog=Dialog::Help,
        Save|Load=>if let Err(e)=self.queue_file(matches!(act,Save)){self.tip(e)},
        Clear=>self.dialog=Dialog::Clear,Stop=>self.dialog=Dialog::Stop,
        Start=>{if self.queue.running&&!self.queue.paused{self.queue.paused=true;self.tip("已暂停调度，正在处理的任务会继续完成")}else if !self.queue.paused&&self.queue.tasks.iter().any(|t|t.job.id=="t_record"&&t.state==State::Pending){self.dialog=Dialog::Record}else{self.start()}},
        SetOutput=>if let Some(d)=FileDialog::new().set_title("更改输出目录并应用到待处理任务").pick_folder(){
            self.prefs.folder=Some(d.clone());let ids=self.queue.tasks.iter().filter(|t|t.state==State::Pending).map(|t|t.serial).collect();let mut paths=self.queue.reserved(&ids);
            for t in &mut self.queue.tasks{if t.state==State::Pending{let new=d.join(worker::name(&t.job.output));t.job.output=worker::unique(&new,&mut paths,t.job.preset().directory());}}self.save();self.tip("已更新待处理任务的输出目录")},
        Remove|RemoveOne(_)=>{let ids=if let RemoveOne(id)=act{HashSet::from([id])}else{self.checked.clone()};self.queue.tasks.retain(|t|!ids.contains(&t.serial)||t.state==State::Running);self.checked.retain(|id|!ids.contains(id));self.tip("已从队列移除，源文件保持不变")},
        Retry|RetryOne(_)=>{let ids=if let RetryOne(id)=act{HashSet::from([id])}else if self.checked.is_empty(){self.queue.tasks.iter().filter(|t|matches!(t.state,State::Failed|State::Canceled)).map(|t|t.serial).collect()}else{self.checked.clone()};if self.queue.running&&self.queue.tasks.iter().any(|t|ids.contains(&t.serial)&&t.job.id=="t_record"){self.tip("请在当前任务结束后再重试录屏");return}if !ids.is_empty(){self.queue.retry(&ids);self.filter=Filter::All;self.tip("已重置为等待状态")}},
        Move(id,d)=>{if let Some(i)=self.queue.tasks.iter().position(|t|t.serial==id){let j=i as i32+d;if j>=0&&j<self.queue.tasks.len() as i32{self.queue.tasks.swap(i,j as usize)}}},
        Detail(id)=>self.dialog=Dialog::Details(id),
        Edit(id)=>{if let Some(t)=self.queue.tasks.iter().find(|t|t.serial==id){if t.state==State::Running{self.tip("运行中请先取消任务");return}let mut d=Draft::new(t.job.preset(),t.job.inputs.clone(),t.job.cfg.clone(),t.job.output.parent().map(Path::to_path_buf));d.pattern=if d.p.directory(){worker::name(&t.job.output)}else{t.job.output.file_stem().unwrap_or_default().to_string_lossy().to_string()};d.replace.insert(id);self.draft=Some(d)}},
        EditSelected=>{let targets=self.queue.tasks.iter().filter(|t|self.checked.contains(&t.serial)&&t.state!=State::Running).collect::<Vec<_>>();if let Some(t)=targets.first(){let p=t.job.preset();if targets.len()==1{return self.perform(Edit(t.serial))}if targets.iter().any(|x|x.job.id!=t.job.id)||p.multi()||p.no_file(){self.tip("批量设置适用于相同类型的单文件转换");return}let files=targets.iter().flat_map(|t|t.job.inputs.clone()).collect();let mut d=Draft::new(p,files,t.job.cfg.clone(),t.job.output.parent().map(Path::to_path_buf));d.replace=targets.iter().map(|t|t.serial).collect();self.draft=Some(d)}},
        Preview(id)|Open(id)|Reveal(id)|Finish(id)|Cancel(id)=>if let Some(t)=self.queue.tasks.iter().find(|t|t.serial==id){
            if matches!(act,Finish(_)){t.finish_recording();return}if matches!(act,Cancel(_)){t.cancel();return}
            let src=t.job.inputs.first();let file=if matches!(act,Preview(_)){src}else{Some(&t.job.output)};
            if let Some(file)=file{let result=if matches!(act,Reveal(_))||file.is_dir(){reveal(file)}else if presets::find("t_play").unwrap().for_input(file){self.launch(file.clone(),false);Ok(())}else{open_safe(file)};if let Err(e)=result{self.tip(e)}}
        }
    }}
    fn commit(&mut self,mut d:Draft,start:bool)->std::result::Result<(),Box<Draft>>{if d.p.id=="t_record"&&self.queue.running{d.error="请在当前任务全部结束后再添加录屏。".into();return Err(Box::new(d))}let jobs=match d.jobs(self.queue.reserved(&d.replace)){Ok(j)=>j,Err(e)=>{d.error=e;return Err(Box::new(d))}};
        let n=jobs.len();self.welcome_open=false;if !d.replace.is_empty(){let index=self.queue.tasks.iter().position(|t|d.replace.contains(&t.serial)).unwrap_or(self.queue.tasks.len());self.queue.tasks.retain(|t|!d.replace.contains(&t.serial));for (i,job) in jobs.into_iter().enumerate(){let serial=self.queue.next;self.queue.next+=1;self.queue.tasks.insert(index+i,Task::new(serial,job));}}else{for j in jobs{self.queue.add(j)}}
        if d.saved{d.cfg.retain(|k,v|!v.is_empty()&&!matches!(k.as_str(),"password"|"subtitle"|"watermark"|"title"|"artist"|"start"|"end"|"rect"));self.prefs.defaults.insert(d.p.id.into(),d.cfg);}
        if !d.p.no_file()&&!d.p.multi()&&d.p.id!="t_tts"{self.selected=d.p;self.prefs.last=d.p.id.into();}
        self.checked.clear();self.filter=Filter::All;self.save();self.tip(format!("已加入 {n} 项{}任务",d.p.name));if start&&(!self.queue.running||self.queue.paused){self.perform(Action::Start)}Ok(())
    }
}
fn reveal(path:&Path)->worker::Result<()>{let folder=if path.is_dir(){path}else{path.parent().ok_or("未找到输出目录")?};if !folder.is_dir(){return Err("输出目录尚未创建".into())}Command::new("explorer.exe").arg(folder).spawn().map(|_|()).map_err(|e|e.to_string())}
fn open_safe(file:&Path)->worker::Result<()>{let ext=file.extension().unwrap_or_default().to_string_lossy().to_lowercase();if !matches!(ext.as_str(),"pdf"|"txt"|"docx"|"xlsx"|"epub"|"mobi"|"azw3"|"srt"){return reveal(file)}Command::new("explorer.exe").arg(file).spawn().map(|_|()).map_err(|e|e.to_string())}
impl App{
    fn toolbar(&mut self,ctx:&Context){let dir=self.folder();let mut action=None;let q=&self.queue;let a=&self.art;
        TopBottomPanel::top("toolbar").exact_height(70.).frame(Frame::new().fill(WHITE)).show(ctx,|ui|{let r=ui.max_rect();ui.painter().hline(r.x_range(),r.bottom()-1.,Stroke::new(1.0_f32,EDGE));
        let mut line=ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(18.,0.))).layout(Layout::left_to_right(Align::Center)));let ui=&mut line;
        let mark=ui.allocate_space(Vec2::splat(36.)).1;paint_image(ui.painter(),&a.mark,mark);ui.add_space(1.);ui.label(title("格式工具箱",20.));ui.add_space(11.);ui.separator();ui.add_space(10.);
        if !q.tasks.is_empty()&&self.home&&self.welcome_open{if a.btn(ui,"list-checks",&format!("查看任务  {}",q.tasks.len()),TINT,CLAY,145.,38.,true).clicked(){self.welcome_open=false}}else if !q.tasks.is_empty()||!self.home{if a.btn(ui,"file-plus-2","添加文件",CLAY,WHITE,118.,38.,true).on_hover_text("Ctrl+O").clicked(){action=Some(Action::Add(true))}
        if a.btn(ui,"folder-plus","添加文件夹",WHITE,TEXT,129.,38.,true).on_hover_text("Ctrl+Shift+O").clicked(){action=Some(Action::Add(false))}
        }else if a.btn(ui,"search","查找工具   Ctrl + F",BASE,DIM,172.,38.,true).clicked(){self.home=false;self.asked_search=true}
        if a.btn(ui,"folder-open",if r.width()<1060.&&!q.tasks.is_empty(){""}else{"打开保存位置"},CLEAR,TEXT,if r.width()<1060.&&!q.tasks.is_empty(){36.}else{133.},38.,true).on_hover_text("打开保存位置").clicked(){if let Err(e)=fs::create_dir_all(&dir).map_err(|e|e.to_string()).and_then(|_|reveal(&dir)){self.toast=e;self.toast_at=Instant::now()}}
        ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
            if a.btn(ui,"settings","",CLEAR,TEXT,34.,36.,true).on_hover_text("设置").clicked(){action=Some(Action::Options)}
            if worker::bundle::has_extensions(){let full=q.tasks.is_empty()&&r.width()>1040.;if a.btn(ui,"cloud-download",if full{"组件管理"}else{""},TINT,CLAY,if full{114.}else{36.},36.,true).on_hover_text("组件管理").clicked(){self.manager.show()}}
            if a.btn(ui,"circle-help","",CLEAR,TEXT,34.,36.,true).on_hover_text("使用帮助  F1").clicked(){action=Some(Action::Help)}
            if q.tasks.is_empty(){if a.btn(ui,"file-input","打开任务列表",CLEAR,TEXT,124.,36.,true).clicked(){action=Some(Action::Load)}return}ui.add_space(4.);ui.separator();ui.add_space(6.);
            let active=q.count(State::Running)>0;let busy=q.running||active;
            if !busy&&q.count(State::Pending)==0{if let Some(t)=q.tasks.iter().rev().find(|t|t.state==State::Done&&self.batch.contains(&t.serial)){if a.btn(ui,"folder-open","查看结果",GREEN,WHITE,128.,38.,true).clicked(){action=Some(Action::Reveal(t.serial))}return}}
            if busy&&a.btn(ui,"square","停止",WHITE,RED,85.,38.,q.running).clicked(){action=Some(Action::Stop)}
            let (txt,key)=if q.paused{("继续处理","play")}else if q.running{("暂停派发","pause")}else{("开始处理","play")};
            if a.btn(ui,key,txt,CLAY,WHITE,128.,38.,q.running||!active&&q.count(State::Pending)>0).on_hover_text(if q.running&&!q.paused{"现有任务继续，暂停派发新任务"}else{"F5 开始队列"}).clicked(){action=Some(Action::Start)}
        });});if let Some(act)=action{self.perform(act)}
    }
    fn rail(&mut self,ctx:&Context){let a=&self.art;let bg=[RAIL,Color32::from_rgb(232,240,232),Color32::from_rgb(240,235,242)][self.prefs.theme];
        SidePanel::left("rail").exact_width(90.).resizable(false).frame(Frame::new().fill(bg)).show(ctx,|ui|{
            ui.spacing_mut().item_spacing.y=3.;ui.add_space(9.);let has_tasks=!self.queue.tasks.is_empty();let count=CATEGORIES.len()+2+usize::from(has_tasks);let h=((ui.available_height()-47.)/count as f32).clamp(47.,80.);
            for i in 0..count{let home=i==0;let tasks=i==1&&has_tasks;let fav=i==count-1;
                let(cat,txt,icon)=if home{(Category::Video,"首页","panels-top-left")}else if tasks{(Category::Video,"任务","list-checks")}else{CATEGORIES.get(i-1-usize::from(has_tasks)).copied().unwrap_or((Category::Tool,"收藏","star"))};
                let active=if home{self.home&&(!has_tasks||self.welcome_open)}else if tasks{self.home&&!self.welcome_open}else{!self.home&&self.search.is_empty() && if fav{self.favorites}else{!self.favorites&&self.category==cat}};
                if fav{ui.add_space(3.);let(r,_)=ui.allocate_exact_size(vec2(90.,1.),Sense::hover());ui.painter().hline((r.left()+16.)..=(r.right()-16.),r.top(),Stroke::new(1.0_f32,EDGE));ui.add_space(3.)}
                let (r,s)=ui.allocate_exact_size(vec2(90.,h),Sense::click());let p=ui.painter();let tile=r.shrink2(vec2(10.,1.));if active||s.hovered(){p.rect_filled(tile,12.,if active{WHITE}else{Color32::from_white_alpha(112)});if active{border(p,tile,12,EDGE)}}
                let color=if active||s.hovered(){CLAY}else{TEXT};
                a.icon(p,icon,r.center()-vec2(0.,11.),22.,color);label(p,r.center()+vec2(0.,14.),Align2::CENTER_CENTER,txt,14.,color,active);
                if s.on_hover_cursor(CursorIcon::PointingHand).clicked(){self.home=home||tasks;self.welcome_open=home;self.category=cat;self.favorites=fav;self.search.clear()}
            }
        });
    }
    fn catalogue(&mut self,ctx:&Context){let mut action=None;let mut favorite=None;let a=&self.art;let width=(ctx.screen_rect().width()*0.276).clamp(295.,382.);
        SidePanel::left("library").exact_width(width).resizable(false).frame(Frame::new().fill(WHITE).inner_margin(Margin::symmetric(14,15))).show(ctx,|ui|{
            let query=!self.search.trim().is_empty();let items=PRESETS.iter().filter(|p|if query{p.matches(&self.search)}else if self.favorites{self.prefs.favorites.iter().any(|v|v==p.id)}else{p.cat==self.category}).collect::<Vec<_>>();
            let cat_label=if query{"搜索结果"}else if self.favorites{"我的收藏"}else{match self.category{Category::Video=>"视频转换",Category::Audio=>"音频转换",Category::Image=>"图片转换",Category::Document=>"文档处理",Category::Disc=>"光盘与镜像",Category::Tool=>"工具集"}};
            ui.horizontal(|ui|{ui.label(title(cat_label,18.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.label(note(format!("{} 项",items.len())));});});ui.add_space(1.);
            Frame::new().fill(BASE).stroke(Stroke::new(1.0_f32,EDGE)).corner_radius(8).inner_margin(Margin::symmetric(9,4)).show(ui,|ui|{ui.horizontal(|ui|{let(r,_)=ui.allocate_exact_size(Vec2::splat(18.),Sense::hover());a.icon(ui.painter(),"search",r.center(),17.,DIM);
                let s=ui.add(TextEdit::singleline(&mut self.search).frame(false).hint_text("搜索格式或工具").desired_width(ui.available_width()-47.).margin(Margin::symmetric(1,5)));
                if self.asked_search{s.request_focus();self.asked_search=false}if s.lost_focus()&&ctx.input(|i|i.key_pressed(Key::Enter)){if let Some(p)=items.first(){action=Some(Action::Choose(p))}}
                if query{if a.small(ui,"x","清除搜索"){self.search.clear()}}else{ui.label(note("Ctrl F"));}
            });});
            ui.add_space(1.);
            ScrollArea::vertical().id_salt((self.category as usize,self.favorites,query)).auto_shrink([false,false]).show(ui,|ui|{
                ui.spacing_mut().item_spacing=vec2(7.,7.);let cols=if query||self.favorites||matches!(self.category,Category::Document|Category::Disc|Category::Tool){2}else{3};
                let mut index=0;let total=ui.available_width()-4.;let w=(total-(cols-1)as f32*7.)/cols as f32;
                while index<items.len(){let group=items[index].group();let end=if query||self.favorites{items.len()}else{index+items[index..].iter().take_while(|item|item.group()==group).count()};
                    if !query&&!self.favorites{ui.add_space(3.);ui.horizontal(|ui|{ui.label(RichText::new(group).font(strong(13.)).color(DIM));let r=ui.available_rect_before_wrap();ui.painter().hline(r.x_range(),r.center().y,Stroke::new(1.0_f32,EDGE));});}
                    for line in items[index..end].chunks(cols){ui.horizontal(|ui|{for p in line{let tile_h=if self.prefs.compact{52.}else if cols==2{69.}else{73.};let (r,s)=ui.allocate_exact_size(vec2(w.floor(),tile_h),Sense::click());let painter=ui.painter();let color=accent(p);let current=self.selected.id==p.id;
                        if ui.is_rect_visible(r){let hover=s.hovered();painter.rect_filled(r,9.,if current{TINT}else if hover{BASE}else{WHITE});border(painter,r,9,if current{CLAY}else if hover{CLAY}else{EDGE});
                        let fav=self.prefs.favorites.iter().any(|v|v==p.id);if fav{a.icon(painter,"star",r.right_top()+vec2(-11.,11.),13.,Color32::from_rgb(224,139,32))}
                        if current{a.icon(painter,"circle-check",r.left_top()+vec2(12.,12.),13.,CLAY)}
                        let size=if self.prefs.compact{18.}else{23.};let text=if p.name.chars().count()>=5||w<94.{12.5}else{13.5};let cy=r.center().y;
                        a.icon(painter,p.icon,pos2(r.center().x,cy-if self.prefs.compact{10.}else{11.}),size,color);
                        label(painter,pos2(r.center().x,cy+if self.prefs.compact{11.}else{14.}),Align2::CENTER_CENTER,p.name,text,if current{CLAY}else{INK},current);
                        let s=s.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{}\n右键{}收藏",p.hint,if fav{"取消"}else{"添加到"}));if s.clicked(){action=Some(Action::Choose(p))}if s.secondary_clicked(){favorite=Some(p.id)} }
                    }});}
                    index=end;
                }
                if items.is_empty(){ui.add_space(45.);ui.vertical_centered(|ui|{ui.label(note(if query{"未找到匹配的格式或工具"}else{"右键点击格式或工具即可收藏"}));});}
                ui.add_space(8.);
            });
        });if let Some(act)=action{self.perform(act)}if let Some(id)=favorite{if self.prefs.favorites.iter().any(|v|v==id){self.prefs.favorites.retain(|v|v!=id);self.tip("已取消收藏")}else{self.prefs.favorites.push(id.into());self.tip("已添加到收藏")}self.save()}
    }
    fn bottom(&mut self,ctx:&Context){let mut action=None;let mut open=false;let a=&self.art;let mut changed=false;
        TopBottomPanel::bottom("output").exact_height(59.).frame(Frame::new().fill(WHITE).inner_margin(Margin::symmetric(18,0))).show(ctx,|ui|{
            let rect=ui.max_rect();ui.painter().hline(rect.x_range(),rect.top(),Stroke::new(1.0_f32,EDGE));
            let mut row=ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));let ui=&mut row;
            let(r,_)=ui.allocate_exact_size(Vec2::splat(20.),Sense::hover());a.icon(ui.painter(),"folder-output",r.center(),20.,CLAY);ui.label(RichText::new("保存到").color(TEXT));
            let path=self.prefs.folder.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"源文件所在目录".into());let w=(ui.available_width()-566.).clamp(160.,452.);
            let(r,s)=ui.allocate_exact_size(vec2(w,33.),Sense::click());ui.painter().rect_filled(r,6.,BASE);border(ui.painter(),r,6,EDGE);ellipsis(ui.painter(),r.left_center()+vec2(11.,0.),w-21.,&path,13.,TEXT,false);if s.on_hover_text(&path).on_hover_cursor(CursorIcon::PointingHand).clicked(){open=true}
            if a.btn(ui,"","更改",WHITE,CLAY,61.,32.,true).on_hover_text("更改目录并应用到所有待处理任务").clicked(){action=Some(Action::SetOutput)}
            if a.small(ui,"folder-open","打开目录"){open=true}ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                ui.label(RichText::new(worker::timestamp(self.elapsed)).size(13.).color(TEXT));let(r,_)=ui.allocate_exact_size(Vec2::splat(16.),Sense::hover());a.icon(ui.painter(),"timer",r.center(),16.,DIM);ui.add_space(5.);ui.separator();ui.add_space(5.);
                changed|=ui.checkbox(&mut self.prefs.notify,"完成通知").changed();ui.add_space(4.);
                ComboBox::from_id_salt("parallel").width(90.).selected_text(format!("{} 个任务",self.prefs.parallel)).show_ui(ui,|ui|{for n in 1..=4{changed|=ui.selectable_value(&mut self.prefs.parallel,n,format!("{n} 个任务")).changed();}});ui.label(note("同时处理"));
            });
        });if let Some(act)=action{self.perform(act)}if open{let path=self.folder();if let Err(e)=fs::create_dir_all(&path).map_err(|e|e.to_string()).and_then(|_|reveal(&path)){self.tip(e)}}if changed{self.save()}
    }
}
impl App{
    fn center(&mut self,ctx:&Context){let mut action=None;let q=&self.queue;let a=&self.art;let mut select=None;
        CentralPanel::default().frame(Frame::new().fill(BASE).inner_margin(Margin::symmetric(18,16))).show(ctx,|ui|{
            let narrow=ui.available_width()<690.;let empty=q.tasks.is_empty();let n=self.checked.len();let active=q.count(State::Running);let failed=q.count(State::Failed)+q.count(State::Canceled);
            ui.horizontal(|ui|{ui.label(title("处理列表",20.));ui.label(note(format!("共 {} 项",q.tasks.len())));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if a.btn(ui,"trash-2",if narrow{""}else{"清空"},CLEAR,TEXT,if narrow{30.}else{72.},32.,!empty).on_hover_text("清空非运行任务").clicked(){action=Some(Action::Clear)}
                    if a.btn(ui,"list-restart",if narrow{""}else{"重试"},CLEAR,TEXT,if narrow{30.}else{72.},32.,failed>0||n>0).on_hover_text("重置选中任务，未选择时重置全部失败项").clicked(){action=Some(Action::Retry)}
                    if a.btn(ui,"x",if narrow{""}else{"移除"},CLEAR,TEXT,if narrow{30.}else{72.},32.,n>0).on_hover_text("移除勾选项  Delete").clicked(){action=Some(Action::Remove)}
                    if a.btn(ui,"sliders-horizontal",if narrow{"设置"}else{"批量设置"},CLEAR,TEXT,if narrow{72.}else{95.},32.,n>0).on_hover_text("修改所选的同类任务").clicked(){action=Some(Action::EditSelected)}
                    ui.menu_button("更多",|ui|{for(text,op)in [("保存任务列表    Ctrl+S",Action::Save),("加载任务列表    Ctrl+L",Action::Load),("合并所选视频",Action::Quick("t_join")),("合并所选音频",Action::Quick("t_ajoin")),("混流所选文件",Action::Quick("t_mux")),("合并所选 PDF",Action::Quick("d_merge")),("批量重命名副本",Action::Quick("t_rename"))]{if ui.button(text).clicked(){action=Some(op);ui.close_menu();}}});
                });});ui.add_space(2.);
            ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=if narrow{4.}else{9.};for(filter,txt,num)in [(Filter::All,"全部",q.tasks.len()),(Filter::Pending,"等待中",q.count(State::Pending)),(Filter::Running,"处理中",active),(Filter::Done,"已完成",q.count(State::Done)),(Filter::Failed,"异常",failed)]{
                let selected=self.filter==filter;let text=format!("{txt}  {num}");let size=if narrow{12.5}else{13.5};let galley=ui.painter().layout_no_wrap(text,if selected{strong(size)}else{FontId::proportional(size)},if selected{CLAY}else if filter==Filter::Failed&&failed>0{RED}else{DIM});let (r,s)=ui.allocate_exact_size(vec2(galley.size().x+if narrow{14.}else{21.},31.),Sense::click());if s.hovered()||selected{ui.painter().rect_filled(r,7.,if selected{TINT}else{WHITE});}let top_left=r.center()-galley.size()/2.;ui.painter().galley(top_left,galley,TEXT);if s.on_hover_cursor(CursorIcon::PointingHand).clicked()&&self.filter!=filter{self.filter=filter;self.checked.clear();self.last_click=None}
            }});ui.add_space(2.);
            let visible:Vec<_>=q.tasks.iter().enumerate().filter(|(_,t)|self.filter.matches(t)).collect();let h=ui.available_height()-42.;let w=ui.available_width();let (r,_)=ui.allocate_exact_size(vec2(w,h),Sense::hover());let painter=ui.painter();painter.rect_filled(r,12.,WHITE);border(painter,r,12,EDGE);
            if empty||visible.is_empty(){let mut child=ui.new_child(UiBuilder::new().max_rect(r.shrink(8.)).layout(Layout::top_down(Align::Center)));let ui=&mut child;
                if empty{let img_w=(h*0.41).clamp(150.,244.);let ih=img_w*147./256.;ui.add_space(((h-ih-163.)*0.45).max(6.));let(rr,_)=ui.allocate_exact_size(vec2(img_w,ih),Sense::hover());paint_image(ui.painter(),&a.empty,rr);ui.add_space(6.);ui.label(title("拖放文件到这里",21.));ui.label(RichText::new("支持一次添加多个文件或整个文件夹").size(14.).color(DIM));ui.add_space(11.);
                    let mut buttons=ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.center().x-140.,ui.cursor().top()),vec2(280.,41.))).layout(Layout::left_to_right(Align::Center)));
                    if a.btn(&mut buttons,"plus","添加文件",CLAY,WHITE,130.,40.,true).clicked(){action=Some(Action::Add(true))}if a.btn(&mut buttons,"folder-plus","添加文件夹",WHITE,CLAY,142.,40.,true).clicked(){action=Some(Action::Add(false))}
                    let current="先选文件，或点击左侧工具开始".to_string();label(ui.painter(),r.center_bottom()-vec2(0.,30.),Align2::CENTER_CENTER,&current,13.,DIM,false);
                }else{ui.add_space(h*0.38);ui.label(title("此分类中暂无任务",17.));if ui.link("查看全部任务").clicked(){self.filter=Filter::All}}}
            else{
                let table=r.shrink(1.);let head=Rect::from_min_size(table.min,vec2(w-2.,42.));let first=table.left()+13.;let target=table.left()+w*0.455;let status=table.left()+w*0.673;let controls=table.right()-if narrow{83.}else{147.};let cb=Rect::from_center_size(pos2(first+8.,head.center().y),Vec2::splat(16.));
                let all=visible.iter().all(|(_,t)|self.checked.contains(&t.serial));tickbox(ui.painter(),a,cb,all);
                if ui.interact(cb.expand(6.),Id::new("toggleAll"),Sense::click()).on_hover_text("全选当前列表").clicked(){for(_,t)in &visible{if all{self.checked.remove(&t.serial);}else{self.checked.insert(t.serial);}}}
                for(x,txt)in [(first+34.,"来源文件"),(target,"输出格式"),(status,"处理状态"),(controls+10.,"操作")]{label(ui.painter(),pos2(x,head.center().y),Align2::LEFT_CENTER,txt,13.,DIM,false);}
                ui.painter().hline(head.x_range(),head.bottom(),Stroke::new(1.0_f32,EDGE));
                let mut body=ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(head.left_bottom(),table.max)).layout(Layout::top_down(Align::Min)));body.spacing_mut().item_spacing.y=0.;let row_h=if self.prefs.compact{55.}else{75.};
                ScrollArea::vertical().id_salt("tasks").auto_shrink([false,false]).show_rows(&mut body,row_h,visible.len(),|ui,range|{for index in range{
                    let (idx,t)=visible[index];let id=t.serial;let chosen=self.checked.contains(&id);let p=t.job.preset();let color=accent(p);let (row,_)=ui.allocate_exact_size(vec2(ui.available_width(),row_h),Sense::hover());let cy=row.center().y;
                    let cb=Rect::from_center_size(pos2(first+8.,cy),Vec2::splat(16.));let preview=Rect::from_center_size(pos2(first+64.,cy),vec2(62.,40.));let area=Rect::from_min_max(pos2(cb.left()-6.,row.top()),pos2(controls-3.,row.bottom()));let resp=ui.interact(area,Id::new(("row",id)),Sense::click());let pt=ui.painter();
                    if chosen||resp.hovered(){pt.rect_filled(row,0.,if chosen{TINT}else{BASE});}pt.hline(row.x_range(),row.bottom(),Stroke::new(1.0_f32,EDGE));tickbox(pt,a,cb,chosen);
                    let file=t.job.inputs.first();let mut text=file.map(|path|worker::name(path)).unwrap_or_else(||p.name.to_string());if t.job.inputs.len()>1{text=format!("{} 等 {} 项",text,t.job.inputs.len())}
                    let px=if narrow{first+35.}else{first+109.};if !narrow{if let Some(tex)=file.and_then(|p|self.thumbs.get(p,&self.ff)){paint_image(pt,tex,preview)}else{pt.rect_filled(preview,6.,tint(color));a.icon(pt,p.icon,preview.center(),23.,color)}}
                    ellipsis(pt,pos2(px,cy-10.),target-px-14.,&text,14.,INK,true);
                    let subtitle=if t.size>0&&t.output_size>0{let delta=100.*(1.-t.output_size as f64/t.size as f64);let info=if delta>0.5{format!("  节省 {delta:.0}%")}else{String::new()};format!("{} → {}{}",bytes(t.size),bytes(t.output_size),info)}else if t.size>0{bytes(t.size)}else{"本地任务".into()};ellipsis(pt,pos2(px,cy+11.),target-px-14.,&subtitle,12.,DIM,false);
                    ellipsis(pt,pos2(target,cy-10.),status-target-10.,p.name,13.,color,true);ellipsis(pt,pos2(target,cy+11.),status-target-10.,&worker::name(&t.job.output),12.,DIM,false);
                    let sc=match t.state{State::Done=>GREEN,State::Running=>CLAY,State::Failed=>RED,_=>DIM};let running=t.state==State::Running;let avail=controls-status-6.;let record=t.job.id=="t_record"&&running;
                    if running{let progress=if record{format!("录制 {}",worker::timestamp(t.start.unwrap().elapsed().as_secs_f64()))}else if t.progress>0.{format!("{:.0}%",t.progress*100.)}else if !t.detail.is_empty(){t.detail.clone()}else{"准备中".to_string()};ellipsis(pt,pos2(status,cy-10.),avail,&progress,13.,if record{RED}else{CLAY},true);let bar=Rect::from_min_size(pos2(status,cy+8.),vec2(avail-2.,5.));pt.rect_filled(bar,3.,EDGE);pt.rect_filled(Rect::from_min_size(bar.min,vec2(bar.width()*t.progress,5.)),3.,CLAY);}else{
                        let at=pos2(status,cy);let state=t.state.label();let dim=pt.layout_no_wrap(state.into(),FontId::proportional(12.5),sc);let badge=Rect::from_center_size(at+vec2(dim.size().x*0.5+10.,0.),dim.size()+vec2(20.,8.));pt.rect_filled(badge,6.,if t.state==State::Pending{BASE}else{tint(sc)});pt.galley(badge.min+vec2(10.,4.),dim,sc);
                    }
                    if resp.double_clicked(){action=Some(if t.state==State::Done{Action::Open(id)}else if t.state==State::Pending{Action::Edit(id)}else{Action::Detail(id)})}else if resp.clicked(){if !narrow&&resp.interact_pointer_pos().is_some_and(|p|preview.contains(p)){action=Some(Action::Preview(id))}else{select=Some((id,idx))}}
                    resp.clone().on_hover_text(format!("{}\n{}\n{}",file.map(|p|p.display().to_string()).unwrap_or_default(),t.job.output.display(),t.detail)).context_menu(|ui|{
                        for(txt,act)in [("任务详情",Action::Detail(id)),("预览源文件",Action::Preview(id)),("编辑参数",Action::Edit(id)),("移到上一行",Action::Move(id,-1)),("移到下一行",Action::Move(id,1)),("重新排队",Action::RetryOne(id)),("定位输出",Action::Reveal(id)),("从列表移除",Action::RemoveOne(id))]{if ui.button(txt).clicked(){action=Some(act);ui.close_menu();}}
                    });
                    let mut b=ui.new_child(UiBuilder::new().id_salt(id).max_rect(Rect::from_min_size(pos2(controls,cy-15.),vec2(if narrow{70.}else{137.},30.))).layout(Layout::left_to_right(Align::Center)));b.spacing_mut().item_spacing.x=3.;
                    if record{if a.btn(&mut b,"","结束录制",RED,WHITE,71.,30.,true).clicked(){action=Some(Action::Finish(id))}}
                    else{if !narrow&&t.state==State::Done&&a.btn(&mut b,"","打开",TINT,CLAY,58.,30.,true).clicked(){action=Some(Action::Open(id))}if !narrow&&t.state==State::Failed&&a.btn(&mut b,"","原因",WHITE,RED,58.,30.,true).clicked(){action=Some(Action::Detail(id))}let(icon,hint,op)=match t.state{State::Done=>("folder-open","打开输出文件夹",Action::Reveal(id)),State::Running=>("square","取消任务",Action::Cancel(id)),State::Pending=>("sliders-horizontal","编辑任务参数",Action::Edit(id)),_=>("refresh-cw","重新排队",Action::RetryOne(id))};if a.small(&mut b,icon,hint){action=Some(op)}if a.small(&mut b,"info","详细信息"){action=Some(Action::Detail(id))}}
                }});
            }
            ui.add_space(1.);ui.horizontal(|ui|{if self.toast_at.elapsed().as_secs()<8&&!self.toast.is_empty(){ui.add(Label::new(RichText::new(&self.toast).color(CLAY).size(13.)).truncate()).on_hover_text(&self.toast);}else if q.paused{ui.label(note("已暂停调度，正在处理的任务会继续完成"));}else if n>0{ui.label(note(format!("已选 {n} 项")));if n>=2{if ui.link("合并视频").clicked(){action=Some(Action::Quick("t_join"))}if ui.link("合并音频").clicked(){action=Some(Action::Quick("t_ajoin"))}}self.last_click=self.last_click.filter(|id|self.checked.contains(id));}
                else if !empty{ui.label(note(format!("共 {}    已完成 {}    失败 {}    取消 {}",q.tasks.len(),q.count(State::Done),q.count(State::Failed),q.count(State::Canceled))));let progress=q.tasks.iter().map(|t|if t.state==State::Done{1.}else if t.state==State::Running{t.progress}else{0.}).sum::<f32>()/q.tasks.len()as f32;ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.add(ProgressBar::new(progress).desired_width(136.).desired_height(9.).fill(GREEN));ui.label(note(format!("{:.0}%",progress*100.)));});}else{let(r,_)=ui.allocate_exact_size(vec2(15.,22.),Sense::hover());a.icon(ui.painter(),"keyboard",r.center(),16.,DIM);ui.label(note("Ctrl + O 添加文件     ·     F5 开始     ·     右键收藏常用工具"));}});
        });if let Some((id,idx))=select{if let Some(j)=self.last_click.filter(|_|ctx.input(|i|i.modifiers.shift)).and_then(|prev|q.tasks.iter().position(|t|t.serial==prev)){for t in &q.tasks[j.min(idx)..=j.max(idx)]{if self.filter.matches(t){self.checked.insert(t.serial);}}}else if !self.checked.remove(&id){self.checked.insert(id);}self.last_click=Some(id)}if let Some(act)=action{self.perform(act)}
    }
}
fn tickbox(pt:&Painter,a:&Art,rect:Rect,on:bool){if on{pt.rect_filled(rect,4.,CLAY);a.icon(pt,"check",rect.center(),15.,WHITE)}else{pt.rect_filled(rect,4.,WHITE);border(pt,rect,4,Color32::from_rgb(182,174,163));}}
impl App{
    fn shortcuts(&mut self,ctx:&Context){
        if self.manager.open{return}
        if self.dialog!=Dialog::None||!self.suggest.is_empty(){return}
        let dropped=ctx.input(|i|i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect::<Vec<_>>());if !dropped.is_empty(){if let Some(d)=&mut self.draft{if !d.p.no_file(){d.add(dropped)}}else{self.suggest=dropped}}
        if self.draft.is_some(){return}
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(Key::F)){self.home=false;self.asked_search=true}
        if ctx.wants_keyboard_input(){if ctx.input(|i|i.key_pressed(Key::Escape)){self.search.clear()}return}
        use Action::*;
        let act=ctx.input(|i|{if i.modifiers.command{if i.key_pressed(Key::O){Some(Add(!i.modifiers.shift))}else if i.key_pressed(Key::L){Some(Load)}else if i.key_pressed(Key::S){Some(Save)}else{None}}
            else if i.key_pressed(Key::Delete){Some(Remove)}else if i.key_pressed(Key::F1){Some(Help)}else if i.key_pressed(Key::F5){Some(Start)}else if i.key_pressed(Key::Enter){Some(EditSelected)}else{None}});
        if ctx.input(|i|i.modifiers.command&&i.key_pressed(Key::A)){self.checked=self.queue.tasks.iter().filter(|t|self.filter.matches(t)).map(|t|t.serial).collect()}
        if ctx.input(|i|i.key_pressed(Key::Escape)){self.checked.clear()}
        if let Some(act)=act{self.perform(act)}
    }
    fn dialogs(&mut self,ctx:&Context){if self.dialog==Dialog::None{if let Some(mut d)=self.draft.take(){d.show(ctx,&self.art);if let Some(start)=d.action.take(){if let Err(d)=self.commit(d,start){self.draft=Some(*d)}}else if !d.canceled{self.draft=Some(d)}}return}
        let mut ok=false;let mut close=false;let mut act=None;let dialog=self.dialog;
        let (txt,yes)=match dialog{Dialog::Options=>("设置","保存设置"),Dialog::Help=>("使用帮助","知道了"),Dialog::Clear=>("清空任务列表？","清空列表"),Dialog::Stop=>("停止当前队列？","停止处理"),Dialog::Exit=>("仍有任务在运行","停止并退出"),Dialog::Details(_)=>("任务详情","关闭"),Dialog::Record=>("确认开始录屏","开始录制"),_=>return};
        let r=Modal::new(Id::new("dialog")).frame(Frame::window(&ctx.style()).inner_margin(22)).show(ctx,|ui|{ui.set_width(if matches!(dialog,Dialog::Details(_)|Dialog::Options|Dialog::Help){584.}else{400.});
            ui.horizontal(|ui|{ui.label(title(txt,19.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{close=self.art.small(ui,"x","关闭");});});ui.separator();
            ScrollArea::vertical().max_height((ctx.screen_rect().height()-220.).min(530.)).show(ui,|ui|{ui.set_min_width(ui.available_width()-8.);match dialog{
                Dialog::Clear=>{ui.label("移除所有未运行的任务，保留源文件和已有输出。");},Dialog::Stop|Dialog::Exit=>{ui.label("正在转换的任务将取消，未保存的录屏会丢失。已完成的文件会保留。");},
                Dialog::Record=>{ui.label("队列中包含屏幕录像。请先确认屏幕内容及录音设置。开始后可在任务行点击「结束录制」保存视频。");},
                Dialog::Help=>{ui.label(title(concat!("格式工具箱    ",env!("CARGO_PKG_VERSION")),16.));ui.label("先选文件，再选想要的效果，点「开始处理」。新文件会保存在「保存到」显示的位置，原文件保留。点击左侧分类可找更多工具，右键可以收藏。");ui.label("点任务缩略图可预览，双击待处理任务可编辑，双击成品可打开。右键任务可以移动顺序或重新排队。");ui.separator();ui.label(title("键盘操作",15.));for(k,v)in [("Ctrl + O / Ctrl + Shift + O","添加文件 / 文件夹"),("Ctrl + F / Ctrl + A","查找工具 / 全选当前列表"),("Ctrl + S / Ctrl + L","保存 / 加载任务列表"),("F5 / Enter","开始或暂停调度 / 编辑所选"),("Delete / Esc","移除所选 / 取消选择")]{ui.horizontal(|ui|{ui.add_sized([232.,22.],Label::new(k).halign(Align::Min));ui.label(v);});}ui.separator();ui.label(note("仅处理已获授权的媒体。不支持受保护的光盘、加密流或扫描文档 OCR。媒体预览及文档转换由独立的本地组件完成。"));ui.hyperlink_to("源代码与第三方组件许可","https://github.com/GGADB/format-toolbox/blob/main/packaging/NOTICE.md");},
                Dialog::Options=>{let s=&mut self.settings;ui.label(title("新建任务",15.));ui.horizontal(|ui|{ui.label("默认输出");let mut same=s.folder.is_none();if ui.checkbox(&mut same,"与源文件相同").changed(){s.folder=if same{None}else{Some(worker::default_dir())}}if ui.button("选择目录").clicked(){if let Some(path)=FileDialog::new().pick_folder(){s.folder=Some(path)}}});if let Some(d)=&s.folder{ui.label(note(d.display().to_string()));}
                    ui.horizontal(|ui|{ui.label("同时处理");for n in 1..=4{ui.selectable_value(&mut s.parallel,n,format!("{n} 项"));}});ui.checkbox(&mut s.open_done,"队列完成后打开输出目录");ui.checkbox(&mut s.notify,"完成时闪烁任务栏图标");ui.separator();ui.label(title("外观",15.));ui.horizontal(|ui|{ui.label("侧栏配色");for(i,text)in ["暖白","浅绿","淡紫"].iter().enumerate(){ui.selectable_value(&mut s.theme,i,*text);}ui.checkbox(&mut s.compact,"紧凑布局");});
                    ui.separator();ui.label(title("转换引擎",15.));ui.horizontal(|ui|{ui.add(TextEdit::singleline(&mut s.ff).desired_width(399.).hint_text("自动查找 FFmpeg"));if ui.button("浏览").clicked(){if let Some(p)=FileDialog::new().add_filter("FFmpeg",&["exe"]).pick_file(){s.ff=p.display().to_string()}}if ui.button("自动").clicked(){s.ff.clear()}});ui.add(Label::new(note(s.engine())).wrap());ui.label(note(format!("已保存 {} 个自定义格式配置。",s.defaults.len())));if ui.button("恢复所有默认格式配置").clicked(){s.defaults.clear();}
                },
                Dialog::Details(id)=>if let Some(t)=self.queue.tasks.iter().find(|t|t.serial==id){let p=t.job.preset();ui.label(title(format!("{}    ·    {}",p.name,t.state.label()),16.));ui.label(note(p.hint));ui.label(format!("耗时  {:.1} 秒",t.start.map_or(t.seconds,|s|s.elapsed().as_secs_f32())));ui.label(title("来源",14.));for path in &t.job.inputs{ui.label(path.display().to_string());}ui.label(title("输出",14.));ui.label(t.job.output.display().to_string());
                    if t.state==State::Failed{let detail=&t.detail;let brief=if detail.contains("Invalid data found")||detail.contains("Error opening input"){"文件可能已损坏，或格式无法识别。请换一个能正常打开的文件。"}else if detail.contains("matches no streams")||detail.contains("does not contain any stream"){"找不到需要的画面或声音。请检查原文件是否包含相应内容。"}else if detail.contains("Error while opening encoder")||detail.contains("nvenc")||detail.contains("_qsv")||detail.contains("_amf"){"当前编码器无法使用。请打开高级设置，改为 CPU 软件编码再试。"}else if detail.contains("Permission denied"){"没有写入权限，请更换保存位置。"}else if detail.contains("No space left"){"磁盘空间不足，请更换保存位置。"}else{""};if !brief.is_empty(){ui.colored_label(RED,brief);ui.collapsing("技术信息",|ui|{ui.label(detail);});}else{ui.colored_label(RED,detail);}}else if !t.detail.is_empty(){ui.colored_label(CLAY,&t.detail);}
                    if t.state==State::Done&&p.ext=="txt"{use std::io::Read;let mut buf=Vec::new();if let Ok(file)=fs::File::open(&t.job.output){let _=file.take(8192).read_to_end(&mut buf);ui.label(String::from_utf8_lossy(&buf));}}
                    ui.horizontal_wrapped(|ui|{if t.state==State::Done&&ui.button("打开结果").clicked(){act=Some(Action::Open(id))}if t.state!=State::Running&&ui.button("编辑参数").clicked(){act=Some(Action::Edit(id))}if !t.detail.is_empty()&&ui.button("复制信息").clicked(){ctx.copy_text(t.detail.clone())}if ui.button("复制输出路径").clicked(){ctx.copy_text(t.job.output.display().to_string())}});
                },Dialog::None=>()}});
            ui.add_space(8.);ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ok=self.art.btn(ui,"",yes,if matches!(dialog,Dialog::Stop|Dialog::Exit|Dialog::Clear|Dialog::Record){RED}else{CLAY},WHITE,120.,36.,true).clicked();if !matches!(dialog,Dialog::Details(_)|Dialog::Help){close|=ui.button("取消").clicked()}});
        });if r.should_close()||ok||close||act.is_some(){self.dialog=Dialog::None}if ok{match dialog{Dialog::Clear=>{self.queue.tasks.retain(|t|t.state==State::Running);self.checked.clear();self.filter=Filter::All},Dialog::Stop=>{self.queue.stop();self.started=None},Dialog::Exit=>{self.queue.stop();self.exit_wait=true},Dialog::Record=>self.start(),Dialog::Options=>{self.prefs=self.settings.clone();self.ff=self.prefs.engine();self.save()},_=>()}}if let Some(act)=act{self.perform(act)}
    }
    #[cfg(feature="preview")]
    fn screenshot(&mut self,ctx:&Context){if let Some((path,t))=&self.shot{if let Some(img)=ctx.input(|i|i.events.iter().find_map(|e|if let Event::Screenshot{image,..}=e{Some(image.clone())}else{None})){let buf=img.pixels.iter().flat_map(|p|p.to_array()).collect::<Vec<_>>();image::save_buffer(path,&buf,img.width()as u32,img.height()as u32,image::ColorType::Rgba8).unwrap();ctx.send_viewport_cmd(ViewportCommand::Close);self.shot=None;return}if t.elapsed().as_millis()>1150{ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()))}ctx.request_repaint_after(Duration::from_millis(70));}}
}
impl eframe::App for App{fn update(&mut self,ctx:&Context,_:&mut eframe::Frame){self.draw(ctx)}}
impl App{fn draw(&mut self,ctx:&Context){
        self.thumbs.update(ctx);if let Some(t)=self.started{self.elapsed=t.elapsed().as_secs_f64()}
        let finished=self.queue.tick(ctx,&self.ff,self.prefs.parallel);
        if self.queue.running {
            self.batch.extend(self.queue.tasks.iter().filter(|t|t.state==State::Running).map(|t|t.serial));
        }
        if finished {
            self.started=None;
            let (mut done,mut failed,mut canceled)=(0,0,0);
            let mut result=None;
            for task in self.queue.tasks.iter().filter(|t|self.batch.contains(&t.serial)){
                match task.state{
                    State::Done=>{done+=1;result=Some(task.job.output.clone());},
                    State::Failed=>failed+=1,
                    State::Canceled=>canceled+=1,
                    _=>{}
                }
            }
            self.tip(format!("本次处理完毕   成功 {done} 项，失败 {failed} 项，取消 {canceled} 项"));
            if self.prefs.notify{ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational))}
            if self.prefs.open_done{if let Some(path)=result{let _=reveal(&path);}}
        }
        if self.filter!=Filter::All && !self.checked.is_empty(){
            let visible:HashSet<_>=self.queue.tasks.iter().filter(|t|self.filter.matches(t)).map(|t|t.serial).collect();
            self.checked.retain(|id|visible.contains(id));
            self.last_click=self.last_click.filter(|id|visible.contains(id));
        }
        let active=self.queue.count(State::Running)>0;if ctx.input(|i|i.viewport().close_requested())&& active{ctx.send_viewport_cmd(ViewportCommand::CancelClose);self.dialog=Dialog::Exit}if self.exit_wait&&!active{ctx.send_viewport_cmd(ViewportCommand::Close)}
        self.poll_launches(ctx);self.shortcuts(ctx);self.toolbar(ctx);let home=self.home&&(self.welcome_open||self.queue.tasks.is_empty());if !home{self.bottom(ctx)}self.rail(ctx);if !self.home{self.catalogue(ctx)}if self.home&&(self.welcome_open||self.queue.tasks.is_empty()){self.welcome(ctx)}else{self.center(ctx)}if self.manager.open{self.manage(ctx)}else if self.dialog==Dialog::None&&!self.suggest.is_empty(){self.suggestions(ctx)}else{self.dialogs(ctx)}
        if ctx.input(|i|!i.raw.hovered_files.is_empty()){let p=ctx.layer_painter(LayerId::new(Order::Tooltip,Id::new("drag")));let r=ctx.screen_rect().shrink(10.);p.rect_filled(r,13.,Color32::from_rgba_unmultiplied(250,238,224,240));border(&p,r,13,CLAY);self.art.icon(&p,"file-plus-2",r.center()-vec2(0.,31.),44.,CLAY);label(&p,r.center()+vec2(0.,25.),Align2::CENTER_CENTER,"松开以添加源文件",23.,CLAY,true);}
        if self.queue.running||active||self.draft.as_ref().is_some_and(|d|d.waiting()){ctx.request_repaint_after(Duration::from_millis(150))}else if self.toast_at.elapsed().as_secs()<8{ctx.request_repaint_after(Duration::from_secs(1))}
        #[cfg(feature="preview")]self.screenshot(ctx);
    }
}


#[path="home.rs"] mod home;
#[path="components.rs"] mod components;
