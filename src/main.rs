#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
mod presets;
mod worker;
mod media;
mod ui;
mod editor;
mod look;
use std::{path::{PathBuf,Path},sync::Arc};
use worker::{Job,Params};
use eframe::egui;
fn absolute(p:impl AsRef<Path>)->PathBuf{std::path::absolute(p.as_ref()).unwrap_or_else(|_|p.as_ref().to_owned())}
fn main()->eframe::Result<()>{
    let args:Vec<String>=std::env::args().skip(1).collect();
    if args.first().is_some_and(|s|s.starts_with("--")){
        #[cfg(windows)] unsafe{use windows_sys::Win32::System::Console::*;AttachConsole(ATTACH_PARENT_PROCESS);}
        match cli(&args){Ok(())=>std::process::exit(0),Err(s)=>{eprintln!("{s}");std::process::exit(1)}}
    }
    // Read the system's CJK fonts while winit sets up the window and the GL surface.
    let fonts=std::thread::spawn(look::fonts);
    let png=image::load_from_memory(include_bytes!("../assets/mark.png")).unwrap().into_rgba8();
    let icon=egui::IconData{width:png.width(),height:png.height(),rgba:png.into_raw()};
    let viewport=egui::ViewportBuilder::default().with_icon(Arc::new(icon)).with_inner_size([1260.,808.]).with_min_inner_size([990.,635.]).with_title("格式工具箱");
    #[cfg(feature="preview")]
    let viewport=if std::env::var_os("RSF_SMALL").is_some(){viewport.with_inner_size([990.,635.])}else{viewport};
    let paths=args.into_iter().map(absolute).filter(|p|p.exists()).collect();
    eframe::run_native("格式工具箱",eframe::NativeOptions{viewport,..Default::default()},Box::new(move|cc|{cc.egui_ctx.set_fonts(fonts.join().unwrap_or_default());Ok(Box::new(ui::App::new(&cc.egui_ctx,paths)))}))
}
fn cli(args:&[String])->worker::Result<()>{
    if args.len()==2 && matches!(args[0].as_str(),"--install-component"|"--remove-component"){
        return worker::bundle::change(&args[1],args[0]=="--remove-component")
    }
    let usage="--list   |   --cli <ID> <输入或 -> <输出> [开始 结束] [--input 路径] [--参数 值]   |   --job 任务.json";
    let mut j=match args[0].as_str(){
        "--list"=>{for p in presets::PRESETS{println!("{}\t{}\t{}\t{}",p.id,p.name,p.ext,p.hint)}return Ok(())},
        "--job" if args.len()==2=>serde_json::from_slice::<Job>(&std::fs::read(&args[1]).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?,
        "--cli" if args.len()>=4=>{
            let mut inputs=Vec::new();if args[2]!="-"{inputs.push(absolute(&args[2]))}
            let mut cfg=Params::new();let mut times=0;let mut options=args[4..].iter();
            while let Some(k)=options.next(){if let Some(k)=k.strip_prefix("--"){let v=options.next().ok_or(usage)?;match k{"input"=>inputs.push(absolute(v)),"password"=>return Err("请使用 RSF_PASSWORD 环境变量传递密码".into()),_=>{cfg.insert(k.into(),v.to_owned());}}}else{times+=1;if times>2{return Err(usage.into())}cfg.insert(if times==1{"start"}else{"end"}.into(),k.clone());}}
            Job{id:args[1].to_owned(),inputs,output:absolute(&args[3]),cfg}
        },_=>return Err(usage.into())};
    for p in &mut j.inputs{*p=absolute(&*p)}j.output=absolute(&j.output);
    for k in ["subtitle","watermark"]{if let Some(v)=j.cfg.get_mut(k){if !v.is_empty(){*v=absolute(&*v).display().to_string()}}}
    if j.id.starts_with("d_"){if let Ok(s)=std::env::var("RSF_PASSWORD"){j.cfg.insert("password".into(),s);}}
    worker::execute(&j,&worker::engine(),&Default::default(),|_,s|println!("{s}"))?;
    println!("已保存 {}",j.output.display());Ok(())
}
