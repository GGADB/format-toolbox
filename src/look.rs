use egui::*;
use crate::presets::{Category, Preset};
use std::sync::Arc;
pub const WHITE:Color32=Color32::WHITE;
pub const CLAY:Color32=Color32::from_rgb(176,73,40);
pub const INK:Color32=Color32::from_rgb(46,42,37);
pub const TEXT:Color32=Color32::from_rgb(77,71,64);
pub const DIM:Color32=Color32::from_rgb(110,104,96);
pub const EDGE:Color32=Color32::from_rgb(225,220,210);
pub const BASE:Color32=Color32::from_rgb(250,249,245);
pub const TINT:Color32=Color32::from_rgb(250,234,222);
pub const GREEN:Color32=Color32::from_rgb(49,119,93);
pub const RED:Color32=Color32::from_rgb(176,58,57);
pub const RAIL:Color32=Color32::from_rgb(241,239,232);
pub fn tint(c:Color32)->Color32{WHITE.lerp_to_gamma(c,0.105)}
pub fn accent(p:&Preset)->Color32{match p.id{
    "v_gif"|"v_mov"|"i_gif"|"a_ogg"|"t_ajoin"|"d_epub"|"v_av1"|"t_music"=>Color32::from_rgb(116,85,138),
    "v_mkv"|"i_webp"|"t_mix"|"d_excel"|"t_mux"|"a_flac"=>GREEN,
    "v_avi"|"i_jpg"|"t_crop"|"t_frames"|"t_rename"|"d_zip"|"a_mp3"|"d_7z"=>Color32::from_rgb(163,95,31),
    "v_webm"|"t_download"|"v_mobile"|"i_tiff"|"a_wav"|"t_join"=>Color32::from_rgb(42,119,126),
    "t_record"|"v_flv"|"t_delogo"|"t_silent"|"t_asplit"|"a_ac3"=>RED,
    "d_word"|"d_unpack"|"a_m4a"=>CLAY,
    _=>match p.cat{Category::Audio=>Color32::from_rgb(115,84,135),Category::Document=>RED,Category::Disc=>Color32::from_rgb(42,119,126),_=>CLAY}}}
