//! One catalogue drives the search, task dialog, CLI and output naming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category { Video, Audio, Image, Document, Disc, Tool }
use Category::*;
pub const CATEGORIES: &[(Category,&str,&str)] = &[(Video,"视频","film"),(Audio,"音频","music"),(Image,"图片","image"),(Document,"文档","file-text"),(Disc,"光盘","disc-3"),(Tool,"工具","wrench")];
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str, pub name: &'static str, pub cat:Category,
    pub ext:&'static str, pub icon:&'static str, pub hint:&'static str,
}
impl Preset {
    pub fn multi(self)->bool{matches!(self.id,"t_join"|"t_mux"|"t_ajoin"|"t_mix"|"t_music"|"d_merge"|"d_picpdf"|"d_zip"|"d_7z"|"t_hash"|"r_dvd"|"r_bd")}
    pub fn no_file(self)->bool{matches!(self.id,"t_record"|"t_download"|"t_devices"|"t_gpu")}
    pub fn directory(self)->bool{matches!(self.id,"t_frames"|"t_split"|"t_asplit"|"d_pdfpic"|"d_unpack")}
    pub fn external(self)->bool{matches!(self.id,"t_play"|"t_edit")}
    pub fn helper(self)->bool{matches!(self.cat,Document|Disc)||matches!(self.id,"t_download"|"t_record"|"t_info"|"t_tts"|"t_gpu"|"t_devices"|"t_hash")}
    pub fn media(self)->bool{!self.helper() && !self.external() && self.id!="t_rename"}
    pub fn accepts_folder(self)->bool {self.cat==Disc && !matches!(self.id,"r_iso"|"r_cso") ||matches!(self.id,"d_zip"|"d_7z")}
    pub fn group(self)->&'static str{match self.cat{Video if self.id.starts_with("t_")=>"剪辑与工具", Audio if self.id.starts_with("t_")=>"音频工具",Image if self.external()=>"图片工具",Document if matches!(self.id,"d_epub"|"d_mobi"|"d_azw3")=>"电子书",Document if matches!(self.id,"d_zip"|"d_7z"|"d_unpack")=>"压缩与解压",Document=>"PDF 与办公文档",Disc=>"光盘与镜像",Tool=>"常用工具",_=>"输出格式"}}
    pub fn matches(self,query:&str)->bool{let q=query.trim().to_lowercase().replace(' ',"");let aliases=match self.id{
        "t_noise"=>"音频降噪 去杂音 去噪音 去底噪", "t_level"=>"音量均衡 统一响度 音量标准化", "t_pause"=>"去静音 删除空白 去除静音 去停顿", "v_mp4"=>"压缩视频 视频压缩 视频变小 改大小 转mp4 改格式", "i_jpg"=>"压缩图片 图片压缩 照片变小 图片变小 jpeg 照片压缩", "a_mp3"=>"提取声音 视频转音频 视频转mp3 只要声音 音乐", "t_trim"=>"剪一段视频 裁剪视频 截取片段 剪视频 切视频", "t_join"=>"拼接视频 合并视频 视频拼接", "t_silent"=>"去掉声音 去声音 消音 去除音频", "t_edit"=>"修图 拼图 照片裁剪", "t_record"=>"录屏 屏幕录制", "d_word"=>"pdf转word pdf转docx", "d_picpdf"=>"图片合成pdf 照片转pdf jpg转pdf", "d_pdf"=>"word转pdf docx转pdf ppt转pdf excel转pdf", "d_unpack"=>"解压缩 打开压缩包", _=>""};
        format!("{} {} {} {} {}",self.name,self.ext,self.hint,self.id,aliases).to_lowercase().replace(' ',"").contains(&q)}
    pub fn for_input(self,path:&std::path::Path)->bool{
        let ext=path.extension().and_then(|x|x.to_str()).unwrap_or("").to_ascii_lowercase();
        let typ=|list:&str|list.split_whitespace().any(|e|e==ext);
        let vid=typ("mp4 m4v webm mkv avi mpg mpeg mpe mov qt vob ts m2ts mts m2t flv wmv rm rmvb f4v 3gp 3g2 ogv asf h264 h265 hevc av1 amv mod dv dat mxf m3u8 gif apng bik dav trp swf wtv dvr-ms yuv avs");
        let pic=typ("jpg jpeg jfif png gif webp bmp tga tif tiff ico heic heif avif jxl jp2 pnm ppm psd svg dng cr2 raw exr qoi");
        let aud=typ("mp3 wav m4a m4r flac aac amr ogg oga ac3 dts aiff aif wma opus mka alac ape au mp2 wavpack wv tta caf ra mid m4b adts eac3 ac4");
        match self.id {
            "d_pdf"=>typ("doc docx odt rtf xls xlsx ods ppt pptx odp txt csv"),"d_picpdf"|"t_edit"=>pic,
            "d_zip"|"d_7z"|"t_rename"|"t_hash"|"t_info"=>true,"d_unpack"=>typ("7z zip tar gz tgz bz2 xz"),
            "d_epub"|"d_mobi"|"d_azw3"=>typ("epub mobi azw3 txt html htm pdf docx rtf odt fb2 lit pdb prc cbz cbr markdown md"),
            "t_tts"=>ext=="txt", "t_music"|"t_mux"|"t_play"=>vid||aud||pic,
            "r_iso"=>ext=="cso","r_cso"=>ext=="iso", _=>match self.cat{Video=>vid,Audio=>vid||aud,Image=>vid||pic,Document=>ext=="pdf",_=>true}
        }
    }
}
macro_rules! catalogue {($($cat:ident {$( $id:literal $name:literal $ext:literal $icon:literal $hint:literal; )*})*)=>{pub const PRESETS:&[Preset]=&[$($(Preset{id:$id,name:$name,cat:$cat,ext:$ext,icon:$icon,hint:$hint},)*)*];}}
catalogue! {
Video {
"v_mp4" "MP4" "mp4" "film" "H.264 + AAC，适合手机、电脑和网页";
"v_mkv" "MKV" "mkv" "clapperboard" "H.264 + AAC，适合高清影片归档";
"v_gif" "GIF 动图" "gif" "images" "将视频转为循环动图，可设置宽度、帧率和时间段";
"v_webm" "WebM" "webm" "monitor-play" "VP9 + Opus，网页视频";
"v_mp4h" "H.265" "mp4" "film" "HEVC + AAC，输出 MP4，适合压缩大视频";
"v_avi" "AVI" "avi" "file-video" "MPEG-4 + MP3，适配传统播放器";
"v_mov" "MOV" "mov" "clapperboard" "H.264 + AAC，适合剪辑和苹果设备";
"v_flv" "FLV" "flv" "file-video" "H.264 + AAC，Flash 视频";
"v_wmv" "WMV" "wmv" "monitor-play" "Windows Media 视频";
"v_mpg" "MPG" "mpg" "film" "MPEG-2 视频和 MP2 音频";
"v_3gp" "3GP" "3gp" "smartphone" "H.264 + AAC，移动设备格式";
"v_ts" "TS" "ts" "video" "MPEG 传输流，H.264 + AAC";
"v_m4v" "M4V" "m4v" "file-video" "苹果视频格式，H.264 + AAC";
"v_av1" "AV1" "mp4" "clapperboard" "AV1 + AAC，输出 MP4，软件编码较慢";
"v_vob" "VOB" "vob" "disc" "MPEG-2 + AC3，DVD 视频文件";
"v_ogv" "OGV" "ogv" "file-video" "Theora + Vorbis，开放视频格式";
"v_mobile" "移动设备" "mp4" "smartphone" "移动端 MP4，H.264 + AAC";
"v_copy" "换封装" "mp4" "arrow-right-left" "直接复制到 MP4，音视频流需要兼容 MP4";
"t_join" "视频合并" "mp4" "merge" "按列表顺序无损拼接，需相同编码、分辨率、音轨和时基";
"t_mux" "混流" "mkv" "combine" "先视频、后音频，替换原音轨并保存为 MKV";
"t_split" "视频分割" "" "split" "按固定时间分段，导出多个 MP4 文件";
"t_trim" "快速剪辑" "mp4" "scissors" "无损截取 MP4，起点对齐关键帧。精确剪辑请在 MP4 转换中设置时间";
"t_crop" "画面裁剪" "mp4" "crop" "在预览中框选保留区域或输入坐标和尺寸";
"t_delogo" "去除水印" "mp4" "eraser" "框选要淡化的区域，使用周围像素填补";
"t_frames" "导出帧" "" "images" "按时间间隔保存为多张 JPG 图片";
"t_music" "添加音乐" "mp4" "music" "先选带原声的视频，再选背景音乐，保留原声";
"t_silent" "视频静音" "mp4" "volume-x" "快速去掉所有音轨，视频流不重编码";
"t_video" "分离视频" "mkv" "video" "只保留原始视频流，输出 MKV";
"t_sub" "提取字幕" "srt" "captions" "导出第一条文本字幕轨道为 SRT";
"t_record" "屏幕录像" "mp4" "monitor-dot" "录制桌面或指定区域，开始前请确认画面和麦克风";
"t_play" "播放器" "" "circle-play" "打开本地音视频或图片，支持全屏播放和截图";
"t_download" "视频下载" "mp4" "cloud-download" "输入获授权的公开网页或视频链接，保存为 MP4";
}
Audio {
"a_mp3" "MP3" "mp3" "music" "通用音频，默认 192 kbps";
"a_wav" "WAV" "wav" "audio-lines" "PCM 无损，适合编辑和采样";
"a_flac" "FLAC" "flac" "audio-waveform" "无损音频压缩";
"a_m4a" "M4A" "m4a" "music-2" "AAC 音频，苹果设备兼容";
"a_wma" "WMA" "wma" "file-audio" "Windows Media 音频";
"a_aac" "AAC" "aac" "audio-lines" "ADTS 封装 AAC";
"a_ogg" "OGG" "ogg" "music" "OGG Vorbis，适合游戏和网页";
"a_opus" "Opus" "opus" "mic" "高效语音、音乐编码";
"a_ac3" "AC3" "ac3" "volume-2" "杜比数字音频";
"a_dts" "DTS" "dts" "volume-2" "DTS 数字音频，实验性编码器";
"a_amr" "AMR" "amr" "mic" "8 kHz 单声道语音";
"a_mp2" "MP2" "mp2" "music" "MPEG Layer II 音频";
"a_aiff" "AIFF" "aiff" "audio-waveform" "未压缩 PCM 音频";
"a_alac" "ALAC" "m4a" "audio-lines" "苹果无损音频 M4A";
"a_wv" "WavPack" "wv" "audio-waveform" "无损压缩音频，保存为 WV";
"a_tta" "TTA" "tta" "audio-waveform" "True Audio 无损音乐";
"a_au" "AU" "au" "audio-lines" "Sun AU 未压缩音频";
"a_caf" "CAF" "caf" "audio-lines" "苹果 Core Audio 未压缩音频";
"a_eac3" "E-AC3" "eac3" "volume-2" "杜比数字增强音频";
"a_m4r" "M4R" "m4r" "smartphone" "iPhone 铃声音频，按需设置时间范围";
"t_ajoin" "音频合并" "mp3" "merge" "按列表顺序拼接为 MP3";
"t_asplit" "音频分割" "" "scissors" "按固定时间分段，导出多段 MP3";
"t_mix" "音频混合" "mp3" "blend" "将多条音轨同时混合为 MP3";
"t_audio" "分离音轨" "mka" "split" "不重编码，提取原始音频到 MKA";
"t_mp3" "提取音频" "mp3" "file-music" "从视频中提取音频并转为 MP3";
"t_noise" "录音降噪" "mp3" "mic" "降低持续的背景杂音，保存为 MP3";
"t_level" "统一音量" "mp3" "volume-2" "响度标准化至 -16 LUFS，保存为 MP3";
"t_pause" "缩短长停顿" "mp3" "scissors" "缩短录音里超过 1 秒的静音，保存为 MP3";
"t_tts" "文字朗读" "wav" "mic" "输入文字或选择 TXT，使用系统本地语音合成 WAV";
}
Image {
"i_jpg" "JPG" "jpg" "image" "JPEG 照片压缩，也可截取视频画面";
"i_png" "PNG" "png" "file-image" "无损图片，可保留透明通道";
"i_webp" "WebP" "webp" "image" "网页压缩图片，质量 100 为无损";
"i_ico" "ICO" "ico" "panels-top-left" "Windows 图标";
"i_bmp" "BMP" "bmp" "file-image" "位图格式";
"i_gif" "GIF" "gif" "images" "静态 GIF，生成动图请使用视频分类";
"i_tiff" "TIFF" "tiff" "gallery-horizontal-end" "TIF 无损图像";
"i_tga" "TGA" "tga" "image" "Targa 纹理图片";
"t_edit" "图片编辑" "" "wand-sparkles" "打开图片进行裁剪、调色、水印和拼图";
}
Document {
"d_merge" "PDF 合并" "pdf" "file-stack" "按列表顺序合并多个 PDF 文件";
"d_compress" "PDF 压缩" "pdf" "minimize" "重整文档对象并压缩 PDF，已压缩文件可能不会变小";
"d_picpdf" "图片转 PDF" "pdf" "file-image" "每张图片一页，支持调整顺序";
"d_pdfpic" "PDF 转图片" "" "images" "按页生成 PNG 图片";
"d_text" "PDF 转文本" "txt" "file-text" "提取 PDF 中可选择的文字，不包含 OCR";
"d_word" "PDF 转 Word" "docx" "file-pen-line" "将 PDF 转换为可编辑的 DOCX";
"d_excel" "PDF 转表格" "xlsx" "file-spreadsheet" "提取表格与文本到 Excel 工作簿";
"d_pdf" "文档转 PDF" "pdf" "file-output" "通过本地 LibreOffice 转换 Word、Excel、PPT 等文档";
"d_lock" "PDF 加密" "pdf" "file-lock" "设置打开 PDF 所需的密码";
"d_unlock" "PDF 解密" "pdf" "file-key" "输入正确的密码，另存为无密码 PDF";
"d_pages" "提取页面" "pdf" "files" "指定页码及顺序生成新 PDF";
"d_zip" "ZIP 压缩" "zip" "file-archive" "将文件和文件夹打包为 ZIP，可设密码";
"d_7z" "7Z 压缩" "7z" "folder-archive" "将文件和文件夹打包为 7Z，可设密码";
"d_unpack" "解压文件" "" "package-open" "将 ZIP、7Z、TAR 等解压到独立目录";
"d_epub" "EPUB" "epub" "book-open" "转换为 EPUB 电子书";
"d_mobi" "MOBI" "mobi" "book-marked" "转换为 MOBI 电子书";
"d_azw3" "AZW3" "azw3" "book-text" "转换为 Kindle AZW3 电子书";
}
Disc {
"r_bd" "蓝光转 MKV" "mkv" "disc-3" "选取未加密的蓝光目录或 M2TS 视频文件";
"r_dvd" "DVD 转视频" "mp4" "disc" "选取未加密的 DVD 目录或 VOB 文件，输出 MP4";
"r_cd" "CD 抓轨" "wav" "disc-album" "选择音乐 CD 所在驱动器，提取指定轨道为 WAV";
"r_disciso" "光盘转 ISO" "iso" "hard-drive-download" "只读提取数据光盘为 ISO，选择光驱根目录";
"r_disccso" "光盘转 CSO" "cso" "disc-3" "只读提取数据光盘为压缩镜像，选择光驱根目录";
"r_cso" "ISO 转 CSO" "cso" "minimize" "压缩 ISO 镜像";
"r_iso" "CSO 转 ISO" "iso" "maximize" "还原压缩镜像";
}
Tool {
"t_info" "媒体信息" "txt" "info" "检测媒体流、编码、分辨率、时长并输出报告";
"t_rename" "批量重命名" "" "text-cursor-input" "按模板生成重命名副本，保留源文件";
"t_gpu" "硬件检测" "txt" "cpu" "试编码检测 NVIDIA、Intel、AMD 硬件编码器，生成报告";
"t_hash" "文件校验" "txt" "fingerprint" "计算所选文件的校验值并生成报告";
"t_devices" "录制设备" "txt" "mic" "列出 DirectShow 音频、视频输入设备名称";
}}
pub fn find(id:&str)->Option<&'static Preset>{PRESETS.iter().find(|p|p.id==id)}
