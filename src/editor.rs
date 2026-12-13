//! The job draft is independent from the queue until the user confirms.
use crate::{look::*, presets::{self,Category,Preset,PRESETS},worker::{self,Params,Job,Temp}};
use egui::*;
use std::{path::{PathBuf,Path},process::Command,collections::HashSet,sync::mpsc::{Receiver,channel}};
use rfd::FileDialog;
pub fn collect(paths:Vec<PathBuf>,p:Preset)->Vec<PathBuf>{
    let mut files=Vec::new(); for path in paths{if path.is_dir()&&!p.accepts_folder(){let mut todo=vec![path];let mut batch=Vec::new();while let Some(dir)=todo.pop(){if let Ok(rd)=std::fs::read_dir(dir){for e in rd.flatten(){let Ok(m)=e.metadata() else{continue};
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{continue}}
        if m.is_symlink(){continue}let path=e.path();if m.is_dir(){if !worker::name(&path).starts_with(".rsf-"){todo.push(path)}}else if m.is_file()&&p.for_input(&path){batch.push(path)}
    }}}batch.sort();files.extend(batch)}else{files.push(path)}} files
}
pub fn launch(file:&Path,editor:bool,response:Option<&Path>)->worker::Result<std::process::Child>{
    worker::bundle::ensure("python")?;let mut cmd=Command::new(worker::python());cmd.args(["-B","-X","utf8"]).arg(worker::root().join(if editor{"helpers/image_editor.py"}else{"helpers/player.py"})).arg(file);
    if let Some(f)=response{cmd.arg("--edit").arg(f);}
    worker::hidden(&mut cmd).spawn().map_err(|e|format!("无法启动预览，请检查 Python 组件。{e}"))
}
pub fn pick(files:bool)->Vec<PathBuf>{if files{FileDialog::new().set_title("添加源文件").pick_files().unwrap_or_default()}else{FileDialog::new().set_title("选择文件夹").pick_folder().into_iter().collect()}}
fn field(ui:&mut Ui,c:&mut Params,k:&str,hint:&str,w:f32){ui.add(TextEdit::singleline(c.entry(k.into()).or_default()).desired_width(w).hint_text(hint).margin(Margin::symmetric(8,6)).password(k=="password"));}
fn entry(ui:&mut Ui,c:&mut Params,k:&str,label:&str,hint:&str){ui.horizontal(|ui|{ui.add_sized([89.,28.],Label::new(label).halign(Align::Min));field(ui,c,k,hint,ui.available_width()-18.);});}
fn pair(ui:&mut Ui,c:&mut Params,a:(&str,&str,&str),b:(&str,&str,&str)){
    ui.horizontal(|ui|{let w=(ui.available_width()-8.)*0.5;for(k,label,hint) in [a,b]{ui.allocate_ui_with_layout(vec2(w,32.),Layout::left_to_right(Align::Center),|ui|{ui.add_sized([66.,28.],Label::new(label).halign(Align::Min));field(ui,c,k,hint,(w-92.).max(38.))});}});
}
fn toggle(ui:&mut Ui,c:&mut Params,k:&str,label:&str){let mut value=c.get(k).is_some_and(|v|v=="1");if ui.checkbox(&mut value,label).changed(){if value{c.insert(k.into(),"1".into());}else{c.remove(k);}}}
fn choose(ui:&mut Ui,c:&mut Params,k:&str,label:&str,values:&[(&str,&str)]){
    let v=c.entry(k.into()).or_default();ui.horizontal(|ui|{ui.add_sized([89.,28.],Label::new(label).halign(Align::Min));let current=values.iter().find(|(a,_)|*a==v).map(|(_,b)|*b).unwrap_or(values[0].1);ComboBox::from_id_salt(k).selected_text(current).width(ui.available_width()-2.).show_ui(ui,|ui|{for(a,b)in values{ui.selectable_value(v,a.to_string(),*b);}});});
}
fn path_entry(ui:&mut Ui,c:&mut Params,k:&str,label:&str,hint:&str){ui.horizontal(|ui|{ui.label(label);field(ui,c,k,hint,ui.available_width()-91.);if ui.button("浏览").clicked(){if let Some(path)=FileDialog::new().pick_file(){c.insert(k.into(),path.display().to_string());}}});}
pub struct Draft{pub caption:Option<&'static str>,pub advanced:bool,pub p:&'static Preset,pub files:Vec<PathBuf>,pub cfg:Params,pub folder:Option<PathBuf>,pub pattern:String,pub replace:HashSet<u64>,pub error:String,tab:usize,preview:Option<Receiver<worker::Result<Option<Params>>>>,pub scan:Option<Receiver<Vec<PathBuf>>>,pub action:Option<bool>,pub canceled:bool,pub saved:bool}
impl Draft{
    pub fn new(p:&'static Preset,files:Vec<PathBuf>,cfg:Params,folder:Option<PathBuf>)->Self{Self{caption:None,advanced:false,p,files,cfg,folder,pattern:if p.id=="t_rename"{"{n}_{name}".into()}else{String::new()},replace:Default::default(),error:String::new(),tab:0,preview:None,scan:None,action:None,canceled:false,saved:false}}
    pub fn add(&mut self,files:Vec<PathBuf>){if files.is_empty(){return}if files.iter().any(|p|p.is_dir())&&!self.p.accepts_folder(){let (tx,rx)=channel();self.scan=Some(rx);let p=*self.p;std::thread::spawn(move||{let _=tx.send(collect(files,p));});}else{self.files.extend(files)}self.error.clear()}
    pub fn jobs(&self,mut paths:HashSet<String>)->worker::Result<Vec<Job>>{
        let mut cfg=self.cfg.clone();cfg.retain(|_,v|!v.is_empty());let p=self.p;
        if self.scan.is_some()||self.preview.is_some(){return Err("请先完成文件扫描或预览".into())}
        if p.media() && !self.files.is_empty(){let temp=Temp::new(&std::env::temp_dir())?;
            let check=if p.multi(){self.files.as_slice()}else{&self.files[..1]};crate::media::args(p.id,check,&temp.0.join("out"),&serde_json::json!(cfg),&temp.0)?;}
        let mut jobs=vec![];let batches=if p.multi()||self.files.is_empty(){vec![self.files.clone()]}else{self.files.iter().map(|f|vec![f.clone()]).collect()};
        for (idx,inputs)in batches.into_iter().enumerate(){jobs.push(worker::make_job(p,inputs,&cfg,self.folder.as_deref(),&self.pattern,idx+1,&mut paths)?)}Ok(jobs)
    }
    fn preview(&mut self,index:usize){let file=self.files[index].clone();let (tx,rx)=channel();self.preview=Some(rx);std::thread::spawn(move||{let _=tx.send((||{let temp=Temp::new(&std::env::temp_dir())?;let result=temp.0.join("selection.json");let mut c=launch(&file,false,Some(&result))?;let status=c.wait().map_err(|e|e.to_string())?;if !status.success(){return Err("预览窗口未正常打开，请检查播放器组件".into())}if !result.exists(){return Ok(None)}let data=std::fs::read(result).map_err(|e|e.to_string())?;serde_json::from_slice(&data).map(Some).map_err(|e|e.to_string())})());});}
    pub fn waiting(&self)->bool{self.scan.is_some()||self.preview.is_some()}
    fn poll(&mut self){if let Some(Ok(r))=self.preview.as_ref().map(Receiver::try_recv){self.preview=None;match r{Ok(Some(v))=>{for (k,val) in v{if k!="rect"||matches!(self.p.id,"t_crop"|"t_delogo"){self.cfg.insert(k,val);}}self.error.clear();self.tab=0;},Ok(None)=>(),Err(e)=>self.error=e}}
        if let Some(Ok(files))=self.scan.as_ref().map(Receiver::try_recv){self.scan=None;if files.is_empty(){self.error="文件夹中没有适用的文件".into()}self.files.extend(files)}
    }
    fn inputs(&mut self,ui:&mut Ui,a:&Art){let p=self.p;
        if !p.no_file(){ui.horizontal(|ui|{ui.label(title(format!("选好的文件  {}",self.files.len()),15.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
            if self.scan.is_some(){ui.spinner();return}if a.btn(ui,"folder-plus",if p.accepts_folder(){"选目录"}else{"文件夹"},WHITE,TEXT,88.,31.,true).clicked(){self.add(pick(false))}
            if a.btn(ui,"plus","添加文件",TINT,CLAY,103.,31.,true).clicked(){self.add(pick(true))}
        });});
        let mut adjust=None;let mut preview=None;let h=if p.multi(){175.}else{134.};
        Frame::new().inner_margin(6).corner_radius(8).fill(BASE).stroke(Stroke::new(1.0_f32,EDGE)).show(ui,|ui|{ui.set_min_width(ui.available_width());
            if self.files.is_empty(){let (r,s)=ui.allocate_exact_size(vec2(ui.available_width(),h),Sense::click());a.icon(ui.painter(),"file-plus-2",r.center()-vec2(0.,16.),29.,CLAY);label(ui.painter(),r.center()+vec2(0.,17.),Align2::CENTER_CENTER,if p.accepts_folder(){"点击选择目录，也可直接拖入文件"}else{"点击添加或拖放文件至此"},13.,DIM,false);if s.on_hover_cursor(CursorIcon::PointingHand).clicked(){self.add(pick(!p.accepts_folder()))}}
            else{ui.set_min_height(h);ScrollArea::vertical().id_salt("inputs").max_height(h).show_rows(ui,32.,self.files.len(),|ui,range|{for i in range{let item=&self.files[i];ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=3.;ui.label(note(format!("{:02}",i+1)));let previewable=p.media()&&!matches!(p.id,"t_ajoin"|"t_mix");let w=ui.available_width()-if previewable{132.}else{99.};ui.add_sized([w,30.],Label::new(worker::name(item)).truncate().halign(Align::Min)).on_hover_text(item.display().to_string());
                if previewable && a.small(ui,"circle-play","预览并设置时间或选区"){preview=Some(i)}if a.small(ui,"arrow-up","向上移动")&&i>0{adjust=Some((i,i-1))}if a.small(ui,"arrow-down","向下移动")&&i+1<self.files.len(){adjust=Some((i,i+1))}if a.small(ui,"x","移除此项"){adjust=Some((i,i))}
            });}});}
        });
        if let Some((i,j))=adjust{if i==j{self.files.remove(i);}else{self.files.swap(i,j)}}
        if let Some(i)=preview{if self.preview.is_none(){self.preview(i)}}
        if p.media() && !matches!(p.id,"t_ajoin"|"t_mix"){ui.horizontal(|ui|{
            if a.btn(ui,"circle-play",if self.preview.is_some(){"正在预览…"}else{"预览与选段"},WHITE,CLAY,154.,32.,!self.files.is_empty()&&self.preview.is_none()).clicked(){self.preview(0)}ui.label(note("这批文件会使用同一时间段"));});}
        }else{ui.label(title("使用说明",15.));ui.label(p.hint);}
        if p.id=="t_tts"&&self.files.is_empty(){ui.add(TextEdit::multiline(self.cfg.entry("text".into()).or_default()).hint_text("在此输入朗读内容，或在上方添加 TXT 文件").desired_rows(4).desired_width(f32::INFINITY));}
        ui.add_space(4.);ui.label(title("保存到",15.));ui.horizontal(|ui|{let path=self.folder.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"与源文件相同".into());let w=ui.available_width()-145.;let(r,s)=ui.allocate_exact_size(vec2(w,31.),Sense::hover());ellipsis(ui.painter(),r.left_center(),w,&path,13.5,TEXT,false);s.on_hover_text(&path);if a.btn(ui,"folder-open","更改位置",WHITE,TEXT,101.,31.,true).clicked(){if let Some(d)=FileDialog::new().pick_folder(){self.folder=Some(d)}}if a.small(ui,"rotate-ccw","恢复默认目录"){self.folder=if p.no_file()||p.cat==Category::Disc||p.id=="t_tts"{Some(worker::default_dir())}else{None}}});
        if self.advanced||(!p.media()&&p.cat!=Category::Document)||!self.pattern.is_empty(){ui.horizontal(|ui|{ui.label("文件名");ui.add(TextEdit::singleline(&mut self.pattern).desired_width((ui.available_width()-71.).max(120.)).hint_text("保留原名"));if !p.ext.is_empty(){ui.label(note(format!(".{}",p.ext)));}});ui.label(note("支持 {name} 原名、{n} 三位序号。重名自动编号。"));
        if let Some(file)=self.files.first(){if !self.pattern.trim().is_empty(){let example=self.pattern.replace("{n}","001").replace("{name}",&file.file_stem().unwrap_or_default().to_string_lossy());ui.add(Label::new(note(format!("示例  {example}"))).truncate());}}
    }}
    fn options(&mut self,ui:&mut Ui){
        let p=self.p;let id=p.id;let easy=p.media()||p.cat==Category::Document;
        if !easy{self.settings(ui);return}
        ui.horizontal(|ui|{ui.label(title(if self.advanced{"高级设置"}else{"想要的效果"},15.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.link(if self.advanced{"回到简单设置"}else{"高级设置  ›"}).clicked(){self.advanced=!self.advanced;self.tab=0}});});
        if self.advanced{self.settings(ui);return}
        let c=&mut self.cfg;
        let choices=match id{
            "v_mp4"|"v_mp4h"|"v_mkv"|"v_mov"|"v_mobile"=>Some(("crf",["28","","18"],["文件更小","日常使用","画面更清晰"],["适合发给朋友，画质会降低","平衡画质和文件大小，推荐","适合保留细节，文件会更大"])),
            "i_jpg"|"i_webp"=>Some(("quality",["65","","98"],["文件更小","日常使用","保留细节"],["适合聊天和邮件","适合手机、电脑上查看","适合打印，文件会更大"])),
            "t_noise"|"t_level"|"t_pause"|"a_mp3"|"t_mp3"|"a_m4a"=>Some(("abitrate",["96","","256"],["人声","日常使用","高音质"],["适合课程和录音","听歌和看视频都合适","保留更多声音细节"])),
            _=>None};
        if let Some((key,values,names,hints))=choices{
            let mut change=None;
            for i in 0..3{let on=c.get(key).map_or("",String::as_str)==values[i]&&(key!="crf"||c.get("vbitrate").is_none_or(String::is_empty));
                let(r,resp)=ui.allocate_exact_size(vec2(ui.available_width(),61.),Sense::click());let pt=ui.painter();pt.rect_filled(r,9.,if on{TINT}else if resp.hovered(){BASE}else{WHITE});border(pt,r,9,if on||resp.has_focus(){CLAY}else{EDGE});let mark=r.left_center()+vec2(21.,0.);pt.circle_stroke(mark,8.,Stroke::new(1.5_f32,if on{CLAY}else{DIM}));if on{pt.circle_filled(mark,4.5,CLAY);}
                label(pt,mark+vec2(21.,-11.),Align2::LEFT_CENTER,names[i],14.5,if on{CLAY}else{INK},true);label(pt,mark+vec2(21.,11.),Align2::LEFT_CENTER,hints[i],12.5,DIM,false);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked(){change=Some(i)}
            }
            if let Some(i)=change{c.insert(key.into(),values[i].into());if key=="crf"{c.remove("vbitrate");}}
            if key=="crf"||key=="quality"{ui.label(note("实际大小取决于原文件，已经压缩过的文件可能不会变小。"));}
        }else{ui.add_space(3.);ui.label(RichText::new(match id{"d_picpdf"=>"每张图片占一页。用左侧的上下箭头排好顺序，再点开始处理。","d_word"=>"输出可编辑的 Word 文档。扫描件里的图片文字无法直接编辑，复杂排版可能会变。","t_trim"=>"点左侧「预览与选段」，在播放器里选好开始和结束位置。也可以在下面直接输入秒数。","d_merge"=>"按左边从上到下的顺序，合成一份 PDF。","t_crop"|"t_delogo"=>"点左侧「预览与选段」，用鼠标框出要处理的位置。",_=>p.hint}).size(15.).color(TEXT));ui.add_space(6.);}
        match id{
        "t_trim"=>{entry(ui,c,"start","从第几秒","从头开始");entry(ui,c,"end","到第几秒","直到结尾");},
        "t_split"|"t_frames"|"t_asplit"=>entry(ui,c,"interval","间隔（秒）",if id=="t_frames"{"1"}else{"60"}),
        "t_crop"|"t_delogo"=>entry(ui,c,"rect","选中区域","在预览中框选，或填写 x,y,宽,高"),
        "d_pages"=>entry(ui,c,"pages","保留页码","例如 1,3-5,8"),
        "d_lock"|"d_unlock"=>entry(ui,c,"password",if id=="d_lock"{"设置密码"}else{"输入密码"},"只用于本次处理"),
        _=>()}
        if p.cat==Category::Document&&!matches!(id,"d_picpdf"|"d_pdf"|"d_epub"|"d_mobi"|"d_azw3"|"d_lock"|"d_unlock"){entry(ui,c,"password",if matches!(id,"d_zip"|"d_7z"){"设置密码"}else{"文件密码"},"不用密码就留空");}
        if id!="t_trim"&&["start","end"].iter().any(|k|c.get(*k).is_some_and(|x|!x.is_empty())){ui.label(note(format!("选段   {}  至  {}",c.get("start").map_or("开头",String::as_str),c.get("end").map_or("结尾",String::as_str))));}
        ui.add_space(3.);ui.separator();ui.label(note("会生成一份新文件。遇到重名时，会自动加上编号。"));
    }
    fn settings(&mut self,ui:&mut Ui){let p=self.p;let id=p.id;
        let video=p.cat==Category::Video && !matches!(id,"t_audio"|"t_sub"|"t_video"|"t_mux"|"t_silent"|"t_join"|"t_trim"|"v_copy");
        let image=p.cat==Category::Image;
        let audio=p.media()&&!image&&!matches!(id,"t_silent"|"t_join"|"v_copy"|"t_trim"|"t_video"|"t_audio"|"t_sub"|"v_gif"|"t_frames");
        let mut tabs=vec![(0,"基本设置")];if p.media(){if video||image{tabs.push((1,"画面"))}if audio{tabs.push((2,"音频"))}if !image{tabs.push((3,"元数据"))}}
        ui.horizontal(|ui|{for (i,txt)in tabs{ui.selectable_value(&mut self.tab,i,txt);}ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.link("重置").clicked(){self.cfg.clear();self.error.clear();}});});ui.separator();
        let c=&mut self.cfg;
        if self.tab==1{choose(ui,c,"rotate","旋转",&[("","不旋转"),("90","顺时针 90°"),("180","180°"),("270","逆时针 90°")]);
            ui.horizontal_wrapped(|ui|{for(k,t)in [("hflip","水平翻转"),("vflip","垂直翻转"),("grayscale","黑白"),("denoise","降噪"),("sharpen","锐化")]{toggle(ui,c,k,t)}if video{toggle(ui,c,"deshake","防抖");toggle(ui,c,"deinterlace","反交错")}});
            ui.separator();path_entry(ui,c,"watermark","图片水印","选择透明 PNG 等");choose(ui,c,"position","水印位置",&[("","右下"),("tl","左上"),("tr","右上"),("bl","左下"),("center","居中")]);
            if video{path_entry(ui,c,"subtitle","嵌入字幕","SRT / ASS / SSA / VTT");}
        }else if self.tab==2{
            if video{toggle(ui,c,"mute",if id=="t_music"{"移除原声，仅保留背景音乐"}else{"不保留音频"})}
            if video||id=="t_mux"{audio_format(ui,c,id)}
            pair(ui,c,("volume","音量 %","100"),("delay","延迟 ms","0"));pair(ui,c,("fade_in","淡入 秒","0"),("fade_out","淡出 秒","0"));entry(ui,c,"audio_track","音轨序号","0 为第一条");ui.horizontal_wrapped(|ui|{if id!="t_level"{toggle(ui,c,"normalize","响度标准化")}if p.cat==Category::Audio{if id!="t_noise"{toggle(ui,c,"denoise","音频降噪")}if id!="t_pause"{toggle(ui,c,"short_pauses","缩短长停顿")}}});
        }else if self.tab==3{entry(ui,c,"title","标题","保留源标题");entry(ui,c,"artist","艺术家","保留源作者");}
        else if p.media(){
            if matches!(id,"t_crop"|"t_delogo"){entry(ui,c,"rect",if id=="t_crop"{"保留区域"}else{"去标区域"},"x,y,宽,高  或在预览中框选");}
            if matches!(id,"t_split"|"t_frames"|"t_asplit"){entry(ui,c,"interval","间隔（秒）",if id=="t_frames"{"1"}else{"60"});}
            if video||image {if !image&&!matches!(id,"v_gif"|"t_frames"){
                let gpu=matches!(id,"v_mp4"|"v_mkv"|"v_mov"|"v_mp4h"|"v_flv"|"v_m4v"|"v_mobile"|"t_crop"|"t_delogo"|"t_music"|"t_split"|"v_webm"|"v_av1"|"v_ts"|"v_3gp");
                if gpu{let mut gpu_options=vec![("","CPU 软件编码")];if id!="v_webm"{gpu_options.extend([("nvenc","NVIDIA NVENC"),("amf","AMD AMF")])}if id!="v_av1"{gpu_options.push(("qsv","Intel QSV"))}choose(ui,c,"gpu","编码方式",&gpu_options);if c.get("gpu").is_none_or(String::is_empty)&&!matches!(id,"v_webm"|"v_av1"){choose(ui,c,"effort","处理速度",&[("","快速（默认）"),("fast","较快"),("medium","标准"),("slow","慢速，更充分压缩")]);}
                    ui.horizontal(|ui|{ui.label("质量预设");for (v,txt) in [("18","高画质"),("23","均衡"),("28","小体积")]{if ui.selectable_label(c.get("crf").is_some_and(|q|q==v),txt).clicked(){c.insert("crf".into(),v.into());c.remove("vbitrate");}}});
                    pair(ui,c,("crf","质量值","自动"),("vbitrate","码率 k","自动"));ui.label(note("质量值越低越清晰。填写码率后优先使用码率。"));
                }else{entry(ui,c,"vbitrate","码率 kbps","自动");}
            }
            ui.horizontal(|ui|{ui.label("输出尺寸");let sizes=if id=="i_ico"{vec![("默认",""),("32","32"),("64","64"),("128","128"),("256","256")]}else{vec![("默认",""),("480p","480"),("720p","720"),("1080p","1080")]};for (txt,v)in sizes{if ui.small_button(txt).clicked(){c.remove("width");c.insert("height".into(),v.into());}}});
            pair(ui,c,("width","宽度 px","自动"),("height","高度 px","自动"));ui.label(note(if id=="i_ico"{"ICO 最大 256 × 256 像素"}else{"只填宽或高时保持原比例。"}));
            if video&&id!="t_frames"{entry(ui,c,"fps","帧率 fps",if id=="v_gif"{"12"}else{"默认"});}
            if matches!(id,"i_webp"|"i_jpg"|"t_frames"){entry(ui,c,"quality","图片质量","1 – 100");}
            }
            if p.cat==Category::Audio&&audio{audio_format(ui,c,id)}
            if matches!(id,"t_audio"|"t_join"|"t_trim"|"v_copy"){entry(ui,c,"audio_track","选择音轨",if id=="t_audio"{"默认第一条，从 0 计数"}else{"留空保留全部，从 0 计数"});if id!="t_audio"{toggle(ui,c,"mute","不保留音频")}}
            if !matches!(id,"t_ajoin"|"t_mix"){ui.separator();ui.label(title(if image{"视频取帧"}else{"时间范围"},14.));if image{entry(ui,c,"start","取帧时间","默认首帧")}else{pair(ui,c,("start","开始","00:00:00"),("end","结束","到结尾"));ui.label(note("支持秒数或 时:分:秒.毫秒"));}}
            if (audio||video)&&id!="t_mux"{ui.horizontal(|ui|{ui.label("播放速度");field(ui,c,"speed","1.0 倍",95.);toggle(ui,c,"reverse","倒放")});if c.get("reverse").is_some_and(|v|v=="1"){ui.colored_label(RED,"倒放会缓存完整片段，请限制时长。");}}
        }else{match id{
            "t_download"=>entry(ui,c,"url","视频链接","https://…"),
            "t_record"=>{entry(ui,c,"duration","时长（秒）","留空则手动结束");entry(ui,c,"fps","帧率 fps","30");entry(ui,c,"rect","录制区域","x,y,宽,高，留空为全屏");entry(ui,c,"mic","麦克风","DirectShow 名称，留空不录音");let mut cursor=c.get("cursor").is_none_or(|s|s!="0");if ui.checkbox(&mut cursor,"显示鼠标指针").changed(){c.insert("cursor".into(),if cursor{"1"}else{"0"}.into());}ui.colored_label(RED,"开始后将采集桌面内容。点队列中的「结束录制」保存视频，取消会丢弃录像。");},
            "t_tts"=>entry(ui,c,"speech_rate","朗读速度","-10 至 10，默认 0"),
            "t_rename"=>{ui.label("在左侧编辑文件名模板");for v in ["{n}_{name}","照片_{n}","{name}_备份"]{if ui.button(v).clicked(){self.pattern=v.into()}}},
            "r_cd"=>entry(ui,c,"track","音轨编号","默认 1"),
            _ if p.cat==Category::Document=>{if id=="d_pages"{entry(ui,c,"pages","页码范围","1,3-5,8");}if matches!(id,"d_zip"|"d_7z"){entry(ui,c,"level","压缩级别","0 – 9，默认 6");}
                if matches!(id,"d_picpdf"|"d_pdfpic"|"d_compress"){entry(ui,c,"dpi","分辨率 DPI","150");}if matches!(id,"d_picpdf"|"d_compress"){entry(ui,c,"quality","图片质量","1 – 100");}
                if !matches!(id,"d_picpdf"|"d_pdf"|"d_epub"|"d_mobi"|"d_azw3"){entry(ui,c,"password",if id=="d_lock"{"设置密码"}else{"文件密码"},if matches!(id,"d_unlock"|"d_lock"){"必填"}else{"未加密可留空"});ui.label(note("密码仅用于本次任务，不会保存到配置或任务文件。"));}else{ui.label(note(p.hint));}},
            _=>{ui.label(p.hint);if !p.ext.is_empty(){ui.label(note(format!("输出格式    {}",p.ext.to_uppercase())));}}
        }}
    }
    pub fn show(&mut self,ctx:&Context,a:&Art){self.poll();let h=(ctx.screen_rect().height()-224.).clamp(310.,if self.advanced{490.}else if self.p.no_file(){318.}else if self.p.id=="t_tts"{446.}else{354.});let w=(ctx.screen_rect().width()-94.).clamp(840.,935.);
        let result=Modal::new(Id::new("draft")).frame(Frame::window(&ctx.style()).inner_margin(21)).show(ctx,|ui|{
            ui.set_width(w);ui.horizontal(|ui|{let(r,_)=ui.allocate_exact_size(vec2(44.,44.),Sense::hover());ui.painter().rect_filled(r,10.,tint(accent(self.p)));a.icon(ui.painter(),self.p.icon,r.center(),24.,accent(self.p));
                ui.vertical(|ui|{ui.spacing_mut().item_spacing.y=3.;ui.horizontal(|ui|{ui.label(title(self.caption.unwrap_or(self.p.name),19.));if !self.p.no_file()&&self.replace.is_empty(){ComboBox::from_id_salt("preset_picker").selected_text("更换格式").width(110.).show_ui(ui,|ui|{for(cat,label,_)in presets::CATEGORIES{ui.label(note(*label));for p in PRESETS.iter().filter(|p|p.cat==*cat&&!p.external()&&!p.no_file()){if ui.selectable_label(p.id==self.p.id,p.name).clicked(){self.p=p;self.caption=None;self.tab=0;self.cfg.clear();self.error.clear();}}}});}});ui.label(note(if self.advanced||self.p.ext.is_empty(){self.p.hint.into()}else{format!("保存格式    {}",self.p.ext.to_uppercase())}));});ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if a.small(ui,"x","取消"){self.canceled=true}});});
            ui.separator();ui.columns(2,|columns|{for(i,col)in columns.iter_mut().enumerate(){col.set_min_height(h);ScrollArea::vertical().id_salt(("side",i)).auto_shrink([false,false]).max_height(h).show(col,|ui|{ui.set_width(ui.available_width()-9.);if i==0{self.inputs(ui,a)}else{self.options(ui)}});}});
            ui.separator();if !self.error.is_empty(){ui.add(Label::new(RichText::new(&self.error).color(RED)).truncate()).on_hover_text(&self.error);}
            ui.horizontal(|ui|{if self.p.media()&&self.advanced{ui.checkbox(&mut self.saved,"保存为此格式的默认设置");}
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{let new=self.replace.is_empty();if a.btn(ui,if new{"play"}else{"check"},if !new{"保存更改"}else if self.p.id=="t_record"{"开始录制"}else{"开始处理"},CLAY,WHITE,143.,42.,true).on_hover_text(if new{"同时启动列表中的其他待处理任务"}else{"保存当前修改"}).clicked(){self.action=Some(new)}if new&&a.btn(ui,"plus","加入列表",WHITE,TEXT,119.,42.,true).on_hover_text("先放进列表，可稍后统一处理").clicked(){self.action=Some(false)}if ui.button("取消").clicked(){self.canceled=true}});});
        });if result.is_top_modal&&!result.any_popup_open&&ctx.input_mut(|i|i.consume_key(Modifiers::NONE,Key::Escape)){self.canceled=true}
    }
}
fn audio_format(ui:&mut Ui,c:&mut Params,id:&str){if !matches!(id,"a_flac"|"a_wv"|"a_tta"|"a_au"|"a_caf"|"a_alac"|"a_wav"|"a_aiff"){entry(ui,c,"abitrate","码率 kbps","自动");}if id!="a_amr"{choose(ui,c,"rate","采样率",&[("","自动"),("8000","8000 Hz"),("16000","16000 Hz"),("22050","22050 Hz"),("32000","32000 Hz"),("44100","44100 Hz"),("48000","48000 Hz"),("96000","96000 Hz")]);choose(ui,c,"channels","声道",&[("","自动"),("1","单声道"),("2","双声道")]);}}
