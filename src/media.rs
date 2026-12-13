//! FFmpeg command construction only. The worker owns process control and the scratch directory.
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

type Args = Vec<String>;
type Res<T> = Result<T, String>;

fn add(a: &mut Args, items: &[&str]) {
    a.extend(items.iter().map(|s| s.to_string()));
}

fn opt(a: &mut Args, key: &str, value: impl ToString) {
    a.push(key.into());
    a.push(value.to_string());
}

fn input(a: &mut Args, path: &str) {
    // As in the queue's duration probe, local media cannot fetch network playlists.
    add(
        a,
        &["-protocol_whitelist", "file,pipe,crypto,data", "-i", path],
    );
}

fn path_str(path: &Path) -> Res<&str> {
    path.to_str()
        .filter(|p| !p.is_empty() && !p.contains('\0'))
        .ok_or_else(|| format!("路径为空或无法表示为 UTF-8：{}", path.display()))
}

// Never splice unparsed UI strings into a filter expression.
struct Settings<'a>(&'a Value);
impl Settings<'_> {
    fn get(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or("").trim()
    }
    fn on(&self, key: &str) -> bool {
        self.get(key) == "1"
    }

    fn number(&self, key: &str, default: f64, min: f64, max: f64) -> Res<f64> {
        let raw = self.get(key);
        if raw.is_empty() {
            return Ok(default);
        }
        raw.parse::<f64>()
            .ok()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{key} 应为 {min} 到 {max} 之间的数值"))
    }
    fn integer(&self, key: &str, default: u32, min: u32, max: u32) -> Res<u32> {
        let raw = self.get(key);
        if raw.is_empty() {
            return Ok(default);
        }
        raw.parse::<u32>()
            .ok()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| format!("{key} 应为 {min} 到 {max} 之间的整数"))
    }
    fn speed(&self) -> Res<f64> {
        self.number("speed", 1., 0.01, 100.)
    }
    fn track(&self) -> Res<u32> {
        self.integer("audio_track", 0, 0, 65535)
    }
    fn interval(&self, default: f64) -> Res<f64> {
        self.number("interval", default, 0.001, 864000.)
    }
}

fn seconds(s: &str) -> Res<f64> {
    let invalid = || format!("时间格式无效：{s}，请用秒数、分:秒或时:分:秒");
    let fields: Vec<_> = s.split(':').collect();
    let whole = |v: &str| v.parse::<u32>().map(f64::from).map_err(|_| invalid());
    let rest = fields
        .last()
        .unwrap()
        .parse::<f64>()
        .map_err(|_| invalid())?;
    if !rest.is_finite() || rest < 0. || (fields.len() > 1 && rest >= 60.) {
        return Err(invalid());
    }
    let secs = match fields.as_slice() {
        [_] => rest,
        [m, _] => whole(m)? * 60. + rest,
        [h, m, _] if whole(m)? < 60. => whole(h)? * 3600. + whole(m)? * 60. + rest,
        _ => return Err(invalid()),
    };
    if secs > 1e10 {
        return Err(invalid());
    }
    Ok((secs * 1e6).round() / 1e6)
}

#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: Option<f64>,
}
impl Span {
    fn new(c: &Settings) -> Res<Self> {
        let start = if c.get("start").is_empty() {
            0.
        } else {
            seconds(c.get("start"))?
        };
        let end = if c.get("end").is_empty() {
            None
        } else {
            Some(seconds(c.get("end"))?)
        };
        if end.is_some_and(|v| v <= start) {
            return Err("结束时间必须晚于开始时间".into());
        }
        Ok(Self { start, end })
    }
    // Limit the input, before speed changes or a buffering reverse/palette filter.
    fn seek(self, a: &mut Args) {
        if self.start > 0. {
            opt(a, "-ss", self.start);
        }
        if let Some(end) = self.end {
            opt(a, "-t", format!("{:.6}", end - self.start));
        }
    }
}

fn concat_file(inputs: &[PathBuf], scratch: &Path) -> Res<()> {
    let mut list = String::from("ffconcat version 1.0\n");
    for input in inputs {
        let s = path_str(input)?;
        if s.contains(['\r', '\n']) {
            return Err("合并文件名不能包含换行符".into());
        }
        #[cfg(windows)]
        let s = s.replace('\\', "/");
        list.push_str(&format!("file '{}'\n", s.replace('\'', "'\\''")));
    }
    fs::write(scratch.join("join.ffconcat"), list).map_err(|e| format!("写入合并清单失败：{e}"))
}

