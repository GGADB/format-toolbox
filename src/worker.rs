//! Tasks are immutable while running. Only the UI owns the queue. Workers never index rows.
#[path="bundle.rs"] pub mod bundle;
use crate::presets::{find, Preset,Category};
use serde::{Serialize,Deserialize};
use serde_json::json;
use std::{collections::{BTreeMap,HashSet},fs, io::{BufRead,BufReader,Write}, path::{Path,PathBuf}, process::{Child,Command,Stdio},sync::{Arc,atomic::{AtomicU8,Ordering},mpsc::{self,Receiver,Sender}},thread,time::{Instant,Duration}};
pub type Params=BTreeMap<String,String>;
pub type Result<T>=std::result::Result<T,String>;
fn why(e:std::io::Error)->String{e.to_string()}
pub fn root()->PathBuf{
    if let Some(dir)=bundle::path("python"){return dir}
    let here=std::env::current_exe().ok().and_then(|p|p.parent().map(Path::to_path_buf)).unwrap_or_default();
    #[cfg(feature = "portable")]
    return here;
    #[cfg(not(feature = "portable"))]
    if here.join("helpers/run.py").is_file(){here}else{PathBuf::from(env!("CARGO_MANIFEST_DIR"))}
}
pub fn default_dir()->PathBuf{if bundle::path("python").is_some(){if let Ok(exe)=std::env::current_exe(){return exe.with_file_name("输出文件夹")}}root().parent().unwrap_or(&root()).join("输出文件夹")}
pub fn python()->PathBuf{if let Some(dir)=bundle::path("python"){return dir.join("py/python.exe")}root().join(".venv/Scripts/python.exe")}
pub fn engine()->String{
    if let Ok(f)=std::env::var("RSF_FFMPEG"){if !f.trim().is_empty(){return f}}
    if let Some(ff)=bundle::engine(){return ff.display().to_string()}
    let base=root();
    let mut paths=vec![base.join("ffmpeg/ffmpeg.exe"),base.join("bin/ffmpeg.exe"),base.join("ffmpeg.exe")];
    if let Ok(entries)=fs::read_dir(base.join("runtime/ffmpeg")){paths.extend(entries.flatten().map(|e|e.path().join("bin/ffmpeg.exe")))}
    paths.into_iter().find(|p|p.is_file()).map(|p|p.display().to_string()).unwrap_or_else(||"ffmpeg".into())
}
pub fn hidden(cmd:&mut Command)->&mut Command{
    #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    cmd
}
#[derive(Clone,Serialize,Deserialize,Debug)]
pub struct Job{pub id:String,pub inputs:Vec<PathBuf>,pub output:PathBuf,#[serde(default)] pub cfg:Params}
impl Job{
    pub fn preset(&self)->&'static Preset{find(&self.id).expect("validated task")}
    pub fn check(&self)->Result<()> {
        let p=find(&self.id).ok_or_else(||format!("未知任务 {}",self.id))?;
        if p.external(){return Err("此工具请从主窗口启动".into())}
        let n=self.inputs.len();let get=|key:&str|self.cfg.get(key).map(|s|s.trim()).unwrap_or("");
        if p.no_file() && n!=0 {return Err("该工具不需要输入文件".into())}
        if !p.no_file() && n==0 && !(p.id=="t_tts" && !get("text").is_empty()){return Err("请先添加文件".into())}
        if n>1 && !p.multi(){return Err("该操作每个任务只能处理一份输入".into())}
        if matches!(p.id,"t_join"|"t_ajoin"|"d_merge"|"t_mix") && n<2 {return Err("请至少添加两个文件".into())}
        if matches!(p.id,"t_mux"|"t_music") && n!=2 {return Err("先添加一个视频，再添加一个音频".into())}
        if matches!(p.id,"d_unlock"|"d_lock") && self.cfg.get("password").is_none_or(String::is_empty){return Err("请填写 PDF 密码".into())}
        if p.id=="t_download" && !(get("url").starts_with("https://")||get("url").starts_with("http://")){return Err("请填写 HTTP 或 HTTPS 视频地址".into())}
        if matches!(p.id,"t_crop"|"t_delogo") && get("rect").is_empty(){return Err("请在预览中框选区域，或填写 x,y,宽,高".into())}
        if p.id=="t_trim" && get("start").is_empty() && get("end").is_empty(){return Err("请设置剪辑起点或终点".into())}
        if p.id=="d_pages" && get("pages").is_empty(){return Err("请填写需要提取的页码".into())}
        if p.id=="t_rename" && self.inputs.first().and_then(|x|x.extension())!=self.output.extension(){return Err("重命名需保留原扩展名".into())}
        if !p.ext.is_empty() && !self.output.extension().is_some_and(|e|e.eq_ignore_ascii_case(p.ext)){return Err(format!("输出扩展名应为 .{}",p.ext))}
        if self.output.file_name().is_none(){return Err("请选择输出文件名".into())}
        for src in &self.inputs {if !src.exists(){return Err(format!("找不到输入文件 {}",src.display()))} if src.is_dir() && !p.accepts_folder(){return Err("请添加文件而非目录".into())} if src.is_dir() && matches!(p.id,"d_zip"|"d_7z") && self.output.starts_with(src){return Err("请将压缩包保存在源文件夹外".into())}}
        Ok(())
    }
    pub fn safe_export(&self)->Self{let mut j=self.clone();j.cfg.remove("password");j.cfg.remove("ffmpeg");j}
}
pub fn name(path:&Path)->String{path.file_name().unwrap_or_default().to_string_lossy().into()}
pub fn key(path:&Path)->String{std::path::absolute(path).unwrap_or_else(|_|path.to_path_buf()).to_string_lossy().replace('/',"\\").to_lowercase()}
pub fn unique(path:&Path, reserved:&mut HashSet<String>,directory:bool)->PathBuf{
    let mut candidate=path.to_owned(); let mut i=1;
    let stem=if directory{path.file_name()}else{path.file_stem()}.unwrap_or_default().to_string_lossy();
    let ext=if directory {String::new()}else{path.extension().map(|e|format!(".{}",e.to_string_lossy())).unwrap_or_default()};
    while candidate.exists()||!reserved.insert(key(&candidate)){candidate=path.with_file_name(format!("{stem}_{i}{ext}"));i+=1;}
    candidate
}
pub fn make_job(p:&Preset,inputs:Vec<PathBuf>,cfg:&Params,folder:Option<&Path>,pattern:&str,index:usize,reserved:&mut HashSet<String>)->Result<Job>{
    let source=inputs.first(); let stem=source.and_then(|x|x.file_stem()).and_then(|s|s.to_str()).unwrap_or(p.name);
    let target=folder.map(Path::to_path_buf).or_else(||if p.cat==Category::Disc {None}else{source.and_then(|x|x.parent()).map(Path::to_path_buf)}).unwrap_or_else(default_dir);
    let ext=if p.id=="t_rename"{source.and_then(|x|x.extension()).and_then(|s|s.to_str()).unwrap_or("")}else{p.ext};
    let mut base=if pattern.trim().is_empty(){if p.directory()||p.multi(){format!("{stem}_{}",p.name)}else{stem.to_owned()}}else{pattern.trim().replace("{n}",&format!("{index:03}")).replace("{name}",stem)};
    if base.is_empty()||base.ends_with([' ','.'])||base.contains(['\\','/',':','*','?','"','<','>','|'])||base.chars().any(char::is_control){return Err("输出名称不能包含路径分隔符或特殊字符".into())}
    if !ext.is_empty(){base.push('.');base.push_str(ext)}
    let output=unique(&target.join(base),reserved,p.directory());
    let job=Job{id:p.id.into(),inputs,output,cfg:cfg.clone()};job.check()?;Ok(job)
}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum State{Pending,Running,Done,Failed,Canceled}
impl State {pub fn label(self)->&'static str{match self{Self::Pending=>"等待中",Self::Running=>"处理中",Self::Done=>"已完成",Self::Failed=>"失败",Self::Canceled=>"已取消"}}}
pub struct Task{pub serial:u64,pub job:Job,pub state:State,pub progress:f32,pub detail:String,pub control:Arc<AtomicU8>,pub start:Option<Instant>,pub seconds:f32,pub size:u64,pub output_size:u64}
impl Task{
    pub fn new(serial:u64,job:Job)->Self{let size=job.inputs.iter().filter_map(|p|p.metadata().ok()).map(|m|m.len()).sum();Self{serial,job,state:State::Pending,progress:0.,detail:String::new(),control:Default::default(),start:None,seconds:0.,size,output_size:0}}
    pub fn cancel(&self){self.control.store(1,Ordering::Release)}
    pub fn finish_recording(&self){let _=self.control.compare_exchange(0,2,Ordering::AcqRel,Ordering::Acquire);}
}
enum Update{Progress(u64,f32,String),End(u64,Result<()>) }
pub struct Queue{pub tasks:Vec<Task>,pub running:bool,pub paused:bool,pub next:u64,tx:Sender<Update>,rx:Receiver<Update>}
impl Default for Queue{fn default()->Self{let (tx,rx)=mpsc::channel(); Self{tasks:Vec::new(),running:false,paused:false,next:1,tx,rx}}}
impl Queue{
    pub fn add(&mut self,j:Job){self.tasks.push(Task::new(self.next,j));self.next+=1;}
    pub fn count(&self,s:State)->usize{self.tasks.iter().filter(|t|t.state==s).count()}
    pub fn stop(&mut self){self.paused=false;self.running=false;for t in &self.tasks{if t.state==State::Running{t.cancel()}}}
    pub fn reserved(&self,except:&HashSet<u64>)->HashSet<String>{self.tasks.iter().filter(|t|!except.contains(&t.serial)).map(|t|key(&t.job.output)).collect()}
    pub fn retry(&mut self,ids:&HashSet<u64>){let mut paths=self.reserved(ids); for t in &self.tasks{if t.state==State::Running{paths.insert(key(&t.job.output));}}for t in &mut self.tasks{if ids.contains(&t.serial)&&t.state!=State::Running{let mut j=t.job.clone();let Some(p)=find(&j.id)else{t.state=State::Failed;t.detail=format!("无法重试未知任务 {}",j.id);continue};j.output=unique(&j.output,&mut paths,p.directory());*t=Task::new(t.serial,j)}}}
    pub fn tick(&mut self,ctx:&egui::Context,ff:&str,max:usize)->bool{
        while let Ok(update)=self.rx.try_recv(){match update{
          Update::Progress(id,progress,text)=>if let Some(t)=self.tasks.iter_mut().find(|t|t.serial==id){t.progress=progress;t.detail=text},
          Update::End(id,result)=>if let Some(t)=self.tasks.iter_mut().find(|t|t.serial==id){t.seconds=t.start.take().map_or(0.,|s|s.elapsed().as_secs_f32());match result{Ok(())=>{t.output_size=t.job.output.metadata().ok().filter(|x|x.is_file()).map_or(0,|x|x.len());t.progress=1.;t.state=State::Done;t.detail="已完成".into()},Err(s)=>{t.state=if s=="已取消"{State::Canceled}else{State::Failed};t.detail=s}}}
        }}
        if !self.running{return false}
        let mut active=self.count(State::Running);
        if active==0&&self.count(State::Pending)==0{self.running=false;self.paused=false;return true}
        if self.paused{return false}
        let mut recording=self.tasks.iter().any(|t|t.state==State::Running&&t.job.id=="t_record");
        for task in &mut self.tasks{
            if active>=max.clamp(1,4){break}if task.state!=State::Pending || recording && task.job.id=="t_record" {continue}
            task.state=State::Running;task.start=Some(Instant::now());task.detail="正在准备".into();active+=1;
            let (tx,ctx,job,ff,ctrl,id)=(self.tx.clone(),ctx.clone(),task.job.clone(),ff.to_owned(),task.control.clone(),task.serial);
            recording|=job.id=="t_record";
            thread::spawn(move||{
                let r=std::panic::catch_unwind(||execute(&job,&ff,&ctrl,|p,s|{let _=tx.send(Update::Progress(id,p,s));})).unwrap_or_else(|_|Err("后台任务异常中止".into()));
                let _=tx.send(Update::End(id,r));ctx.request_repaint();
            });
        }false
    }
}
// A fresh, sibling staging directory keeps an unsuccessful job from touching existing output.
static SEQ:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
pub struct Temp(pub PathBuf);
impl Temp{pub fn new(parent:&Path)->Result<Self>{fs::create_dir_all(parent).map_err(why)?;loop{let p=parent.join(format!(".rsf-{}-{}",std::process::id(),SEQ.fetch_add(1,Ordering::Relaxed)));match fs::create_dir(&p){Ok(())=>return Ok(Self(p)),Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(why(e))}}}}
impl Drop for Temp{fn drop(&mut self){
    // A killed grandchild may take a moment to release its working directory.
    for ms in [0,10,20,40,80,160,320]{if ms!=0{thread::sleep(Duration::from_millis(ms))}match fs::remove_dir_all(&self.0){Ok(())=>break,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>break,Err(_)=>{}}}
}}
#[cfg(windows)] struct ProcessTree(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)] impl ProcessTree{
    fn attach(child:&Child)->Result<Self>{use std::os::windows::io::AsRawHandle;use windows_sys::Win32::System::JobObjects::*;
        // Owned handle. Closing the job also stops ffmpeg grandchildren of Python on cancellation.
        unsafe{let h=CreateJobObjectW(std::ptr::null(),std::ptr::null());if h.is_null(){return Err(why(std::io::Error::last_os_error()))}let guard=Self(h);let mut info=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(h,JobObjectExtendedLimitInformation,(&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),std::mem::size_of_val(&info)as u32)==0||AssignProcessToJobObject(h,child.as_raw_handle())==0 {return Err(why(std::io::Error::last_os_error()))}Ok(guard)}
    }
}
#[cfg(windows)] impl Drop for ProcessTree{fn drop(&mut self){unsafe{windows_sys::Win32::Foundation::CloseHandle(self.0);}}}
fn seconds(v:&str)->Option<f64>{v.split(':').try_fold(0.,|s,v|Some(s*60.+v.parse::<f64>().ok()?))}
pub fn timestamp(s:f64)->String{let n=s.max(0.)as u64;format!("{:02}:{:02}:{:02}",n/3600,n/60%60,n%60)}
fn probe(ff:&str,file:&Path,ctrl:&AtomicU8,tmp:&Path)->Option<f64>{
    if ctrl.load(Ordering::Acquire)==1{return None}
    let log=tmp.join("duration.log");let output=fs::File::create(&log).ok()?;
    let mut child=hidden(Command::new(ff).args(["-nostdin","-hide_banner","-protocol_whitelist","file,pipe,crypto,data","-i"]).arg(file)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(output).spawn().ok()?;
    #[cfg(windows)] let _tree=match ProcessTree::attach(&child){Ok(tree)=>tree,Err(_)=>{let _=child.kill();let _=child.wait();return None}};
    let deadline=Instant::now()+Duration::from_secs(12);
    loop{if ctrl.load(Ordering::Acquire)==1||Instant::now()>=deadline{let _=child.kill();let _=child.wait();return None}
        match child.try_wait(){Ok(Some(_))=>break,Ok(None)=>thread::sleep(Duration::from_millis(8)),Err(_)=>{let _=child.kill();let _=child.wait();return None}}
    }
    BufReader::new(fs::File::open(log).ok()?).lines().map_while(|s|s.ok()).find_map(|line|seconds(line.split_once("Duration: ")?.1.split(',').next()?.trim()))
}
fn length(ff:&str,job:&Job,ctrl:&AtomicU8,tmp:&Path)->Option<f64>{
    let get=|k:&str|job.cfg.get(k).and_then(|x|seconds(x));
    let t=if let Some(end)=get("end"){end}else if matches!(job.id.as_str(),"t_join"|"t_ajoin"){job.inputs.iter().map(|p|probe(ff,p,ctrl,tmp)).sum::<Option<f64>>()?}else{let file=job.inputs.first()?;if file.metadata().ok()?.len()<2*1024*1024{return None}probe(ff,file,ctrl,tmp)?};
    Some((t-get("start").unwrap_or(0.))/get("speed").unwrap_or(1.))
}
fn run_child(mut cmd:Command,stdin:Option<Vec<u8>>,duration:Option<f64>,tmp:&Path,ctrl:&AtomicU8,mut report:impl FnMut(f32,String))->Result<()>{
    let log=fs::File::create(tmp.join("stderr.log")).map_err(why)?;
    hidden(&mut cmd).current_dir(tmp).stdin(if stdin.is_some(){Stdio::piped()}else{Stdio::null()}).stderr(log).stdout(Stdio::piped());
    let mut child=cmd.spawn().map_err(|e|format!("无法启动处理引擎，请检查设置和运行组件。{e}"))?;
    #[cfg(windows)] let _tree=match ProcessTree::attach(&child){Ok(h)=>h,Err(e)=>{let _=child.kill();let _=child.wait();return Err(e)}};
    if let Some(data)=stdin{let mut pipe=child.stdin.take().unwrap();thread::spawn(move||{let _=pipe.write_all(&data);});}
    let (tx,rx)=mpsc::channel();let pipe=child.stdout.take().unwrap();let reader=thread::spawn(move||{for l in BufReader::new(pipe).lines().map_while(|l|l.ok()){if tx.send(l).is_err(){break}}});
    let mut finishing=false;
    let status=loop{
        match ctrl.load(Ordering::Acquire){1=>{let _=child.kill();let _=child.wait();return Err("已取消".into())},2 if !finishing=>{fs::write(tmp.join("finish"),[]).map_err(why)?;finishing=true;report(0.99,"正在保存录像".into());},_=>()}
        let line=rx.recv_timeout(Duration::from_millis(40));let closed=matches!(line,Err(mpsc::RecvTimeoutError::Disconnected));
        for line in line.into_iter().chain(rx.try_iter().take(64)){
            if let Some(p)=line.strip_prefix("percent=").and_then(|p|p.parse::<f32>().ok()){report((p/100.).clamp(0.,0.999),format!("{p:.0}%"))}
            if let Some(s)=line.strip_prefix("out_time_us=").and_then(|v|v.parse::<f64>().ok()).map(|s|s/1e6){let length=duration.filter(|d|*d>0.).unwrap_or(f64::INFINITY);report((s/length).clamp(0.,0.999) as f32,timestamp(s))}
        }
        if let Some(s)=child.try_wait().map_err(why)?{break s}if closed{thread::sleep(Duration::from_millis(2))}
    };
    let _=reader.join();
    if !status.success(){use std::io::{Read,Seek,SeekFrom};let mut f=fs::File::open(tmp.join("stderr.log")).map_err(why)?;let _=f.seek(SeekFrom::End(-8192));let mut log=Vec::new();let _=f.read_to_end(&mut log);let log=String::from_utf8_lossy(&log);let msg=log.trim().lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");return Err(if msg.is_empty(){format!("引擎退出，状态码 {:?}",status.code())}else{msg})}Ok(())
}
fn publish(from:&Path,to:&Path)->Result<()>{
    // MoveFileW is atomic within this volume and fails when the destination already exists.
    #[cfg(windows)] {use std::os::windows::ffi::OsStrExt; let wide=|p:&Path|p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();if unsafe{windows_sys::Win32::Storage::FileSystem::MoveFileW(wide(from).as_ptr(),wide(to).as_ptr())}==0{return Err(format!("无法写入输出文件（不会替换已有文件） {}",std::io::Error::last_os_error()))}Ok(())}
    #[cfg(not(windows))] {if to.exists(){return Err("输出已存在".into())}fs::rename(from,to).map_err(why)}
}
pub fn execute(job:&Job,ff:&str,ctrl:&AtomicU8,mut report:impl FnMut(f32,String))->Result<()>{
    job.check()?;if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}
    if job.output.try_exists().map_err(why)?{return Err(format!("输出已存在，请重试以自动改名。{}",job.output.display()))}
    let tmp=Temp::new(job.output.parent().ok_or("无效的输出路径")?)?;
    let p=job.preset(); let out=tmp.0.join("result").with_extension(job.output.extension().unwrap_or_default());
    if p.directory(){fs::create_dir(&out).map_err(why)?}
    if p.media()||matches!(p.id,"t_record"|"t_gpu"|"t_devices"|"t_download"|"t_info"|"r_bd"|"r_dvd"){
        if !Path::new(ff).is_file(){report(0.,"准备影音工具".into());}bundle::media(ff)?;
    }
    if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}
    if p.id=="t_rename"{
        use std::io::Read;let mut src=fs::File::open(&job.inputs[0]).map_err(why)?;let size=src.metadata().map_err(why)?.len().max(1);let mut dst=fs::File::create(&out).map_err(why)?;let mut buf=vec![0;1024*1024];let mut done=0;
        loop{if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}let n=src.read(&mut buf).map_err(why)?;if n==0{break}dst.write_all(&buf[..n]).map_err(why)?;done+=n;report(done as f32/size as f32,"正在复制".into())}
    }else if p.helper(){
        if !python().is_file(){report(0.,"准备本地工具".into());}
        bundle::ensure("python")?;
        let mut cfg=job.cfg.clone();cfg.insert("ffmpeg".into(),ff.into());let mut cmd=Command::new(python());cmd.args(["-B","-X","utf8","-u"]).arg(root().join("helpers/run.py"));
        let module=match p.id{"d_pdf"=>Some("office"),"d_epub"|"d_mobi"|"d_azw3"=>Some("calibre"),_=>None};
        if let Some(module)=module {report(0.,"准备文档工具".into());if let Some(dir)=bundle::ensure(module)?{cmd.env("RSF_DOCUMENT_RUNTIME",dir.join("runtime"));}}
        if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}report(0.,"处理中".into());
        let data=json!({"id":job.id,"inputs":job.inputs,"out":out,"cfg":cfg});
        run_child(cmd,Some(data.to_string().into_bytes()),None,&tmp.0,ctrl,report)?
    }else{
        let args=crate::media::args(p.id,&job.inputs,&out,&json!(job.cfg),&tmp.0)?;
        let mut cmd=Command::new(ff);cmd.args(["-loglevel","error","-progress","pipe:1","-nostats"]).args(args);
        let duration=if p.cat==Category::Image{None}else{length(ff,job,ctrl,&tmp.0)};
        if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}
        run_child(cmd,None,duration,&tmp.0,ctrl,report)?
    }
    if ctrl.load(Ordering::Acquire)==1{return Err("已取消".into())}
    if p.directory(){if fs::read_dir(&out).map_err(why)?.next().is_none(){return Err("没有生成文件，请检查输入和参数".into())}}
    else if !out.is_file() || out.metadata().map_err(why)?.len()==0 && !matches!(p.id,"t_rename"|"d_text"){return Err("没有生成有效输出，请检查源文件和时间范围".into())}
    publish(&out,&job.output)
}
