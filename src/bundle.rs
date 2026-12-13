//! Optional overlay. Opening the window reads only the small index, never a converter.
use super::{hidden, Result, Temp};
use serde::Deserialize;
use sha2::{Digest,Sha256};
use std::{collections::HashMap,fs::{self,File,OpenOptions},io::{Read,Seek,SeekFrom,Write},path::{Path,PathBuf},process::Command,sync::OnceLock,time::{Duration,Instant}};
#[derive(Deserialize)]
struct Entry{offset:u64,size:u64,sha:String}
struct Bundle{file:PathBuf,entries:HashMap<String,Entry>,cache:PathBuf,lite:bool,office:bool}
static INDEX:OnceLock<Option<Bundle>>=OnceLock::new();
fn read_index()->Option<Bundle>{
    let file=std::env::current_exe().ok()?;let mut f=File::open(&file).ok()?;
    let end=f.seek(SeekFrom::End(-16)).ok()?;let mut trailer=[0;16];f.read_exact(&mut trailer).ok()?;
    if &trailer[8..]!=b"FTBX0001"{return None}
    let len=u64::from_le_bytes(trailer[..8].try_into().ok()?);if len>8192{return None}
    let start=end.checked_sub(len)?;f.seek(SeekFrom::Start(start)).ok()?;
    let entries:HashMap<String,Entry>=serde_json::from_reader(f.take(len)).ok()?;
    let lite=entries.len()==1&&entries.contains_key("media");
    let office=entries.len()==3&&!entries.contains_key("calibre");
    for name in ["media","python","office","calibre"]{
        if (lite&&name!="media")||(office&&name=="calibre"){continue}
        let e=entries.get(name)?;
        if e.size==0||e.offset.checked_add(e.size)?>start||e.sha.len()!=64||!e.sha.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    }
    let cache=std::env::var_os("RSF_DATA").or_else(||std::env::var_os("LOCALAPPDATA")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("FormatToolbox/runtime");
    let mut entries=entries;
    if lite||office {
        for (name,offset,size,sha) in REMOTE {
            entries.entry(name.into()).or_insert_with(||Entry{offset,size,sha:sha.into()});
        }
    }
    Some(Bundle{file,entries,cache,lite,office})
}
fn index()->Option<&'static Bundle>{INDEX.get_or_init(read_index).as_ref()}
pub fn path(name:&str)->Option<PathBuf>{
    let b=index()?;let e=b.entries.get(name)?;
    let base=if b.lite||optional(name){b.cache.join("lite-1")}else{b.cache.clone()};
    Some(base.join(format!("{name}-{}",&e.sha[..20])))
}
pub fn engine()->Option<PathBuf>{Some(path("media")?.join("bin/ffmpeg.exe"))}
pub fn media(ff:&str)->Result<()>{if engine().as_deref()==Some(Path::new(ff)){ensure("media")?;} Ok(())}
fn valid(dir:&Path,expected:&str,hash:&str)->bool{dir.join(expected).is_file()&&fs::read_to_string(dir.join(".ready")).is_ok_and(|x|x==hash)}
pub fn ensure(name:&str)->Result<Option<PathBuf>>{
    prepare(name,false)
}
fn prepare(name:&str,install:bool)->Result<Option<PathBuf>>{
    let Some(b)=index()else{return Ok(None)};
    let expected=match name{"media"=>"bin/ffmpeg.exe","python"=>"py/python.exe","office"=>"runtime/office/program/soffice.exe","calibre"=>"runtime/calibre/PFiles64/Calibre2/ebook-convert.exe",_=>return Err("组件名无效".into())};
    let e=&b.entries[name];let dest=path(name).unwrap();
    if valid(&dest,expected,&e.sha){return Ok(Some(dest))}
    let external=optional(name);
    if external&&!install{return Err(format!("请先在「组件管理」安装{}",label(name)))}
    let err=|x:std::io::Error|format!("无法准备组件 {name}，请检查可用空间和写入权限。{x}");
    fs::create_dir_all(dest.parent().unwrap()).map_err(err)?;
    // File handles are released by Windows on exit, including after a crash.
    let mut lock=OpenOptions::new();lock.write(true).create(true).truncate(false);
    #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;lock.share_mode(0);}
    let deadline=Instant::now()+Duration::from_secs(180);
    let _guard=loop{match lock.open(dest.with_extension("lock")){Ok(f)=>break f,Err(x) if x.raw_os_error()==Some(32)&&Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(60)),Err(x)=>return Err(err(x))}};
    if valid(&dest,expected,&e.sha){return Ok(Some(dest))}
    let temp=Temp::new(&b.cache)?;let tmp=&temp.0;let stage=tmp.join("data");
    fs::create_dir(&stage).map_err(err)?;
    // Only new files in this private staging directory inherit compression.
    // A volume without NTFS compression still gets a normal extraction.
    #[cfg(windows)]
    if let Some(windows)=std::env::var_os("SystemRoot") {
        let compact=PathBuf::from(windows).join("System32/compact.exe");
        let _=hidden(Command::new(compact).current_dir(&stage).args(["/C","/Q","."])).output();
    }
    let payload=tmp.join("payload.7z");
    let local=if external{offline(b,name)}else{None};
    let (file,offset,size,sha)=if !external{(b.file.clone(),e.offset,e.size,e.sha.as_str())}
        else if let Some(v)=local{v}
        else{
            let curl=PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?).join("System32/curl.exe");
            let end=e.offset+e.size-1;
            let out=hidden(Command::new(curl).args(["-q","-fsSL","--proto","=https","--proto-redir","=https","--connect-timeout","15","--max-time","480","--retry","1","--range",&format!("{}-{end}",e.offset),"--max-filesize",&e.size.to_string(),"-o"]).arg(&payload).arg("https://github.com/GGADB/format-toolbox/releases/download/v1.0.1/FormatToolbox.exe")).output().map_err(err)?;
            if !out.status.success()||payload.metadata().map_err(err)?.len()!=e.size{return Err("下载未完成，请检查网络后重试，或将 v1.0.4 完整版放在轻量版旁边。".into())}
            (payload.clone(),0,e.size,e.sha.as_str())
        };
    let mut src=File::open(&file).map_err(err)?;src.seek(SeekFrom::Start(offset)).map_err(err)?;
    let mut archive=if file!=payload{Some(File::create(&payload).map_err(err)?)}else{None};
    let mut left=size;let mut digest=Sha256::new();let mut buf=vec![0;1024*1024];
    while left>0{let n=left.min(buf.len() as u64)as usize;src.read_exact(&mut buf[..n]).map_err(err)?;digest.update(&buf[..n]);if let Some(f)=archive.as_mut(){f.write_all(&buf[..n]).map_err(err)?}left-=n as u64;}
    drop(archive);drop(src);if format!("{:x}",digest.finalize())!=sha{return Err("组件校验失败，请检查完整版本或重新下载。".into())}
    fs::write(tmp.join("7zr.exe"),include_bytes!("../packaging/7zr.exe")).map_err(err)?;
    let status=hidden(Command::new(tmp.join("7zr.exe")).current_dir(tmp).args(["x","-y","-bsp0","-odata","payload.7z"])).output().map_err(err)?;
    if !status.status.success()||!stage.join(expected).is_file(){return Err(format!("解压 {name} 失败，请检查磁盘空间。{}",String::from_utf8_lossy(&status.stderr)))}
    if external {
        let files=inventory(&stage)?;
        fs::write(stage.join(".files"),serde_json::to_vec(&files).map_err(|x|x.to_string())?).map_err(err)?;
        if dest.exists(){return Err("已有未完成的组件目录，请检查后再安装".into())}
    }
    fs::write(stage.join(".ready"),&e.sha).map_err(err)?;
    if dest.exists(){fs::rename(&dest,tmp.join("incomplete")).map_err(err)?;}
    fs::rename(stage,&dest).map_err(err)?;Ok(Some(dest))
}