fn system_font(path:std::path::PathBuf)->std::io::Result<FontData>{
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle,System::Memory::*};
        let file=std::fs::OpenOptions::new().read(true).share_mode(1).open(&path)?;
        let len=file.metadata()?.len();
        if len>0 && len<=isize::MAX as u64 {
            // Keep the two read-only views alive for the process lifetime. Windows
            // retains the backing file; the font parser borrows the mapped bytes.
            unsafe {
                let mapping=CreateFileMappingW(file.as_raw_handle(),std::ptr::null(),PAGE_READONLY,0,0,std::ptr::null());
                if !mapping.is_null(){
                    let view=MapViewOfFile(mapping,FILE_MAP_READ,0,0,0);
                    CloseHandle(mapping);
                    if !view.Value.is_null(){
                        let data=std::slice::from_raw_parts(view.Value.cast::<u8>(),len as usize);
                        return Ok(FontData::from_static(data));
                    }
                }
            }
        }
    }
    std::fs::read(path).map(FontData::from_owned)
}
pub fn fonts()->FontDefinitions{
    let mut fonts=FontDefinitions::default();
    for (key,path) in [("cn","msyh.ttc"),("bold","msyhbd.ttc")]{if let Ok(font)=system_font(std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(||"C:/Windows".into())).join("Fonts").join(path)){
        fonts.font_data.insert(key.into(),Arc::new(font));
        if key=="cn"{fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0,key.into());fonts.families.get_mut(&FontFamily::Monospace).unwrap().push(key.into());}
    }}
    let mut family=fonts.families.get(&FontFamily::Proportional).unwrap().clone();if fonts.font_data.contains_key("bold"){family.insert(0,"bold".into())}fonts.families.insert(FontFamily::Name("strong".into()),family);fonts
}
pub fn init(ctx:&Context){
    ctx.set_theme(Theme::Light);ctx.all_styles_mut(|s|{s.visuals=Visuals::light();
        s.text_styles.insert(TextStyle::Body,FontId::proportional(14.));s.text_styles.insert(TextStyle::Button,FontId::proportional(14.));
        s.text_styles.insert(TextStyle::Small,FontId::proportional(12.));
        s.spacing.item_spacing=vec2(8.,8.);s.spacing.button_padding=vec2(11.,7.);s.spacing.interact_size=vec2(30.,28.);s.spacing.icon_width=16.;s.spacing.icon_width_inner=11.;s.spacing.combo_height=310.;
        let v=&mut s.visuals;v.hyperlink_color=CLAY;v.window_shadow.color=Color32::from_black_alpha(30);v.window_fill=WHITE;v.panel_fill=WHITE;v.extreme_bg_color=WHITE;v.window_stroke=Stroke::new(1.0_f32,EDGE);v.window_corner_radius=13.into();v.selection.bg_fill=Color32::from_rgb(248,213,191);v.selection.stroke=Stroke::new(1.5_f32,CLAY);
        v.widgets.noninteractive.fg_stroke=Stroke::new(1.0_f32,INK); v.widgets.noninteractive.bg_stroke=Stroke::new(1.0_f32,EDGE);
        let w=&mut v.widgets;w.inactive.weak_bg_fill=WHITE;w.inactive.bg_fill=BASE;w.inactive.bg_stroke=Stroke::new(1.0_f32,EDGE);w.inactive.fg_stroke=Stroke::new(1.6_f32,TEXT);
        w.hovered.weak_bg_fill=TINT;w.hovered.bg_fill=TINT;w.hovered.bg_stroke=Stroke::new(1.0_f32,CLAY);w.hovered.fg_stroke=Stroke::new(1.5_f32,CLAY);
        w.active.weak_bg_fill=TINT;w.active.bg_fill=TINT;w.active.fg_stroke=Stroke::new(1.5_f32,CLAY);
        for a in [&mut w.inactive,&mut w.hovered,&mut w.active,&mut w.open]{a.corner_radius=7.into();a.expansion=0.}
    });
}
pub fn strong(size:f32)->FontId{FontId::new(size,FontFamily::Name("strong".into()))}
pub fn title(s:impl Into<String>,n:f32)->RichText{RichText::new(s).font(strong(n)).color(INK)}
pub fn note(s:impl Into<String>)->RichText{RichText::new(s).size(12.5).color(DIM)}
pub fn label(p:&Painter,at:Pos2,anchor:Align2,s:&str,n:f32,c:Color32,bold:bool){p.text(at,anchor,s,if bold{strong(n)}else{FontId::proportional(n)},c);}
pub fn ellipsis(p:&Painter,at:Pos2,max:f32,s:&str,n:f32,c:Color32,bold:bool){let mut job=egui::text::LayoutJob::simple_singleline(s.into(),if bold{strong(n)}else{FontId::proportional(n)},c);job.wrap=egui::text::TextWrapping{max_width:max.max(10.),max_rows:1,break_anywhere:true,..Default::default()};let galley=p.layout_job(job);p.galley(at-vec2(0.,galley.size().y*0.5),galley,c);}
pub fn border(p:&Painter,r:Rect,radius:u8,color:Color32){p.rect_stroke(r,radius,Stroke::new(1.0_f32,color),StrokeKind::Inside);}
pub fn texture(ctx:&Context,id:&str,png:&[u8])->TextureHandle{let img=image::load_from_memory(png).unwrap().to_rgba8();ctx.load_texture(id,ColorImage::from_rgba_unmultiplied([img.width()as usize,img.height()as usize],&img),TextureOptions::LINEAR)}
pub fn paint_image(p:&Painter,t:&TextureHandle,rect:Rect){p.image(t.id(),rect,Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),WHITE);}
pub struct Art{atlas:TextureHandle,pub mark:TextureHandle,pub empty:TextureHandle,icons:std::collections::HashMap<&'static str,Rect>}
impl Art{
    pub fn new(ctx:&Context)->Self{let atlas=texture(ctx,"icons",include_bytes!("../assets/icons.png"));let rows=atlas.size()[1]as f32/64.;let mut icons=std::collections::HashMap::new();for (i,name)in include_str!("../assets/icons.txt").split_whitespace().enumerate(){icons.insert(name,Rect::from_min_size(pos2((i%16)as f32/16.,(i/16)as f32/rows),vec2(1./16.,1./rows)));}Self{atlas,icons,mark:texture(ctx,"mark",include_bytes!("../assets/mark.png")),empty:texture(ctx,"empty",include_bytes!("../assets/empty.png"))}}
    pub fn icon(&self,p:&Painter,key:&str,at:Pos2,size:f32,color:Color32){if let Some(uv)=self.icons.get(key){p.image(self.atlas.id(),Rect::from_center_size(at,Vec2::splat(size)),*uv,color);}}
    pub fn btn(&self,ui:&mut Ui,key:&str,txt:&str,bg:Color32,fg:Color32,w:f32,h:f32,enabled:bool)->Response{
        let(r,resp)=ui.allocate_exact_size(vec2(w,h),if enabled{Sense::click()}else{Sense::hover()});
        let p=ui.painter();let hover=enabled&&resp.hovered();let solid=bg!=WHITE&&bg!=Color32::TRANSPARENT&&bg!=BASE&&bg!=TINT;
        let fill=if !enabled && solid{Color32::from_rgb(237,234,228)}else if hover&&solid{bg.gamma_multiply(0.92)}else if hover{TINT}else{bg};
        let color=if !enabled{Color32::from_rgb(149,142,133)}else if hover&&!solid{CLAY}else{fg};
        p.rect_filled(r,7.,fill); if bg==WHITE||resp.has_focus(){border(p,r,7,if hover||resp.has_focus(){CLAY}else{EDGE})}
        let size=if h>=36.{18.}else{16.};let font=if solid{strong(14.)}else{FontId::proportional(if h>=34.{14.}else{13.})};let text=p.layout_no_wrap(txt.into(),font,color);
        let gap=if txt.is_empty()||key.is_empty(){0.}else{6.};let glyph=if key.is_empty(){0.}else{size};let x=r.center().x-(text.size().x+glyph+gap)/2.;self.icon(p,key,pos2(x+glyph/2.,r.center().y),glyph,color);
        p.galley(pos2(x+glyph+gap,r.center().y-text.size().y/2.),text,color);
        resp.widget_info(||WidgetInfo::labeled(WidgetType::Button,enabled,txt));if enabled{resp.on_hover_cursor(CursorIcon::PointingHand)}else{resp}
    }
    pub fn small(&self,ui:&mut Ui,key:&str,hint:&str)->bool{self.btn(ui,key,"",Color32::TRANSPARENT,TEXT,28.,28.,true).on_hover_text(hint).clicked()}
}
pub fn bytes(v:u64)->String{if v>=1<<30{format!("{:.2} GB",v as f64/1073741824.)}else if v>=1<<20{format!("{:.1} MB",v as f64/1048576.)}else if v>0{format!("{:.1} KB",v as f64/1024.)}else{"—".into()}}