/// All filenames are individual argv entries. Run with `scratch` as the working directory.
pub fn args(
    id: &str,
    inputs: &[PathBuf],
    out: &Path,
    cfg: &Value,
    scratch: &Path,
) -> Result<Vec<String>, String> {
    let c = Settings(cfg);
    let span = Span::new(&c)?;
    match id {
        "t_join" | "t_ajoin" | "t_mix" => {
            if inputs.len() < 2 {
                return Err("合并或混合至少需要两个输入文件".into());
            }
        }
        "t_music" | "t_mux" => {
            if inputs.len() != 2 {
                return Err("请按顺序选择一个视频和一个音频文件".into());
            }
        }
        _ if inputs.len() != 1 => return Err("此任务需要一个输入文件".into()),
        _ => {}
    }
    let mut a = Vec::new();
    add(
        &mut a,
        &[
            "-nostdin",
            "-hide_banner",
            "-y",
            "-abort_on",
            "empty_output",
        ],
    );
    match id {
        "t_join" => {
            concat_file(inputs, scratch)?;
            add(&mut a, &["-f", "concat", "-safe", "0"]);
            span.seek(&mut a);
            input(&mut a, "join.ffconcat");
        }
        "t_ajoin" | "t_mix" => {
            for path in inputs {
                input(&mut a, path_str(path)?);
            }
        }
        _ => {
            span.seek(&mut a);
            input(&mut a, path_str(&inputs[0])?);
            if id == "t_mux" {
                span.seek(&mut a);
                input(&mut a, path_str(&inputs[1])?);
            } else if id == "t_music" {
                input(&mut a, path_str(&inputs[1])?);
            }
        }
    }

    let mux = match id {
        "t_join" | "v_copy" | "t_trim" | "t_silent" | "t_video" => {
            opt(&mut a, "-map", "0:V:0");
            if matches!(id, "t_silent" | "t_video") || c.on("mute") {
                a.push("-an".into());
            } else if c.get("audio_track").is_empty() {
                opt(&mut a, "-map", "0:a?");
            } else {
                map_audio(&mut a, &c, 0, true)?;
            }
            opt(&mut a, "-c", "copy");
            if id == "t_video" {
                "matroska"
            } else {
                "mp4"
            }
        }
        "t_audio" => {
            map_audio(&mut a, &c, 0, false)?;
            add(&mut a, &["-vn", "-c:a", "copy"]);
            "matroska"
        }
        "t_sub" => {
            add(&mut a, &["-map", "0:s:0", "-c:s", "srt"]);
            "srt"
        }
        "t_mux" => {
            add(&mut a, &["-map", "0:V:0", "-c:v", "copy"]);
            map_audio(&mut a, &c, 1, false)?;
            let filters = audio_filters(&c, false)?;
            if filters.is_empty()
                && ["abitrate", "rate", "channels"]
                    .iter()
                    .all(|k| c.get(k).is_empty())
            {
                opt(&mut a, "-c:a", "copy");
            } else {
                if !filters.is_empty() {
                    opt(&mut a, "-af", filters.join(","));
                }
                encode_audio(&mut a, &c, "aac", "192k")?;
            }
            "matroska"
        }
        "t_noise" | "t_level" | "t_pause" | "t_mp3" | "t_ajoin" | "t_mix" | "t_asplit" => audio(&mut a, &c, id, inputs.len(), span)?,
        _ if id.starts_with("a_") => audio(&mut a, &c, id, inputs.len(), span)?,
        _ => {
            let image = id.starts_with("i_") || id == "t_frames";
            video_filters(&mut a, &c, id, image, inputs.len(), scratch, span)?;
            if image {
                image_output(&mut a, &c, id)?
            } else {
                video_output(&mut a, &c, id, span)?
            }
        }
    };
    for key in ["title", "artist"] {
        let value = c.get(key);
        if value.contains('\0') {
            return Err(format!("{key} 不能包含空字符"));
        }
        if !value.is_empty() {
            opt(&mut a, "-metadata", format!("{key}={value}"));
        }
    }
    if matches!(mux, "mp4" | "mov" | "ipod" | "3gp") {
        opt(&mut a, "-movflags", "+faststart");
    }
    // The queue may supply extensionless temporary files. Never infer the encoder/muxer from them.
    opt(&mut a, "-f", mux);
    let pattern = match id {
        "t_frames" => "frame_%06d.jpg",
        "t_split" => "part_%04d.mp4",
        "t_asplit" => "part_%04d.mp3",
        _ => "",
    };
    if pattern.is_empty() {
        a.push(path_str(out)?.into());
    } else {
        let dir = path_str(out)?.replace('%', "%%");
        a.push(path_str(&Path::new(&dir).join(pattern))?.into());
    }
    Ok(a)
}