const REMOTE:[(&str,u64,u64,&str);3]=[
    ("python",50155103,77342267,"a19db4e363be70e4ca11fedd368ef39a9236d1175675ac3a42709b90259d77ad"),
    ("office",127497370,94117792,"2ee449c4e3dde1c0823cb953ce50fee46a1929398bea19fda2ef16b8c141519b"),
    ("calibre",221615162,67185449,"d438a577af2c592b5a66e9edee7428f51f6aa56faa94cdb39085c561350e4165")];
fn offline(b:&Bundle,name:&str)->Option<(PathBuf,u64,u64,&'static str)>{
    let file=b.file.with_file_name("格式工具箱-v1.0.4.exe");
    if !file.is_file(){return None}
    Some(match name{
        "python"=>(file,48267294,76428862,"eecc4662c6e3a8a6856a45fd5df01779c27d045a3bad2b6d47f203c8e623a6ac"),
        "office"=>(file,124696156,89650616,"63ae62b87e818985d585618de7e32ce10fcfcdb6ae022cb26295d4c49cb2a032"),
        "calibre"=>(file,214346772,66339043,"b267bb20d31050cedeb392c8495c9ac027c0b3068ab196bda70531983497987f"),
        _=>return None})
}
pub fn office()->bool{index().is_some_and(|b|b.office)}
pub fn has_extensions()->bool{index().is_some_and(|b|b.lite||b.office)}
pub fn optional(name:&str)->bool{index().is_some_and(|b|b.lite&&name!="media"||b.office&&name=="calibre")}
pub fn label(name:&str)->&'static str{match name{"python"=>"基础扩展","office"=>"办公文档","calibre"=>"电子书",_=>"影音"}}
pub fn ready(name:&str)->bool{
    let expected=match name{"python"=>"py/python.exe","office"=>"runtime/office/program/soffice.exe","calibre"=>"runtime/calibre/PFiles64/Calibre2/ebook-convert.exe",_=>return false};
    !optional(name)||valid(&path(name).unwrap(),expected,&index().unwrap().entries[name].sha)
}
pub fn source(name:&str)->String{
    let b=index().unwrap();
    if offline(b,name).is_some(){"本地安装".into()}else{format!("下载 {:.1} MB",b.entries[name].size as f64/1e6)}
}
fn inventory(root:&Path)->Result<std::collections::BTreeMap<PathBuf,u64>>{
    use std::os::windows::fs::MetadataExt;
    let mut files=std::collections::BTreeMap::new();let mut dirs=vec![root.to_owned()];
    let err=|e:std::io::Error|e.to_string();
    while let Some(dir)=dirs.pop(){
        if dir.symlink_metadata().map_err(err)?.file_attributes()&1024!=0{return Err("目录包含链接，操作已取消".into())}
        for item in fs::read_dir(dir).map_err(err)?{
            let p=item.map_err(err)?.path();let m=p.symlink_metadata().map_err(err)?;
            if m.file_attributes()&1024!=0{return Err("目录包含链接，操作已取消".into())}
            if m.is_dir(){dirs.push(p)}else{let rel=p.strip_prefix(root).unwrap();if rel!=Path::new(".ready")&&rel!=Path::new(".files"){files.insert(rel.to_owned(),m.len());}}
        }
    }
    Ok(files)
}
pub fn size(name:&str)->u64{
    path(name).and_then(|p|fs::read(p.join(".files")).ok()).and_then(|v|serde_json::from_slice::<HashMap<PathBuf,u64>>(&v).ok()).map_or(0,|v|v.values().sum())
}
pub fn change(name:&str,remove:bool)->Result<()>{
    if !optional(name)||!REMOTE.iter().any(|x|x.0==name){return Err("不可操作的组件".into())}
    if !remove{prepare(name,true)?;return Ok(())}
    use std::os::windows::fs::OpenOptionsExt;
    let dir=path(name).unwrap();
    let _lock=OpenOptions::new().write(true).share_mode(0).open(dir.with_extension("lock")).map_err(|_|"组件正在使用")?;
    if !ready(name)||name=="python"&&(ready("office")||ready("calibre")){return Err("请先卸载办公文档和电子书扩展".into())}
    let files=inventory(&dir)?;
    if fs::read(dir.join(".files")).ok()!=serde_json::to_vec(&files).ok(){return Err("组件目录有额外文件，已保留整个目录".into())}
    let tmp=Temp::new(dir.parent().unwrap())?;
    fs::rename(&dir,tmp.0.join("removed")).map_err(|_|"组件正在使用，请关闭预览和编辑器后重试".to_string())
}
