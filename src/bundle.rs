//! Optional overlay. Opening the window reads only the small index, never a converter.
use super::{hidden, Result, Temp};
use serde::Deserialize;
use sha2::{Digest,Sha256};
use std::{collections::HashMap,fs::{self,File,OpenOptions},io::{Read,Seek,SeekFrom,Write},path::{Path,PathBuf},process::Command,sync::OnceLock,time::{Duration,Instant}};
#[derive(Deserialize)]
struct Entry{offset:u64,size:u64,sha:String}
struct Bundle{file:PathBuf,entries:HashMap<String,Entry>,cache:PathBuf}
static INDEX:OnceLock<Option<Bundle>>=OnceLock::new();
fn read_index()->Option<Bundle>{
    let file=std::env::current_exe().ok()?;let mut f=File::open(&file).ok()?;
    let end=f.seek(SeekFrom::End(-16)).ok()?;let mut trailer=[0;16];f.read_exact(&mut trailer).ok()?;
    if &trailer[8..]!=b"FTBX0001"{return None}
    let len=u64::from_le_bytes(trailer[..8].try_into().ok()?);if len>8192{return None}
    let start=end.checked_sub(len)?;f.seek(SeekFrom::Start(start)).ok()?;
    let entries:HashMap<String,Entry>=serde_json::from_reader(f.take(len)).ok()?;
    for name in ["media","python","office","calibre"]{let e=entries.get(name)?;if e.size==0||e.offset.checked_add(e.size)?>start||e.sha.len()!=64||!e.sha.bytes().all(|b|b.is_ascii_hexdigit()){return None}}
    let cache=std::env::var_os("RSF_DATA").or_else(||std::env::var_os("LOCALAPPDATA")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("FormatToolbox/runtime");
    Some(Bundle{file,entries,cache})
}
fn index()->Option<&'static Bundle>{INDEX.get_or_init(read_index).as_ref()}
pub fn path(name:&str)->Option<PathBuf>{let b=index()?;let e=b.entries.get(name)?;Some(b.cache.join(format!("{name}-{}",&e.sha[..20])))}
pub fn engine()->Option<PathBuf>{Some(path("media")?.join("bin/ffmpeg.exe"))}
pub fn media(ff:&str)->Result<()>{if engine().as_deref()==Some(Path::new(ff)){ensure("media")?;} Ok(())}
fn valid(dir:&Path,expected:&str,hash:&str)->bool{dir.join(expected).is_file()&&fs::read_to_string(dir.join(".ready")).is_ok_and(|x|x==hash)}
pub fn ensure(name:&str)->Result<Option<PathBuf>>{
    let Some(b)=index()else{return Ok(None)};
    let expected=match name{"media"=>"bin/ffmpeg.exe","python"=>"py/python.exe","office"=>"runtime/office/program/soffice.exe","calibre"=>"runtime/calibre/PFiles64/Calibre2/ebook-convert.exe",_=>return Err("组件名无效".into())};
    let e=&b.entries[name];let dest=path(name).unwrap();
    if valid(&dest,expected,&e.sha){return Ok(Some(dest))}
    let err=|x:std::io::Error|format!("无法准备组件 {name}，请检查可用空间和写入权限。{x}");
    fs::create_dir_all(&b.cache).map_err(err)?;
    // File handles are released by Windows on exit, including after a crash.
    let mut lock=OpenOptions::new();lock.write(true).create(true).truncate(false);
    #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;lock.share_mode(0);}
    let deadline=Instant::now()+Duration::from_secs(180);
    let _guard=loop{match lock.open(dest.with_extension("lock")){Ok(f)=>break f,Err(x) if x.raw_os_error()==Some(32)&&Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(60)),Err(x)=>return Err(err(x))}};
    if valid(&dest,expected,&e.sha){return Ok(Some(dest))}
    let temp=Temp::new(&b.cache)?;let tmp=&temp.0;let stage=tmp.join("data");
    let mut src=File::open(&b.file).map_err(err)?;src.seek(SeekFrom::Start(e.offset)).map_err(err)?;
    let mut archive=File::create(tmp.join("payload.7z")).map_err(err)?;
    let mut left=e.size;let mut sha=Sha256::new();let mut buf=vec![0;1024*1024];
    while left>0{let n=left.min(buf.len() as u64)as usize;src.read_exact(&mut buf[..n]).map_err(err)?;sha.update(&buf[..n]);archive.write_all(&buf[..n]).map_err(err)?;left-=n as u64;}
    drop(archive);if format!("{:x}",sha.finalize())!=e.sha{return Err("文件校验失败，请重新复制完整的格式工具箱.exe".into())}
    fs::write(tmp.join("7zr.exe"),include_bytes!("../packaging/7zr.exe")).map_err(err)?;
    let status=hidden(Command::new(tmp.join("7zr.exe")).current_dir(tmp).args(["x","-y","-bsp0","-odata","payload.7z"])).output().map_err(err)?;
    if !status.status.success()||!stage.join(expected).is_file(){return Err(format!("解压 {name} 失败，请检查磁盘空间。{}",String::from_utf8_lossy(&status.stderr)))}
    fs::write(stage.join(".ready"),&e.sha).map_err(err)?;
    if dest.exists(){fs::rename(&dest,tmp.join("incomplete")).map_err(err)?;}
    fs::rename(stage,&dest).map_err(err)?;Ok(Some(dest))
}