fn segment(a: &mut Args, mux: &str, interval: f64) {
    add(
        a,
        &[
            "-segment_format",
            mux,
            "-segment_start_number",
            "1",
            "-reset_timestamps",
            "1",
        ],
    );
    opt(a, "-segment_time", interval);
}

fn map_audio(a: &mut Args, c: &Settings, input: usize, optional: bool) -> Res<()> {
    let track = c.track()?;
    let suffix = if optional && track == 0 { "?" } else { "" };
    opt(a, "-map", format!("{input}:a:{track}{suffix}"));
    Ok(())
}

fn audio_filters(c: &Settings, audio_only: bool) -> Res<Vec<String>> {
    let mut f = Vec::new();
    if audio_only && c.on("denoise") {
        f.push("afftdn=nr=12".into());
    }
    if c.on("reverse") {
        add(&mut f, &["areverse", "asetpts=PTS-STARTPTS"]);
    }
    // Keep each atempo stage in [0.5, 2] to avoid skipped samples at high speeds.
    let mut speed = c.speed()?;
    while speed < 0.5 {
        f.push("atempo=0.5".into());
        speed *= 2.;
    }
    while speed > 2. {
        f.push("atempo=2".into());
        speed /= 2.;
    }
    if speed != 1. {
        f.push(format!("atempo={speed}"));
    }
    if c.on("normalize") {
        f.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
    }
    let volume = c.number("volume", 100., 0., 10000.)?;
    if volume != 100. {
        f.push(format!("volume={}", volume / 100.));
    }
    let delay = c.number("delay", 0., -86400000., 86400000.)?;
    if delay < 0. {
        f.push(format!("atrim=start={}", -delay / 1000.));
        f.push("asetpts=PTS-STARTPTS".into());
    } else if delay > 0. {
        f.push(format!("adelay={delay}:all=1"));
    }
    let fade_in = c.number("fade_in", 0., 0., 86400.)?;
    let fade_out = c.number("fade_out", 0., 0., 86400.)?;
    if fade_in > 0. {
        f.push(format!("afade=t=in:d={fade_in}"));
    }
    if fade_out > 0. {
        // Neither probing nor estimating the end from a possibly overlong trim is reliable.
        // Reversing audio (only on request) anchors the fade at the actual last sample.
        add(
            &mut f,
            &["areverse", &format!("afade=t=in:d={fade_out}"), "areverse"],
        );
    }
    Ok(f)
}

fn encode_audio(a: &mut Args, c: &Settings, codec: &str, default_br: &str) -> Res<()> {
    opt(a, "-c:a", codec);
    let mut channels = c.integer("channels", 0, 1, 64)?;
    let mut rate = c.integer(
        "rate",
        if c.on("normalize") { 48000 } else { 0 },
        1000,
        768000,
    )?;
    match codec {
        "libopencore_amrnb" => {
            channels = 1;
            rate = 8000;
        }
        "libopus" if ![8000, 12000, 16000, 24000, 48000].contains(&rate) => rate = 48000,
        "dca" => {
            add(a, &["-strict:a", "-2"]);
            if rate == 0 {
                rate = 48000;
            }
        }
        "ac3" | "eac3" if ![32000, 44100, 48000].contains(&rate) => rate = 48000,
        "mp2" if rate == 0 => rate = 48000,
        "flac" => opt(a, "-compression_level", 8),
        _ => {}
    }
    if matches!(codec, "libmp3lame" | "mp2" | "wmav2") && channels > 2 {
        return Err(format!("{codec} 只支持单声道或双声道"));
    }
    if channels != 0 {
        opt(a, "-ac", channels);
    }
    if rate != 0 {
        opt(a, "-ar", rate);
    }
    if !default_br.is_empty() {
        if codec == "libopencore_amrnb" {
            let kbps = c.number("abitrate", 12.2, 0.1, 10000.)?;
            opt(a, "-b:a", format!("{}k", kbps.clamp(4.75, 12.2)));
        } else if !c.get("abitrate").is_empty() {
            let kbps = c.number("abitrate", 0., 1., 10000.)?;
            opt(a, "-b:a", format!("{kbps}k"));
        } else if codec == "libvorbis" {
            opt(a, "-q:a", 5);
        } else {
            opt(a, "-b:a", default_br);
        }
    }
    Ok(())
}

