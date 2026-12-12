"""格式工具箱的独立工具。路径和任务目录由父进程分配。"""

import hashlib
import ipaddress
import re
import shutil
import subprocess
import tempfile
import time
import zlib
from pathlib import Path
from urllib.parse import urlsplit


_HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)
_PAD = "pad=ceil(iw/2)*2:ceil(ih/2)*2"


def _decode(data: bytes) -> str:
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return data.decode("gb18030", errors="replace")


def _ffmpeg(exe, *args, timeout=30):
    result = subprocess.run(
        [exe, "-hide_banner", "-nostdin", *args], stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=_HIDDEN,
        timeout=timeout,
    )
    return result.returncode, _decode(result.stdout).strip()


def _tail(log):
    return "\n".join(line for line in log.splitlines() if line.strip())[-800:] or "FFmpeg 未返回详细信息"


def _hash_files(inputs):
    sizes = [path.stat().st_size for path in inputs]
    total = sum(sizes)
    done = last = 0
    reports = []
    for path, size in zip(inputs, sizes):
        hashes = [hashlib.new(name) for name in ("md5", "sha1", "sha256", "sha512")]
        crc = 0
        with path.open("rb") as src:
            while chunk := src.read(1024 * 1024):
                for digest in hashes:
                    digest.update(chunk)
                crc = zlib.crc32(chunk, crc)
                done += len(chunk)
                percent = min(99, done * 100 // max(total, 1))
                if percent > last:
                    print(f"percent={percent}", flush=True)
                    last = percent
        lines = [f"文件：{path}", f"大小：{size} 字节", f"CRC32: {crc:08x}"]
        lines.extend(f"{h.name.upper()}: {h.hexdigest()}" for h in hashes)
        reports.append("\n".join(lines))
    return "\n\n".join(reports)


def _media_info(exe, path):
    # 发行包没有 ffprobe。只给 -i 时 FFmpeg 会在打印探测结果后以非零状态退出。
    _, log = _ffmpeg(exe, "-protocol_whitelist", "file,pipe", "-i", str(path))
    container = re.search(r"^Input #0, (.+?), from ", log, re.M)
    streams = re.findall(r"^\s*Stream #0:(\d+)[^:\r\n]*: (\w+): (.+)$", log, re.M)
    if not container or not streams:
        raise ValueError(f"无法识别媒体文件 {path.name}：{_tail(log)}")
    lines = [f"文件：{path}", f"大小：{path.stat().st_size} 字节", f"封装格式：{container[1]}"]
    duration = re.search(r"Duration: ([^,\s]+),.*?bitrate: ([^\r\n]+)", log)
    if duration:
        lines.extend([f"时长：{duration[1]}", f"总码率：{duration[2]}"])
    names = {"Video": "视频", "Audio": "音频", "Subtitle": "字幕", "Data": "数据", "Attachment": "附件"}
    fields = (("分辨率", r"\b[1-9]\d*x\d+\b"), ("帧率", r"[\d.]+ fps\b"),
              ("采样率", r"\d+ Hz\b"), ("码率", r"\d+ kb/s\b"))
    for index, kind, details in streams:
        details = details.strip()
        lines.append(f"\n{names.get(kind, kind)}流 #{index}  编码：{details.split()[0].rstrip(',')}")
        for label, pattern in fields:
            match = re.search(pattern, details)
            if match:
                lines.append(f"  {label}：{match[0]}")
        channels = re.search(r"Hz, ([^,]+)", details)
        if channels:
            lines.append(f"  声道：{channels[1]}")
        lines.append(f"  完整参数：{details}")
    return "\n".join(lines)


def _gpu_report(exe):
    code, encoders = _ffmpeg(exe, "-encoders")
    if code:
        raise RuntimeError(f"无法读取编码器列表：{_tail(encoders)}")
    names = set(re.findall(r"^\s*V\S*\s+(\w+)", encoders, re.M))
    lines = ["FFmpeg 硬件编码实测（1280×720，合成 3 帧，不采集屏幕）", f"程序：{exe}"]
    for vendor, suffix in (("NVIDIA", "nvenc"), ("Intel", "qsv"), ("AMD", "amf")):
        lines.append(f"\n{vendor}")
        for codec in ("h264", "hevc", "av1"):
            encoder = f"{codec}_{suffix}"
            if encoder not in names:
                lines.append(f"  {encoder}：当前 FFmpeg 未提供")
                continue
            try:
                code, log = _ffmpeg(
                    exe, "-loglevel", "error", "-abort_on", "empty_output",
                    "-f", "lavfi", "-i", "color=c=black:s=1280x720:r=30",
                    "-frames:v", "3", "-pix_fmt", "nv12", "-c:v", encoder,
                    "-f", "null", "-", timeout=15,
                )
                result = f"不可用，{_tail(log)}" if code else "可用"
            except subprocess.TimeoutExpired:
                result = "测试超时，未能确认可用性"
            lines.append(f"  {encoder}：{result}")
    return "\n".join(lines)


def _devices(exe):
    # dummy 只触发枚举。即使枚举成功，FFmpeg 通常也会报打开输入失败。
    _, log = _ffmpeg(exe, "-list_devices", "true", "-f", "dshow", "-i", "dummy")
    groups = {"audio": [], "video": [], "none": []}
    section = None
    for line in log.splitlines():
        line = re.sub(r"^\[dshow @ [^]]+\]\s*", "", line).strip()
        header = re.match(r"DirectShow (audio|video) devices", line)
        if header:
            section = header[1]
        device = re.fullmatch(r'"(.+)"(?: \((audio|video|none)\))?', line)
        if device:
            groups[device[2] or section or "none"].append(device[1])
    if not any(groups.values()) and not section and "could not enumerate" not in log.lower():
        raise RuntimeError(f"无法枚举 DirectShow 输入设备：{_tail(log)}")
    lines = ["DirectShow 输入设备（录屏时请填写下列音频设备的完整名称）"]
    for key, title in (("audio", "音频输入"), ("video", "视频输入"), ("none", "其他设备")):
        if key != "none" or groups[key]:
            lines.append(f"\n{title}：")
            lines.extend(groups[key] or ["未找到"])
    return "\n".join(lines)


def _public_url(raw):
    url = raw.strip()
    try:
        parts = urlsplit(url)
        host = (parts.hostname or "").rstrip(".")
        port = parts.port
    except ValueError as exc:
        raise ValueError("网址或端口格式错误") from exc
    if (parts.scheme not in ("http", "https") or not host or port == 0
            or parts.username is not None or re.search(r"[\s\\\x00-\x1f]", url) or "%" in host):
        raise ValueError("请输入不含登录信息的公开 HTTP/HTTPS 网址")
    # 不在这里发起额外的网络请求。拒绝本机名、非公网 IP 和数字形式的缩写地址。
    try:
        address = ipaddress.ip_address(host)
    except ValueError:
        private = ("." not in host or host.endswith((".localhost", ".local"))
                   or re.fullmatch(r"(?:0x[0-9a-f]+|\d+)(?:\.(?:0x[0-9a-f]+|\d+))*", host))
    else:
        private = not address.is_global or address.is_multicast
    if private:
        raise ValueError("仅支持公开网站或视频地址")
    return url


def _to_mp4(exe, source):
    target = source.with_name("converted.mp4")
    for codecs in (("-c", "copy"), ("-c:v", "libx264", "-vf", _PAD, "-pix_fmt", "yuv420p", "-c:a", "aac")):
        code, log = _ffmpeg(
            exe, "-loglevel", "error", "-y", "-abort_on", "empty_output",
            "-protocol_whitelist", "file,pipe", "-i", str(source),
            "-map", "0:v:0", "-map", "0:a:0?", *codecs, "-movflags", "+faststart",
            str(target), timeout=None,
        )
        if not code and target.is_file() and target.stat().st_size:
            return target
    raise RuntimeError(f"下载完成，但封装和转码为 MP4 均失败：{_tail(log)}")


def _download(out, cfg, scratch):
    url = _public_url(cfg.get("url", ""))
    import yt_dlp

    exe = cfg["ffmpeg"]
    target = out / "video.mp4" if out.is_dir() else out
    if target.exists():
        raise ValueError(f"输出已存在：{target}")
    files = []
    last = 0

    def progress(event):
        nonlocal last
        total = event.get("total_bytes") or event.get("total_bytes_estimate")
        if total and event.get("status") == "downloading":
            percent = min(90, int((event.get("downloaded_bytes") or 0) * 90 / total))
            if percent > last:
                print(f"percent={percent}", flush=True)
                last = percent

    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        # post_hooks 返回合并和移动之后的实际文件名，避免误取分轨或 .part 文件。
        options = {
            "ffmpeg_location": exe, "paths": {"home": folder}, "outtmpl": "source.%(ext)s",
            "format": "bv[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv+ba/b/bv",
            "merge_output_format": "mp4/mkv", "noplaylist": True, "playlist_items": "1",
            "quiet": True, "noprogress": True, "cachedir": False, "enable_file_urls": False,
            "progress_hooks": [progress], "post_hooks": [files.append],
        }
        with yt_dlp.YoutubeDL(options) as downloader:
            if downloader.download([url]):
                raise RuntimeError("yt-dlp 下载或合并失败")
        if len(files) != 1:
            raise RuntimeError("未获得单个完整视频，请检查网址及视频是否公开")
        source = Path(files[0]).resolve()
        if source.parent != Path(folder).resolve() or not source.is_file() or not source.stat().st_size:
            raise RuntimeError("找不到已下载的视频，或视频为空")
        with source.open("rb") as stream:
            mp4 = source.suffix.lower() == ".mp4" and stream.read(8)[4:] == b"ftyp"
        if not mp4:
            source = _to_mp4(exe, source)
        shutil.move(source, target)


def _tts(inputs, out, cfg):
    if len(inputs) > 1:
        raise ValueError("每次朗读请选择一个 UTF-8 文本文件")
    try:
        text = inputs[0].read_text(encoding="utf-8-sig") if inputs else cfg.get("text", "")
    except UnicodeDecodeError as exc:
        raise ValueError("请使用 UTF-8 编码的文本文件") from exc
    if not text.strip():
        raise ValueError("请输入朗读文本或选择非空的 UTF-8 文本文件")
    raw = cfg.get("speech_rate", "").strip() or "0"
    if not re.fullmatch(r"[+-]?\d{1,2}", raw) or not -10 <= int(raw) <= 10:
        raise ValueError("语速须为 -10 到 10 之间的整数")

    import pythoncom
    from win32com.client import Dispatch

    pythoncom.CoInitialize()
    try:
        voice = Dispatch("SAPI.SpVoice")
        voice.Rate = int(raw)
        stream = Dispatch("SAPI.SpFileStream")
        stream.Open(str(out), 3, False)  # SSFMCreateForWrite
        try:
            voice.AudioOutputStream = stream
            voice.Speak(text, 16)  # SVSFIsNotXML，按纯文本同步朗读
        finally:
            stream.Close()
    finally:
        voice = stream = None  # 在当前线程退出 COM 前释放语音引擎和流
        pythoncom.CoUninitialize()
    with out.open("rb") as wav:
        header = wav.read(12)
    if header[:4] != b"RIFF" or header[8:] != b"WAVE" or out.stat().st_size <= 44:
        raise RuntimeError("本地语音引擎没有生成有效的 WAV 音频")


def _record_args(cfg, out):
    fps = cfg.get("fps", "").strip() or "30"
    if not re.fullmatch(r"[0-9]{1,4}(?:\.[0-9]+)?", fps) or float(fps) <= 0:
        raise ValueError("录屏帧率必须是正数")
    duration = cfg.get("duration", "").strip()
    if duration:
        time_format = r"(?:[0-9]+|(?:[0-9]+:)?[0-5]?[0-9]:[0-5]?[0-9])(?:\.[0-9]+)?"
        if not re.fullmatch(time_format, duration) or not re.search(r"[1-9]", duration):
            raise ValueError("录屏时长请填写正秒数或时:分:秒，留空则录到手动停止")
    args = [cfg["ffmpeg"], "-hide_banner", "-loglevel", "error", "-nostats", "-stdin", "-n",
            "-abort_on", "empty_output", "-f", "gdigrab", "-framerate", fps,
            "-draw_mouse", "0" if cfg.get("cursor") == "0" else "1"]
    rect = cfg.get("rect", "").strip()
    if rect:
        coords = rect.split(",")
        if len(coords) != 4 or not all(re.fullmatch(r"[+-]?[0-9]+", v.strip()) for v in coords):
            raise ValueError("录屏区域请按 x,y,宽,高 填写四个整数")
        x, y, w, h = map(int, coords)
        if w <= 0 or h <= 0:
            raise ValueError("录屏区域的宽和高必须大于 0")
        args += ["-offset_x", str(x), "-offset_y", str(y), "-video_size", f"{w}x{h}"]
    args += ["-i", "desktop"]
    mic = cfg.get("mic", "").strip()
    if mic:
        if ":video=" in mic.lower() or ":audio=" in mic.lower():
            raise ValueError("麦克风请只填写一个音频设备名称")
        args += ["-thread_queue_size", "512", "-f", "dshow", "-i", f"audio={mic}"]
    args += ["-map", "0:v:0", "-vf", _PAD, "-c:v", "libx264", "-preset", "veryfast",
             "-crf", "22", "-pix_fmt", "yuv420p"]
    if mic:
        args += ["-map", "1:a:0", "-c:a", "aac", "-b:a", "160k", "-af", "aresample=async=1"]
    if duration:
        args += ["-t", duration]
    return [*args, "-f", "mp4", str(out)]


def _record(out, cfg, scratch):
    args = _record_args(cfg, out)
    finish = scratch / "finish"
    # 轮询不能被 FFmpeg 的输出阻塞。日志写临时文件，结束时只读取末尾。
    with tempfile.TemporaryFile(dir=scratch) as log, subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=log, creationflags=_HIDDEN,
    ) as process:
        try:
            while process.poll() is None:
                if finish.is_file():
                    # 让编码器排空并写入 MP4 索引，不能把正常停止当成取消。
                    process.communicate(b"q\n", timeout=30)
                    break
                time.sleep(0.15)
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("停止录屏超时，MP4 可能尚未写完") from exc
        finally:
            if process.poll() is None:
                process.kill()
        if process.returncode or not out.is_file() or not out.stat().st_size:
            log.seek(max(0, log.tell() - 4096))
            raise RuntimeError(f"没有生成完整的录屏文件：{_tail(_decode(log.read()))}")


