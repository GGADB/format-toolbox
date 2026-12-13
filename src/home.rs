//! File-first starting point. The full catalogue is always reachable from the rail.
use super::*;
#[derive(Clone,Copy)]
struct Shortcut(&'static str,&'static str,&'static str,&'static str);
const SHRINK: Shortcut=Shortcut("v_mp4","压缩视频","缩小体积，方便发送","minimize");
const AUDIO: Shortcut=Shortcut("a_mp3","提取声音","把视频里的声音存成 MP3","audio-lines");
const CUT: Shortcut=Shortcut("t_trim","剪一段视频","只留下喜欢的片段","scissors");
const PICS: Shortcut=Shortcut("d_picpdf","图片合成 PDF","一张图一页，顺序自己排","images");
const WORD: Shortcut=Shortcut("d_word","PDF 转 Word","把文字变成可编辑的文档","file-pen-line");
const PHOTO: Shortcut=Shortcut("i_jpg","压缩图片","照片变小，保存为 JPG","image");
const COMMON:[Shortcut;6]=[SHRINK,AUDIO,CUT,PICS,WORD,PHOTO];
const OFFICE:[Shortcut;6]=[
    Shortcut("d_pdf","文档转 PDF","Word、Excel、PPT","file-output"),WORD,
    Shortcut("d_excel","PDF 转 Excel","提取表格和文字","file-spreadsheet"),
    PICS,Shortcut("d_merge","合并 PDF","按顺序合成一份文档","file-stack"),SHRINK];