fn audio(a: &mut Args, c: &Settings, id: &str, n: usize, span: Span) -> Res<&'static str> {
    let (codec, br, mux) = match id {
        "a_mp3" | "t_noise" | "t_level" | "t_pause" | "t_mp3" | "t_ajoin" | "t_mix" | "t_asplit" => ("libmp3lame", "192k", "mp3"),
        "a_wav" => ("pcm_s16le", "", "wav"),
        "a_flac" => ("flac", "", "flac"),
        "a_m4a" => ("aac", "192k", "ipod"),
        "a_ogg" => ("libvorbis", "160k", "ogg"),
        "a_wma" => ("wmav2", "160k", "asf"),
        "a_aac" => ("aac", "192k", "adts"),
        "a_ac3" => ("ac3", "384k", "ac3"),
        "a_dts" => ("dca", "768k", "dts"),
        "a_opus" => ("libopus", "128k", "opus"),
        "a_amr" => ("libopencore_amrnb", "12.2k", "amr"),
        "a_mp2" => ("mp2", "192k", "mp2"),
        "a_aiff" => ("pcm_s16be", "", "aiff"),
        "a_alac" => ("alac", "", "ipod"),
        "a_wv" => ("wavpack", "", "wv"),
        "a_tta" => ("tta", "", "tta"),
        "a_au" => ("pcm_s16be", "", "au"),
        "a_caf" => ("pcm_s16le", "", "caf"),
        "a_eac3" => ("eac3", "192k", "eac3"),
        "a_m4r" => ("aac", "128k", "ipod"),
        _ => return Err(format!("未知音频任务：{id}")),
    };
    a.push("-vn".into());
    let mut filters = audio_filters(c, true)?;
    match id {
        "t_noise" if !c.on("denoise") => filters.insert(0,"afftdn=nr=12".into()),
        "t_level" if !c.on("normalize") => {
            filters.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
            if c.get("rate").is_empty() { opt(a,"-ar",48000); }
        }
        _ => {}
    }
    if id=="t_pause" || c.on("short_pauses") {
        filters.insert(0,"silenceremove=stop_periods=-1:stop_duration=1:stop_threshold=-48dB:stop_silence=0.25,asetpts=N/SR/TB".into());
    }
    if matches!(id, "t_ajoin" | "t_mix") {
        // Bring heterogeneous inputs to a common clock and layout before joining or mixing.
        let track = c.track()?;
        let rate = c.integer("rate", 44100, 8000, 48000)?;
        let layout = if c.integer("channels", 2, 1, 2)? == 1 {
            "mono"
        } else {
            "stereo"
        };
        let mut graph = String::new();
        for i in 0..n {
            graph.push_str(&format!("[{i}:a:{track}]aformat=sample_rates={rate}:channel_layouts={layout},asetpts=PTS-STARTPTS[in{i}];"));
        }
        for i in 0..n {
            graph.push_str(&format!("[in{i}]"));
        }
        if id == "t_ajoin" {
            graph.push_str(&format!("concat=n={n}:v=0:a=1"));
        } else {
            graph.push_str(&format!(
                "amix=inputs={n}:duration=longest:dropout_transition=0:normalize=1"
            ));
        }
        if span.start > 0. || span.end.is_some() {
            graph.push_str(&format!(",atrim=start={}", span.start));
            if let Some(end) = span.end {
                graph.push_str(&format!(":end={end}"));
            }
            graph.push_str(",asetpts=PTS-STARTPTS");
        }
        for f in filters {
            graph.push(',');
            graph.push_str(&f);
        }
        graph.push_str("[audio]");
        add(a, &["-filter_complex", &graph, "-map", "[audio]"]);
    } else {
        map_audio(a, c, 0, false)?;
        if !filters.is_empty() {
            opt(a, "-af", filters.join(","));
        }
    }
    encode_audio(a, c, codec, br)?;
    if id == "t_asplit" {
        // No MP3 frame may depend on data held in the previous file's bit reservoir.
        opt(a, "-reservoir", 0);
        // Encoder padding can otherwise become a separate one-frame MP3 at an exact
        // split boundary. Keep the last packet with its predecessor, without dropping data.
        opt(
            a,
            "-bsf:a",
            "setts=ts='if(eq(NEXT_PTS,NOPTS)*gt(N,0),PREV_OUTPTS+1,TS)'",
        );
        segment(a, "mp3", c.interval(60.)?);
        return Ok("segment");
    }
    Ok(mux)
}

