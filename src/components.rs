use super::*;
use worker::bundle as packs;

#[derive(Default)]
pub(super) struct Manager {
    pub open:bool,
    pub pending:Option<(&'static Preset,Vec<PathBuf>)>,
    confirm:Option<&'static str>,
    progress:Option<Receiver<worker::Result<()>>>,
    message:String,
    sizes:[u64;3],
}
const PACKS:[(&str,&str);3]=[("python","PDF、压缩包、预览和图片编辑"),("office","Word、Excel、PPT 转 PDF"),("calibre","EPUB、MOBI 和 AZW3")];
pub(super) fn missing(p:&Preset)->Option<&'static str>{
    if !packs::has_extensions(){return None}
    if (p.helper()||p.external())&&!packs::ready("python"){return Some("python")}
    match p.id{
        "d_pdf" if !packs::ready("office")=>Some("office"),
        "d_epub"|"d_mobi"|"d_azw3" if !packs::ready("calibre")=>Some("calibre"),
        _=>None
    }
}
impl Manager {
    fn refresh(&mut self){self.sizes=PACKS.map(|(name,_)|packs::size(name))}
    pub fn show(&mut self){self.open=true;self.confirm=None;self.message.clear();self.refresh()}
    fn run(&mut self,name:&'static str,remove:bool){
        let(tx,rx)=mpsc::channel();self.progress=Some(rx);
        self.message=format!("正在{}{}…",if remove{"卸载"}else{"安装"},packs::label(name));
        std::thread::spawn(move||{let _=tx.send(packs::change(name,remove));});
    }
}
impl App{
    pub(super) fn manage(&mut self,ctx:&Context){
        let m=&mut self.manager;
        if let Some(rx)=&m.progress{
            match rx.try_recv(){
                Ok(result)=>{m.message=result.err().unwrap_or_else(||"已完成".into());m.progress=None;m.refresh()},
                Err(mpsc::TryRecvError::Disconnected)=>{m.message="操作中断，请重试".into();m.progress=None},
                _=>ctx.request_repaint_after(Duration::from_millis(160))
            }
        }
        let busy=m.progress.is_some();let mut close=false;let mut resume=false;
        let required=m.pending.as_ref().and_then(|(p,_)|missing(p));
        let locked=self.queue.running||self.queue.count(State::Running)>0||!self.launches.is_empty();
        let modal=Modal::new(Id::new("components")).frame(Frame::window(&ctx.style()).inner_margin(24)).show(ctx,|ui|{
            ui.set_width(548.);
            ui.horizontal(|ui|{ui.label(title("组件管理",21.));ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if !busy{close=self.art.small(ui,"x","关闭")}});});
            if let Some((p,_))=&m.pending{ui.label(RichText::new(match required{Some(n)=>format!("{}需要安装{}",p.name,packs::label(n)),None=>format!("{}已就绪",p.name)}).color(CLAY));}
            else{ui.label(note(if packs::office(){"办公版"}else{"轻量版"}));}
            for (i,(name,desc)) in PACKS.iter().copied().enumerate(){
                ui.add_space(6.);ui.separator();ui.add_space(5.);
                let installed=packs::ready(name);
                ui.horizontal(|ui|{
                    ui.vertical(|ui|{ui.set_width(288.);ui.label(title(packs::label(name),16.));ui.label(note(desc));});
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if !packs::optional(name){ui.label(RichText::new("已内置").color(GREEN));}
                        else if installed{
                            let allowed=!busy&&!locked&&(i!=0||!packs::ready("office")&&!packs::ready("calibre"));
                            let confirm=m.confirm==Some(name);
                            if self.art.btn(ui,"trash-2",if confirm{"确认卸载"}else{"卸载"},if confirm{TINT}else{BASE},RED,102.,34.,allowed).on_disabled_hover_text("请先结束任务并卸载依赖此组件的扩展").clicked(){
                                if confirm{m.confirm=None;m.run(name,true)}else{m.confirm=Some(name);m.message="仅卸载该扩展，保留转换结果。".into()}
                            }
                            ui.label(note(format!("文件 {:.1} MB",m.sizes[i] as f64/1e6)));
                        }else if i!=0&&!packs::ready("python"){ui.label(note("先安装基础扩展"));}
                        else if self.art.btn(ui,"cloud-download",&packs::source(name),if required==Some(name){CLAY}else{TINT},if required==Some(name){WHITE}else{CLAY},152.,36.,!busy).clicked(){m.confirm=None;m.run(name,false)}
                    });
                });
            }
            ui.add_space(8.);ui.separator();ui.horizontal_wrapped(|ui|{if busy{ui.spinner();}ui.label(note(&m.message));});
            if !busy&&required.is_none()&&m.pending.is_some(){resume=self.art.btn(ui,"chevron-right","继续处理",CLAY,WHITE,140.,38.,true).clicked()}
        });
        if busy&&ctx.input(|i|i.viewport().close_requested()){ctx.send_viewport_cmd(ViewportCommand::CancelClose)}
        if !busy&&(close||resume||modal.should_close()){
            m.open=false;
            if let Some((p,files))=m.pending.take(){if resume{self.choose(p,files)}else{self.suggest=files}}
        }
    }
}