const ZIP:Shortcut=Shortcut("d_zip","打包成 ZIP","多个文件放进一个压缩包","file-archive");
const RENAME:Shortcut=Shortcut("t_rename","批量改名","统一命名，保留原文件","text-cursor-input");
fn suggest(files:&[PathBuf])->Vec<Shortcut>{
    let all=|id:&str|{let p=presets::find(id).unwrap();files.iter().all(|f|!f.is_dir()&&p.for_input(f))};
    let tool=|id:&'static str,name:&'static str|{let p=presets::find(id).unwrap();let text=match id{
        "v_mp4"=>"在手机、电脑上都能播放", "v_gif"=>"把一段视频做成循环动图", "t_join"=>"按顺序拼接同规格的视频", "d_pdf"=>"把 Word 或表格存成 PDF", "d_text"=>"把能选中的文字存成 TXT", "d_pdfpic"=>"每页输出一张 PNG 图片", "d_compress"=>"尽量减小 PDF 的体积", "d_merge"=>"把几份文档拼成一份", "d_pages"=>"挑出需要的页，另存一份", "t_edit"=>"裁剪、调色、加字或拼图", "d_unpack"=>"把压缩包里的文件取出来", "t_tts"=>"把 TXT 存成语音文件", "a_mp3"=>"适合手机、电脑和播放器", "t_hash"=>"检查文件内容有没有变化", _=>p.hint};Shortcut(id,name,text,p.icon)};
    if files.iter().any(|x|x.is_dir()){return vec![ZIP,PICS,SHRINK,PHOTO,AUDIO,tool("d_pdf","文档转 PDF")]}
    if all("d_word"){return vec![WORD,tool("d_text","提取文字"),tool("d_pdfpic","每页存成图片"),tool("d_merge","合并 PDF"),tool("d_pages","只要几页"),tool("d_compress","压缩 PDF")]}
    if all("d_picpdf"){return vec![PICS,PHOTO,tool("i_png","转成 PNG"),tool("t_edit","编辑图片"),RENAME,ZIP]}
    if all("v_mp4"){return vec![SHRINK,AUDIO,CUT,tool("v_mp4","转成 MP4"),tool("v_gif","做成 GIF 动图"),tool("t_join","合并视频")]}
    if files.len()==1 && all("a_mp3"){return vec![tool("a_mp3","转成 MP3"),tool("t_noise","录音降噪"),tool("t_level","统一音量"),tool("t_pause","缩短长停顿"),tool("t_asplit","音频分段"),tool("a_wav","转成 WAV")]}
    if all("a_mp3"){return vec![tool("a_mp3","转成 MP3"),tool("a_wav","转成 WAV"),tool("t_ajoin","合并音频"),tool("t_asplit","音频分段"),tool("t_mix","混合声音"),tool("t_level","统一音量")]}
    let mut options=vec![];for (id,n) in [("d_pdf","文档转 PDF"),("d_unpack","解压文件"),("t_tts","把文字读出来"),("r_cso","压缩光盘镜像"),("r_iso","还原光盘镜像"),("d_epub","做成 EPUB"),("d_azw3","做成 Kindle 电子书")] {if all(id){options.push(tool(id,n))}}
    options.extend([ZIP,RENAME,tool("t_hash","计算文件校验值")]);options.truncate(6);options
}
fn card(ui:&mut Ui,a:&Art,r:Rect,sc:Shortcut,idx:usize)->bool{
    let resp=ui.interact(r,ui.id().with(("quick",idx)),Sense::click());let pt=ui.painter();let hover=resp.hovered()||resp.has_focus();let c=[CLAY,Color32::from_rgb(108,87,136),Color32::from_rgb(49,112,109),Color32::from_rgb(176,100,39),Color32::from_rgb(67,98,138),GREEN][idx%6];
    pt.rect_filled(r,8.,if hover{tint(c)}else{WHITE});border(pt,r,8,if hover{c}else{EDGE});let center=r.left_center();let icon_at=center+vec2(36.,0.);pt.rect_filled(Rect::from_center_size(icon_at,vec2(42.,42.)),12.,tint(c));a.icon(pt,sc.3,icon_at,23.,c);
    ellipsis(pt,center+vec2(70.,-12.),r.width()-98.,sc.1,16.,if hover{c}else{INK},true);
    ellipsis(pt,center+vec2(70.,13.),r.width()-83.,sc.2,12.8,DIM,false);
    if hover{a.icon(pt,"chevron-right",r.right_center()-vec2(17.,11.),15.,c)}
    resp.widget_info(||WidgetInfo::labeled(WidgetType::Button,true,sc.1));resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(sc.2).clicked()
}
impl App{
    fn quick_setup(&mut self,sc:Shortcut,files:Vec<PathBuf>){let p=presets::find(sc.0).unwrap();self.choose(p,files);
        if let Some(d)=&mut self.draft {d.caption=Some(sc.1);if sc.1==SHRINK.1{d.cfg.remove("vbitrate");d.cfg.insert("crf".into(),"28".into());}if sc.1==PHOTO.1{d.cfg.insert("quality".into(),"65".into());}}
    }
    pub(super) fn launch(&mut self,file:PathBuf,editor:bool){
        if !worker::bundle::ready("python"){self.manager.pending=Some((presets::find(if editor{"t_edit"}else{"t_play"}).unwrap(),vec![file]));self.manager.show();return}
        let (tx,rx)=mpsc::channel();self.launches.push(rx);self.tip(if editor{"正在打开图片编辑器…"}else{"正在打开预览…"});
        std::thread::spawn(move||{let child=editor::launch(&file,editor,None);match child{Ok(mut c)=>{let _=tx.send(Ok(()));let _=c.wait();},Err(e)=>{let _=tx.send(Err(e));}}});
    }
    pub(super) fn poll_launches(&mut self,ctx:&Context){let mut msg=None;self.launches.retain(|rx|match rx.try_recv(){Ok(Err(e))=>{msg=Some(e);false},Err(mpsc::TryRecvError::Empty)=>true,_=>false});if let Some(e)=msg{self.tip(e)}if !self.launches.is_empty(){ctx.request_repaint_after(Duration::from_millis(100))}}
    pub(super) fn welcome(&mut self,ctx:&Context){let a=&self.art;let mut quick=None;let mut action=None;
        CentralPanel::default().frame(Frame::new().fill(BASE)).show(ctx,|ui|{let rect=ui.max_rect();let pt=ui.painter().clone();
            let w=(rect.width()-72.).clamp(680.,958.);let h=rect.height();let short=h<630.;let hero_h=(h*0.335).clamp(180.,250.);let card_h=(h*0.137).clamp(74.,99.);let gap=14.;let total=hero_h+2.*card_h+gap+if short{136.}else{169.};let y=rect.top()+((h-total)*0.43).max(14.);let x=rect.center().x-w*0.5;
            label(&pt,pos2(x,y),Align2::LEFT_TOP,"处理文件",if short{27.}else{31.},INK,true);
            let bar=Rect::from_min_size(pos2(x+w-365.,y),vec2(365.,39.));
            pt.rect_filled(bar,8.,WHITE);
            border(&pt,bar,8,if self.home_query.is_empty(){EDGE}else{CLAY});
            a.icon(&pt,"search",bar.left_center()+vec2(20.,0.),18.,CLAY);
            let mut field=ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(38.,0.))).layout(Layout::left_to_right(Align::Center)));
            let response=field.add(TextEdit::singleline(&mut self.home_query).frame(false).desired_width(286.).hint_text("搜索工具，如提取声音、PDF、MP4"));
            let submit=response.lost_focus()&&ctx.input(|i|i.key_pressed(Key::Enter));
            if !self.home_query.is_empty(){
                let clear=Rect::from_center_size(bar.right_center()-vec2(19.,0.),vec2(30.,30.));
                a.icon(&pt,"x",clear.center(),16.,DIM);
                if ui.interact(clear,Id::new("clear-home-query"),Sense::click()).on_hover_text("清空搜索").clicked()||response.lost_focus()&&ctx.input(|i|i.key_pressed(Key::Escape)){self.home_query.clear()}
            }
            let query=self.home_query.trim();
            let results:Vec<_>=if query.is_empty(){vec![]}else{PRESETS.iter().filter(|p|p.matches(query)).take(6).collect()};
            if submit{if let Some(p)=results.first(){action=Some(Action::Choose(p))}}
            let hero=Rect::from_min_size(pos2(x,y+if short{54.}else{66.}),vec2(w,hero_h));pt.rect_filled(hero,20.,Color32::from_rgb(248,238,226));border(&pt,hero,20,Color32::from_rgb(234,217,199));
            let left=x+if short{34.}else{44.};let cy=hero.center().y;let iw=(hero.height()*1.37).min(315.);paint_image(&pt,&a.empty,Rect::from_center_size(pos2(hero.right()-iw*0.60,cy),vec2(iw,iw*0.60)));
            let drop=ui.interact(Rect::from_min_max(hero.min,pos2(hero.right(),cy+12.)),Id::new("hero"),Sense::click());if drop.on_hover_cursor(CursorIcon::PointingHand).clicked(){action=Some(Action::Add(true))}
            let text_y=cy-if short{51.}else{58.};label(&pt,pos2(left,text_y),Align2::LEFT_CENTER,"把文件拖到这里",23.,INK,true);
            label(&pt,pos2(left,text_y+37.),Align2::LEFT_CENTER,"视频、音乐、图片、文档",15.,TEXT,false);
            let buttons=Rect::from_min_size(pos2(left,cy+if short{16.}else{24.}),vec2(330.,46.));let mut row=ui.new_child(UiBuilder::new().max_rect(buttons).layout(Layout::left_to_right(Align::Center)));row.spacing_mut().item_spacing.x=12.;
            if a.btn(&mut row,"plus","选择文件",CLAY,WHITE,148.,46.,true).on_hover_text("可以一次选择多个文件  Ctrl + O").clicked(){action=Some(Action::Add(true))}
            if a.btn(&mut row,"folder-plus","选择文件夹",WHITE,TEXT,150.,46.,true).clicked(){action=Some(Action::Add(false))}
            let title_y=hero.bottom()+if short{30.}else{43.};label(&pt,pos2(x,title_y),Align2::LEFT_CENTER,if query.is_empty(){"常用工具"}else if results.is_empty(){"没有匹配的工具"}else{"搜索结果"},19.,INK,true);
            let r=Rect::from_min_size(pos2(x+w-121.,title_y-18.),vec2(121.,36.));let mut search=ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));if a.btn(&mut search,"search","更多工具",CLEAR,TEXT,121.,36.,true).clicked(){self.search=query.to_owned();self.home=false;self.asked_search=true}
            let w=(w-2.*gap)/3.;for i in 0..6{let sc=if query.is_empty(){if worker::bundle::office(){OFFICE[i]}else{COMMON[i]}}else if let Some(p)=results.get(i){Shortcut(p.id,p.name,p.hint,p.icon)}else{break};let top=title_y+if short{25.}else{30.};let tile=Rect::from_min_size(pos2(x+(i%3)as f32*(w+gap),top+(i/3)as f32*(card_h+gap)),vec2(w,card_h));if card(ui,a,tile,sc,i){if query.is_empty(){quick=Some(sc)}else{action=Some(Action::Choose(results[i]))}}}
            let foot=pos2(rect.center().x,(title_y+2.*card_h+gap+if short{52.}else{70.}).min(rect.bottom()-18.));
            if !self.toast.is_empty()&&self.toast_at.elapsed().as_secs()<8{ellipsis(&pt,pos2(x,foot.y),w*3.,&self.toast,14.,CLAY,false)}else{a.icon(&pt,"badge-check",foot-vec2(103.,0.),17.,GREEN);label(&pt,foot+vec2(10.,0.),Align2::CENTER_CENTER,"在本机处理，保留原文件",13.5,DIM,false)}
        });if let Some(op)=action{self.perform(op)}if let Some(sc)=quick{self.quick_setup(sc,vec![])}
    }
    pub(super) fn suggestions(&mut self,ctx:&Context){let mut pick=None;let mut close=false;let mut custom=None;let items=suggest(&self.suggest);
        let modal=Modal::new(Id::new("suggest")).frame(Frame::window(&ctx.style()).inner_margin(26)).show(ctx,|ui|{ui.set_width(692.);
            ui.horizontal(|ui|{ui.label(title("想怎么处理？",22.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{close=self.art.small(ui,"x","取消")});});
            let name=worker::name(&self.suggest[0]);ui.add(Label::new(RichText::new(if self.suggest.len()>1{format!("{name} 等 {} 项",self.suggest.len())}else{name}).size(15.).color(TEXT)).truncate());ui.add_space(8.);
            for (i,row) in items.chunks(2).enumerate(){ui.horizontal(|ui|{for(j,sc) in row.iter().enumerate(){let r=ui.allocate_space(vec2(341.,78.)).1;if card(ui,&self.art,r,*sc,i*2+j){pick=Some(*sc)}}});}
            ui.add_space(6.);ui.horizontal(|ui|{ComboBox::from_id_salt("custom-tool").selected_text("选择其他格式或工具").width(230.).show_ui(ui,|ui|{for(cat,label,_)in CATEGORIES{ui.label(note(*label));for p in PRESETS.iter().filter(|p|p.cat==*cat&&!p.no_file()){if ui.selectable_label(false,p.name).clicked(){custom=Some(p)}}}});ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button("取消").clicked(){close=true}});});
        });
        if let Some(sc)=pick{let files=std::mem::take(&mut self.suggest);self.quick_setup(sc,files)}else if let Some(p)=custom{let files=std::mem::take(&mut self.suggest);self.choose(p,files)}else if close||modal.should_close(){self.suggest.clear()}
    }
}