fn music(a: &mut Args, c: &Settings, span: Span) -> Res<()> {
    // N-110064 can hang on shutdown with -stream_loop -1 and a short MP3.
    // Loop decoded samples in the graph so the demuxer always reaches EOF.
    let mut backing = String::from("aloop=loop=-1:size=2147483647,asetpts=N/SR/TB");
    let fade = c.number("fade_out", 0., 0., 86400.)? > 0.;
    let mut filters = audio_filters(c, false)?;
    if let Some(end) = span.end {
        backing.push_str(&format!(",atrim=duration={:.6}", end - span.start));
    }
    let mute = c.on("mute");
    // Tail fades and reversal need EOF. The original track supplies this when no
    // trim end is known, while ordinary mixes follow the whole video via -shortest.
    let use_original_end = span.end.is_none() && (c.on("reverse") || fade);
    if mute {
        if span.end.is_none() && fade {
            return Err("仅保留背景音乐并设置淡出时，请填写视频结束时间".into());
        }
        if span.end.is_none() {
            // Without an end, the video sets the output duration. Never reverse a loop.
            filters.retain(|s| !s.starts_with("atempo=") && s != "areverse");
        }
        filters.insert(0, backing);
        map_audio(a, c, 1, false)?;
        opt(a, "-af", filters.join(","));
    } else {
        let track = c.track()?;
        let duration = if use_original_end { "first" } else { "longest" };
        let mut graph = format!("[0:a:{track}]asetpts=PTS-STARTPTS[main];[1:a:0]{backing}[bg];\
            [main][bg]amix=inputs=2:duration={duration}:weights='1 0.25':normalize=0,alimiter=limit=0.97:level=0:latency=1");
        for filter in filters {
            graph.push(',');
            graph.push_str(&filter);
        }
        graph.push_str("[music]");
        add(a, &["-filter_complex", &graph, "-map", "[music]"]);
    }
    if mute || !use_original_end {
        a.push("-shortest".into());
    }
    encode_audio(a, c, "aac", "192k")
}
fn rectangle(f: &mut Args, c: &Settings, id: &str) -> Res<()> {
    let raw = c.get("rect");
    if raw.is_empty() && id == "t_crop" {
        f.push("crop='min(iw,ih)':'min(iw,ih)'".into());
        return Ok(());
    }
    let raw = if raw.is_empty() { "10,10,100,40" } else { raw };
    let values: Vec<_> = raw.split(',').map(|s| s.trim().parse::<u32>()).collect();
    let [Ok(x), Ok(y), Ok(w), Ok(h)] = values.as_slice() else {
        return Err("区域格式应为 x,y,宽,高（四个非负整数）".into());
    };
    if *w < 2 || *h < 2 || [x, y, w, h].iter().any(|&&v| v > 65535) {
        return Err("区域宽高至少为 2，各项不能超过 65535".into());
    }
    if id == "t_crop" {
        f.push(format!("crop=w={w}:h={h}:x={x}:y={y}:exact=1"));
    } else {
        // delogo needs one neighbouring pixel on every side, even for a corner logo.
        add(
            f,
            &[
                "pad=iw+4:ih+4:2:2",
                "fillborders=left=2:right=2:top=2:bottom=2:mode=smear",
                &format!("delogo=x={}:y={}:w={w}:h={h}", x + 2, y + 2),
                "crop=iw-4:ih-4:2:2",
            ],
        );
    }
    Ok(())
}

fn scale(f: &mut Args, c: &Settings, id: &str, image: bool) -> Res<()> {
    let max = if id == "i_ico" { 256 } else { 16384 };
    let mut w = c.integer("width", 0, 1, max)?;
    let mut h = c.integer("height", 0, 1, max)?;
    if id == "i_ico" {
        if w == 0 && h == 0 {
            w = 256;
            h = 256;
        }
        if w == 0 {
            w = h;
        }
        if h == 0 {
            h = w;
        }
        f.push(format!("scale={w}:{h}:flags=lanczos:force_original_aspect_ratio=decrease,format=rgba,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,setsar=1"));
        return Ok(());
    }
    let even = !image && id != "v_gif";
    if w == 0 && h == 0 {
        match id {
            "v_mobile" => f.push("scale='min(1280,iw)':'min(720,ih)':flags=lanczos:force_original_aspect_ratio=decrease:force_divisible_by=2".into()),
            "v_3gp" => f.push("scale='min(352,iw)':'min(288,ih)':flags=lanczos:force_original_aspect_ratio=decrease:force_divisible_by=2".into()),
            "v_gif" => f.push("scale='min(480,iw)':-1:flags=lanczos".into()),
            _ if even => f.push("scale=ceil(iw/2)*2:ceil(ih/2)*2:flags=lanczos".into()),
            _ => {}
        }
    } else {
        let size = |n: u32| -> i32 {
            if even {
                if n == 0 {
                    -2
                } else {
                    (n + n % 2) as i32
                }
            } else if n == 0 {
                -1
            } else {
                n as i32
            }
        };
        f.push(format!("scale={}:{}:flags=lanczos", size(w), size(h)));
        if w != 0 && h != 0 {
            f.push("setsar=1".into());
        }
    }
    Ok(())
}