_LABELS = {
    "t_download": "视频下载", "t_info": "读取媒体参数", "t_gpu": "检测硬件编码",
    "t_tts": "语音合成", "t_record": "屏幕录制", "t_devices": "列出输入设备", "t_hash": "计算校验和",
}


def run(kind: str, inputs: list[Path], out: Path, cfg: dict[str, str], scratch: Path) -> None:
    if kind not in _LABELS:
        raise ValueError(f"未知工具：{kind}")
    if kind in ("t_info", "t_hash") and not inputs:
        raise ValueError("请先选择输入文件")
    try:
        if kind == "t_download":
            _download(out, cfg, scratch)
        elif kind == "t_record":
            _record(out, cfg, scratch)
        elif kind == "t_tts":
            _tts(inputs, out, cfg)
        else:
            if kind == "t_info":
                report = "\n\n".join(_media_info(cfg["ffmpeg"], path) for path in inputs)
            elif kind == "t_hash":
                report = _hash_files(inputs)
            elif kind == "t_devices":
                report = _devices(cfg["ffmpeg"])
            else:
                report = _gpu_report(cfg["ffmpeg"])
            out.write_text(report + "\n", encoding="utf-8")
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"{_LABELS[kind]}超时") from exc
    except Exception as exc:
        raise RuntimeError(f"{_LABELS[kind]}失败：{exc}") from exc
    print("percent=100", flush=True)