fn subtitles(f: &mut Args, source: &str, scratch: &Path, start: f64) -> Res<()> {
    let path = Path::new(source);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !path.is_absolute()
        || !path.is_file()
        || !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub")
    {
        return Err("字幕应为本地 SRT、ASS、SSA、VTT 或 SUB 文件的绝对路径".into());
    }
    // ASCII relative name avoids both layers of filtergraph quoting (drive letter, ', [, ...).
    let name = format!("captions.{ext}");
    fs::copy(path, scratch.join(&name)).map_err(|e| format!("复制字幕失败：{e}"))?;
    if start > 0. {
        f.push(format!("setpts=PTS+{start}/TB"));
    }
    f.push(format!("subtitles=filename={name}"));
    if start > 0. {
        f.push(format!("setpts=PTS-{start}/TB"));
    }
    Ok(())
}

fn video_filters(
    a: &mut Args,
    c: &Settings,
    id: &str,
    image: bool,
    n: usize,
    scratch: &Path,
    span: Span,
) -> Res<()> {
    let mut f = Vec::new();
    if image && id != "t_frames" {
        f.push("trim=end_frame=1".into());
    }
    if c.on("deinterlace") {
        f.push("yadif=mode=send_frame:parity=auto:deint=all".into());
    }
    if matches!(id, "t_crop" | "t_delogo") {
        rectangle(&mut f, c, id)?;
    }
    if c.on("deshake") {
        f.push("deshake".into());
    }
    if c.on("denoise") {
        f.push("hqdn3d=3:2.25:4.5:3.375".into());
    }
    match c.get("rotate") {
        "" | "0" => {}
        "90" => f.push("transpose=clock".into()),
        "180" => add(&mut f, &["hflip", "vflip"]),
        "270" => f.push("transpose=cclock".into()),
        _ => return Err("旋转角度应为 90、180 或 270".into()),
    }
    for key in ["hflip", "vflip"] {
        if c.on(key) {
            f.push(key.into());
        }
    }
    scale(&mut f, c, id, image)?;
    if c.on("sharpen") {
        f.push("unsharp=5:5:0.8:5:5:0".into());
    }
    if c.on("grayscale") {
        f.push("hue=s=0".into());
    }
    if !c.get("subtitle").is_empty() {
        subtitles(&mut f, c.get("subtitle"), scratch, span.start)?;
    }
    if !image || id == "t_frames" {
        if c.on("reverse") {
            add(&mut f, &["reverse", "setpts=PTS-STARTPTS"]);
        }
        let speed = c.speed()?;
        if speed != 1. {
            f.push(format!("setpts=(PTS-STARTPTS)/{speed}"));
        }
        if id == "t_frames" {
            f.push(format!("fps=1/{}:start_time=0:round=up", c.interval(1.)?));
        } else {
            let default = match id {
                "v_gif" => 12.,
                "v_3gp" => 15.,
                _ => 0.,
            };
            let fps = if let Some((num, den)) = c.get("fps").split_once('/') {
                let invalid = || "帧率应为正数或有效分数".to_string();
                let num = num.parse::<u32>().map_err(|_| invalid())?;
                let den = den.parse::<u32>().map_err(|_| invalid())?;
                let value = f64::from(num) / f64::from(den);
                if !(0.001..=1000.).contains(&value) {
                    return Err(invalid());
                }
                value
            } else {
                c.number("fps", default, 0.001, 1000.)?
            };
            if fps != 0. {
                f.push(format!("fps={fps}"));
            }
        }
    }
    let source = if image && id != "t_frames" {
        "0:v:0"
    } else {
        "0:V:0"
    };
    let logo = c.get("watermark");
    let mut graph = f.join(",");
    if !logo.is_empty() {
        let path = Path::new(logo);
        if !path.is_absolute() || !path.is_file() {
            return Err("水印应为本地图片文件的绝对路径".into());
        }
        let xy = match c.get("position") {
            "tl" => "10:10",
            "tr" => "W-w-10:10",
            "bl" => "10:H-h-10",
            "br" | "" => "W-w-10:H-h-10",
            "center" => "(W-w)/2:(H-h)/2",
            _ => return Err("水印位置应为 tl、tr、bl、br 或 center".into()),
        };
        input(a, logo);
        graph = format!("[{source}]{graph}[base];[{n}:v:0]format=rgba,setpts=PTS-STARTPTS[logo];[base][logo]overlay={xy}:format=auto:eof_action=repeat");
    }
    if matches!(id, "v_gif" | "i_gif") {
        graph.push_str(",split[colors][pixels];[colors]palettegen=stats_mode=diff[pal];[pixels][pal]paletteuse=dither=sierra2_4a:diff_mode=rectangle");
    }
    if logo.is_empty() {
        opt(a, "-map", source);
        if !graph.is_empty() {
            opt(a, "-vf", graph);
        }
    } else {
        graph.push_str("[video]");
        add(a, &["-filter_complex", &graph, "-map", "[video]"]);
    }
    Ok(())
}

fn image_output(a: &mut Args, c: &Settings, id: &str) -> Res<&'static str> {
    a.push("-an".into());
    if id != "t_frames" {
        opt(a, "-frames:v", 1);
    }
    let quality = c.integer("quality", if id == "i_webp" { 85 } else { 92 }, 1, 100)?;
    let codec = match id {
        "t_frames" | "i_jpg" => {
            let q = 2 + ((100 - quality).pow(2) * 29 + 4900) / 9801;
            opt(a, "-q:v", q);
            opt(a, "-pix_fmt", "yuvj444p");
            "mjpeg"
        }
        "i_png" => {
            opt(a, "-compression_level", 7);
            "png"
        }
        "i_webp" => {
            add(a, &["-c:v", "libwebp", "-compression_level", "5"]);
            opt(a, "-quality", quality);
            if quality == 100 {
                add(a, &["-lossless", "1", "-pix_fmt", "bgra"]);
            }
            return Ok("webp");
        }
        "i_bmp" => "bmp",
        "i_tiff" => {
            opt(a, "-compression_algo", "deflate");
            "tiff"
        }
        "i_tga" => "targa",
        "i_ico" => {
            add(a, &["-c:v", "png", "-pix_fmt", "rgba"]);
            return Ok("ico");
        }
        "i_gif" => {
            add(a, &["-c:v", "gif", "-loop", "-1"]);
            return Ok("gif");
        }
        _ => return Err(format!("未知图片任务：{id}")),
    };
    opt(a, "-c:v", codec);
    if id == "t_frames" {
        opt(a, "-start_number", 1);
    } else {
        opt(a, "-update", 1);
    }
    Ok("image2")
}

fn encode_video(a: &mut Args, c: &Settings, family: &str) -> Res<()> {
    let gpu = c.get("gpu");
    let br = c.number("vbitrate", 0., 1., 1000000.)?;
    let quality = match family {
        "hevc" => 25,
        "av1" | "vp9" => 30,
        _ => 21,
    };
    let max_q = if matches!(family, "av1" | "vp9") && gpu.is_empty() {
        63
    } else {
        51
    };
    let crf = if br == 0. {
        c.integer("crf", quality, 0, max_q)?
    } else {
        quality
    };
    let codec = match (family, gpu) {
        ("h264", "") => "libx264",
        ("hevc", "") => "libx265",
        ("av1", "") => "libaom-av1",
        ("vp9", "") => "libvpx-vp9",
        ("h264", "nvenc") => "h264_nvenc",
        ("hevc", "nvenc") => "hevc_nvenc",
        ("av1", "nvenc") => "av1_nvenc",
        ("h264", "qsv") => "h264_qsv",
        ("hevc", "qsv") => "hevc_qsv",
        ("vp9", "qsv") => "vp9_qsv",
        ("h264", "amf") => "h264_amf",
        ("hevc", "amf") => "hevc_amf",
        ("av1", "amf") => "av1_amf",
        ("h264" | "hevc" | "vp9" | "av1", _) => {
            return Err(format!("当前 FFmpeg 不支持 {family} 使用 {gpu} 编码"))
        }
        _ => family,
    };
    // Bundled N-110064 fails to decode its own inter-frame Theora (unpack_block_qpis).
    if codec == "libtheora" {
        opt(a, "-g", 1);
    }
    opt(a, "-c:v", codec);
    opt(
        a,
        "-pix_fmt",
        if codec.ends_with("_qsv") {
            "nv12"
        } else {
            "yuv420p"
        },
    );
    if family == "hevc" {
        opt(a, "-tag:v", "hvc1");
    }
    if br > 0. {
        opt(a, "-b:v", format!("{br}k"));
    }
    match codec {
        "libx264" | "libx265" => {
            opt(a, "-preset", match c.get("effort") {""|"veryfast"=>"veryfast", "fast"=>"fast", "medium"=>"medium", "slow"=>"slow", _=>return Err("未知的编码速度".into())});
            if br == 0. {
                opt(a, "-crf", crf);
            }
        }
        "libaom-av1" | "libvpx-vp9" => {
            opt(a, "-row-mt", 1);
            opt(a, "-cpu-used", if family == "av1" { 6 } else { 3 });
            if br == 0. {
                opt(a, "-crf", crf);
                opt(a, "-b:v", 0);
            }
        }
        _ if codec.ends_with("_nvenc") => {
            opt(a, "-preset", "p5");
            if br == 0. {
                if crf == 0 {
                    add(a, &["-rc", "constqp", "-qp", "0"]);
                } else {
                    add(a, &["-rc", "vbr", "-b:v", "0"]);
                    opt(a, "-cq", crf);
                }
            }
        }
        _ if codec.ends_with("_qsv") => {
            opt(a, "-preset", "medium");
            if br == 0. {
                opt(a, "-global_quality:v", crf.max(1));
            }
        }
        _ if codec.ends_with("_amf") => {
            opt(a, "-quality", "quality");
            if br == 0. {
                opt(a, "-rc", "cqp");
                let qp = if family == "av1" { crf * 4 } else { crf };
                opt(a, "-qp_i", qp);
                opt(a, "-qp_p", qp);
                if family == "h264" {
                    opt(a, "-qp_b", qp);
                }
            }
        }
        _ if br == 0. => opt(a, "-q:v", if family == "libtheora" { 7 } else { 3 }),
        _ => {}
    }
    Ok(())
}

fn video_output(a: &mut Args, c: &Settings, id: &str, span: Span) -> Res<&'static str> {
    let (video, sound, br, mux) = match id {
        "v_mp4" | "v_m4v" | "t_crop" | "t_delogo" | "t_music" => ("h264", "aac", "160k", "mp4"),
        "v_mobile" => ("h264", "aac", "128k", "mp4"),
        "v_mp4h" => ("hevc", "aac", "160k", "mp4"),
        "v_mkv" => ("h264", "aac", "192k", "matroska"),
        "v_webm" => ("vp9", "libopus", "128k", "webm"),
        "v_avi" => ("mpeg4", "libmp3lame", "192k", "avi"),
        "v_mov" => ("h264", "aac", "192k", "mov"),
        "v_flv" => ("h264", "aac", "128k", "flv"),
        "v_wmv" => ("wmv2", "wmav2", "160k", "asf"),
        "v_mpg" => ("mpeg2video", "mp2", "192k", "mpeg"),
        "v_3gp" => ("h264", "aac", "64k", "3gp"),
        "v_ts" => ("h264", "aac", "160k", "mpegts"),
        "v_av1" => ("av1", "aac", "160k", "mp4"),
        "v_vob" => ("mpeg2video", "ac3", "384k", "vob"),
        "v_ogv" => ("libtheora", "libvorbis", "160k", "ogg"),
        "v_gif" => {
            add(a, &["-an", "-c:v", "gif", "-loop", "0"]);
            return Ok("gif");
        }
        "t_split" => ("h264", "aac", "160k", "segment"),
        _ => return Err(format!("未知媒体任务：{id}")),
    };
    encode_video(a, c, video)?;
    if id == "t_split" {
        // Stream copy alone can silently turn a short, long-GOP clip into a single segment.
        let interval = c.interval(60.)?;
        opt(
            a,
            "-force_key_frames",
            format!("expr:gte(t,n_forced*{interval})"),
        );
        segment(a, "mp4", interval);
        opt(a, "-segment_format_options", "movflags=+faststart");
    }
    if id == "t_music" {
        music(a, c, span)?;
    } else if c.on("mute") {
        a.push("-an".into());
    } else {
        map_audio(a, c, 0, true)?;
        let f = audio_filters(c, false)?;
        if !f.is_empty() {
            opt(a, "-af", f.join(","));
        }
        encode_audio(a, c, sound, br)?;
    }
    Ok(mux)
}
