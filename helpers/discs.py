"""Read-only optical media jobs. Only the three drive jobs open a Windows volume."""

from __future__ import annotations

import hashlib
import mmap
import os
import pathlib
import re
import shutil
import struct
import subprocess
import tempfile
import wave
import zlib
from collections.abc import Callable
from contextlib import nullcontext
from typing import BinaryIO


_SECTOR = 2048
_CHUNK = 32 * _SECTOR
_HEADER = struct.Struct("<4sIQIBB2x")  # CISO v1: magic, header, bytes, block, version, shift
_INDEX = struct.Struct("<I")
_PLAIN = 1 << 31


def _progress(done: int, step: int, total: int, start=0, span=99) -> None:
    percent = done * span // total
    if percent != (done - step) * span // total:
        print(f"percent={start + percent}", flush=True)


def _exact(data: bytes, length: int) -> bytes:
    if len(data) != length:
        raise OSError(f"读取不完整，应为 {length} 字节，实际 {len(data)} 字节")
    return data


def _layout(size: int) -> tuple[int, int]:
    count = (size + _SECTOR - 1) // _SECTOR
    table_end = _HEADER.size + _INDEX.size * (count + 1)
    # The end sentinel must fit even if every block is incompressible.
    for shift in range(12):
        unit = 1 << shift
        start = (table_end + unit - 1) // unit * unit
        if (start + count * _SECTOR) >> shift < _PLAIN:
            return start, shift
    raise ValueError("镜像过大，超过 CSO v1 的索引范围")


def _write_image(read: Callable[[int], bytes], size: int, dst: BinaryIO,
                 scratch: pathlib.Path, compressed: bool) -> bytes:
    if size <= 0:
        raise ValueError("镜像不能为空")
    digest = hashlib.sha256()
    if compressed:
        start, shift = _layout(size)
        mask = (1 << shift) - 1
        dst.write(_HEADER.pack(b"CISO", _HEADER.size, size, _SECTOR, 1, shift))
        dst.seek(start)
    # Spool only the index, avoiding a disc-sized list of Python ints.
    with (tempfile.TemporaryFile(dir=scratch) if compressed else nullcontext()) as index:
        for pos in range(0, size, _CHUNK):
            length = min(_CHUNK, size - pos)
            chunk = _exact(read(length), length)
            digest.update(chunk)
            if index is None:
                dst.write(chunk)
            else:
                entry_offset = dst.tell()
                for offset in range(0, length, _SECTOR):
                    block = chunk[offset:offset + _SECTOR]
                    data = zlib.compress(block, level=6, wbits=-15)
                    entry = entry_offset >> shift
                    if len(data) + (-len(data) & mask) >= len(block):
                        entry |= _PLAIN
                        data = block
                    index.write(_INDEX.pack(entry))
                    dst.write(data)
                    padding = -len(data) & mask
                    if padding:
                        dst.write(b"\0" * padding)
                    entry_offset += len(data) + padding
            _progress(pos + length, length, size, span=80)
        if index is not None:
            index.write(_INDEX.pack(dst.tell() >> shift))
            index.seek(0)
            dst.seek(_HEADER.size)
            shutil.copyfileobj(index, dst)
    return digest.digest()


def _inflate(data: bytes, expected: int, block_size: int) -> bytes:
    decoder = zlib.decompressobj(-15)
    try:
        block = decoder.decompress(data, block_size + 1)
    except zlib.error as exc:
        raise ValueError("CSO 的 DEFLATE 数据损坏") from exc
    if not decoder.eof or len(block) not in (expected, block_size):
        raise ValueError("CSO 解压块长度不正确或数据未结束")
    return block[:expected]


def _unpack(source: pathlib.Path, dst: BinaryIO | None) -> bytes:
    """Decode sequentially. A missing destination means verify a newly written CSO."""
    digest = hashlib.sha256()
    with source.open("rb") as index, source.open("rb") as payload:
        length = os.fstat(index.fileno()).st_size
        magic, header, size, block, version, shift = _HEADER.unpack(
            _exact(index.read(_HEADER.size), _HEADER.size)
        )
        # Some early ciso encoders left the header size at zero.
        if magic != b"CISO" or header not in (0, _HEADER.size) or version not in (0, 1):
            raise ValueError("仅支持 CISO/CSO v1 (DEFLATE) 镜像")
        if not size or not _SECTOR <= block <= 1 << 20 or block & (block - 1) or shift > 16:
            raise ValueError("无效的 CSO 镜像大小、块大小或对齐值")
        count = (size + block - 1) // block
        table_end = _HEADER.size + (count + 1) * _INDEX.size
        if table_end + (count << shift) > length:
            raise ValueError("CSO 索引或数据不完整")
        if dst is not None and size > shutil.disk_usage(pathlib.Path(dst.name).parent).free:
            raise OSError("目标磁盘空间不足，无法写入 ISO")
        entry, = _INDEX.unpack(_exact(index.read(4), 4))
        offset = (entry & ~_PLAIN) << shift
        if not table_end <= offset < length:
            raise ValueError("CSO 首块偏移超出范围")
        payload.seek(offset)
        for pos in range(0, size, block):
            following, = _INDEX.unpack(_exact(index.read(4), 4))
            end = (following & ~_PLAIN) << shift
            span = end - offset
            if end > length or not 0 < span <= block + (1 << shift) - 1:
                raise ValueError(f"CSO 索引越界或逆序，块号 {pos // block}")
            data = _exact(payload.read(span), span)
            required = min(block, size - pos)
            if entry & _PLAIN:
                data = _exact(data[:required], required)
            else:
                data = _inflate(data, required, block)
            digest.update(data)
            if dst is not None:
                dst.write(data)
                _progress(pos + required, required, size, span=80)
            else:
                _progress(pos + required, required, size, 80, 19)
            entry, offset = following, end
    return digest.digest()


def _verify(out: pathlib.Path, expected: bytes, compressed: bool) -> None:
    if compressed:
        actual = _unpack(out, None)
    else:
        with out.open("rb") as f:
            actual = hashlib.file_digest(f, "sha256").digest()
    if actual != expected:
        raise OSError("镜像写入后 SHA-256 校验失败")


# Windows SDK ntddcdrm.h. The CD-ROM IOCTLs are absent from pywin32's winioctlcon.
_READ_TOC = 0x24000
_RAW_READ = 0x2403E
_GEOMETRY_EX = 0x24050
_CDDA = 2
_AUDIO_SECTOR = 2352


def _track_range(toc: bytes, track: int) -> tuple[int, int]:
    if len(toc) < 4:
        raise ValueError("音乐 CD 目录缺失")
    size, first, last = struct.unpack_from(">HBB", toc)
    needed = 4 + 8 * (last - first + 2)  # TRACK_DATA records, including lead-out
    if not 1 <= first <= last <= 99 or not needed <= size + 2 <= len(toc):
        raise ValueError("音乐 CD 目录无效")
    if not first <= track <= last:
        raise ValueError(f"音轨 {track} 不存在，可选 {first} 至 {last}")
    pos = 4 + 8 * (track - first)
    if toc[pos + 1] & 4:
        raise ValueError("所选轨道为数据轨，不能作为音频读取")

    def sector(offset: int, number: int) -> int:
        minute, second, frame = toc[offset + 5:offset + 8]
        if toc[offset + 2] != number or second >= 60 or frame >= 75:
            raise ValueError("音乐 CD 轨号或 MSF 地址无效")
        return (minute * 60 + second) * 75 + frame - 150

    start = sector(pos, track)
    end = sector(pos + 8, 0xAA if track == last else track + 1)
    if not 0 <= start < end:
        raise ValueError("音乐 CD 轨道范围无效")
    return start, end


def _audio_track(api, handle, track: int, dst: BinaryIO) -> None:
    toc = api.DeviceIoControl(handle, _READ_TOC, None, 804)
    start, end = _track_range(toc, track)
    with wave.open(dst, "wb") as wav:
        wav.setparams((2, 2, 44100, (end - start) * 588, "NONE", "not compressed"))
        current = start
        while current < end:
            count = min(16, end - current)
            # RAW_READ_INFO uses LBA * 2048 even though CDDA returns 2352 bytes per sector.
            request = struct.pack("<qII", current * _SECTOR, count, _CDDA)
            length = count * _AUDIO_SECTOR
            pcm = api.DeviceIoControl(handle, _RAW_READ, request, length)
            wav.writeframesraw(_exact(pcm, length))
            current += count
            _progress(current - start, count, end - start)


def _read_drive(root: pathlib.Path, dst: BinaryIO, scratch: pathlib.Path,
                compressed: bool, track: int | None) -> bytes | None:
    if not re.fullmatch(r"[a-zA-Z]:[\\/]", str(root)):
        raise ValueError("光驱输入必须为盘符根目录，例如 D:\\")
    try:
        import win32file as api
    except ImportError as exc:
        raise RuntimeError("读取光驱需要 Windows 和 pywin32") from exc
    if api.GetDriveType(str(root)) != api.DRIVE_CDROM:
        raise ValueError("指定盘符不是光驱")
    handle = api.CreateFile("\\\\.\\" + str(root)[:2], api.GENERIC_READ,
                            api.FILE_SHARE_READ | api.FILE_SHARE_WRITE, None,
                            api.OPEN_EXISTING, 0, None)
    try:
        if track is not None:
            _audio_track(api, handle, track, dst)
            return None
        geometry = api.DeviceIoControl(handle, _GEOMETRY_EX, None, 256)
        if len(geometry) < 32:
            raise ValueError("无法读取数据光盘容量")
        sector, size = struct.unpack_from("<Iq", geometry, 20)  # DISK_GEOMETRY_EX
        if sector != _SECTOR or size <= 0 or size % sector:
            raise ValueError("只支持每扇区 2048 字节的完整数据光盘")
        # Direct volume I/O may require a page-aligned destination buffer.
        with mmap.mmap(-1, _CHUNK) as buffer:
            def read(length: int) -> bytes:
                with memoryview(buffer)[:length] as target:
                    status, data = api.ReadFile(handle, target)
                    if status:
                        raise OSError(status, "读取数据光盘失败")
                    return bytes(data)

            return _write_image(read, size, dst, scratch, compressed)
    finally:
        handle.Close()


def _dvd_title(files: list[pathlib.Path]) -> list[pathlib.Path]:
    groups = {}
    for path in files:
        match = re.fullmatch(r"VTS_([0-9]{2})_([1-9])\.VOB", path.name, re.I)
        if match:
            groups.setdefault(match[1], []).append(path)
    if not groups:
        raise ValueError("VIDEO_TS 中未找到 DVD 正片 VTS_nn_1.VOB")
    # Do not concatenate menu VOBs, trailers or unrelated title sets.
    title = max(groups.values(), key=lambda group: sum(p.stat().st_size for p in group))
    if any(int(p.stem[-1]) != i for i, p in enumerate(title, 1)):
        raise ValueError("DVD 正片 VOB 分段不连续")
    return title


def _video_files(inputs: list[pathlib.Path], dvd: bool) -> list[pathlib.Path]:
    suffix = ".vob" if dvd else ".m2ts"
    folder = inputs[0]
    if not folder.is_dir():
        if any(p.suffix.lower() != suffix or not p.is_file() for p in inputs):
            raise ValueError(f"请输入普通 {suffix} 文件列表，或一个光盘目录")
        return inputs
    if len(inputs) != 1:
        raise ValueError("光盘目录必须单独输入")
    for name in (("VIDEO_TS",) if dvd else ("BDMV", "STREAM")):
        if (folder / name).is_dir():
            folder = folder / name
    files = sorted((p for p in folder.iterdir() if p.suffix.lower() == suffix and p.is_file()),
                   key=lambda p: p.name.lower())
    if not files:
        raise ValueError(f"在 {folder} 中未找到 {suffix} 文件")
    if dvd:
        return _dvd_title(files)
    # No playlists or branching guesses. An explicit list always keeps caller order.
    return [max(files, key=lambda p: p.stat().st_size)]


def _check_clear(path: pathlib.Path, dvd: bool) -> None:
    """Reject common protection markers. FFmpeg receives only ordinary media files."""
    if not dvd:
        root = path.parent
        if root.name.upper() == "STREAM" and root.parent.name.upper() == "BDMV":
            root = root.parent.parent
        if any((root / marker).is_dir() for marker in ("AACS", "AACS2", "BDSVM")):
            raise ValueError("不支持受保护的蓝光光盘")
    with path.open("rb") as f:
        sample = f.read(512 * 1024)
    if not sample:
        raise ValueError(f"视频文件为空：{path}")
    if dvd:
        for pos in range(0, len(sample) - 24, _SECTOR):
            if sample[pos:pos + 4] != b"\0\0\1\xba":
                continue
            pes = pos + 14 + (sample[pos + 13] & 7)
            stream_id = sample[pes + 3]
            if (sample[pes:pes + 3] == b"\0\0\1" and (stream_id == 0xBD or 0xC0 <= stream_id <= 0xEF)
                    and sample[pes + 6] & 0xC0 == 0x80 and sample[pes + 6] & 0x30):
                raise ValueError("不支持加密的 DVD 视频")
    elif sample[4:3 * 192:192] == b"\x47" * 3:  # M2TS sync bytes
        if any(flag & 0xC0 for flag in sample[7::192]):
            raise ValueError("不支持加密的蓝光视频")


def _ffmpeg(cmd: list[str], out: pathlib.Path, scratch: pathlib.Path) -> str | None:
    with tempfile.TemporaryFile(dir=scratch) as log:
        result = subprocess.run(cmd + [str(out)], cwd=scratch, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=log,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if result.returncode == 0 and out.stat().st_size:
            return None
        log.seek(max(0, log.tell() - 2000))
        return log.read().decode("utf-8", errors="replace").strip()


def _video(inputs: list[pathlib.Path], out: pathlib.Path, scratch: pathlib.Path,
           ffmpeg: str, dvd: bool) -> None:
    files = _video_files(inputs, dvd)
    for path in files:
        if "\r" in str(path) or "\n" in str(path):
            raise ValueError("视频路径中包含换行符")
        _check_clear(path, dvd)
    demuxer = "mpeg" if dvd else "mpegts"
    protocol = "file,concatf" if dvd and len(files) > 1 else "file"
    cmd = [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-xerror",
           "-abort_on", "empty_output", "-y", "-protocol_whitelist", protocol,
           "-fflags", "+genpts"]
    with tempfile.TemporaryDirectory(dir=scratch) as temp:
        if len(files) == 1:
            cmd += ["-f", demuxer, "-i", str(files[0])]
        else:
            listing = pathlib.Path(temp) / "segments.ffconcat"
            prefix = "" if dvd else "file "
            with listing.open("w", encoding="utf-8", newline="\n") as f:
                for path in files:
                    name = path.as_posix().replace("'", "'\\''")
                    f.write(f"{prefix}'file:{name}'\n")
            if dvd:
                # DVD VOBs can split an AC-3 or video frame across two files.
                cmd += ["-f", "mpeg", "-i", "concatf:" + str(listing)]
            else:
                cmd += ["-format_whitelist", "concat,mpegts", "-f", "concat", "-safe", "0",
                        "-i", str(listing)]
        cmd += ["-map", "0:v:0", "-map", "0:a?"]
        if dvd:
            cmd += ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p",
                    "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "mp4"]
            error = _ffmpeg(cmd, out, scratch)
        else:
            error = _ffmpeg(cmd + ["-c", "copy", "-f", "matroska"], out, scratch)
            # Matroska cannot store Blu-ray LPCM packets directly. Keep the video intact.
            if error and "No wav codec tag found for codec pcm_bluray" in error:
                error = _ffmpeg(cmd + ["-c:v", "copy", "-c:a", "flac", "-f", "matroska"],
                                out, scratch)
        if error is not None:
            raise RuntimeError(f"FFmpeg 转换失败，需未加密且可读的视频。{error}")


def run(kind: str, inputs: list[pathlib.Path], out: pathlib.Path,
        cfg: dict[str, str], scratch: pathlib.Path) -> None:
    """Convert one image, a title/clip list, or a drive's single track/data area."""
    if kind not in {"r_iso", "r_cso", "r_dvd", "r_bd", "r_cd", "r_disciso", "r_disccso"}:
        raise ValueError(f"未知光驱任务：{kind}")
    if not inputs:
        raise ValueError("未指定输入")
    if kind in ("r_iso", "r_cso") and (len(inputs) != 1 or not inputs[0].is_file()):
        raise ValueError("请输入单个镜像文件")
    track = None
    if kind == "r_cd":
        track = int(cfg.get("track", "1"))
        if not 1 <= track <= 99:
            raise ValueError("音轨编号应为 1 至 99")
    compressed = kind in ("r_cso", "r_disccso")
    digest = None
    # Reserve exclusively before installing failure cleanup. FFmpeg may only rewrite
    # this job's new output, including when retrying with lossless audio.
    destination = out.open("xb")
    try:
        with destination as dst:
            if kind in ("r_dvd", "r_bd"):
                _video(inputs, out, scratch, cfg["ffmpeg"], kind == "r_dvd")
            elif kind == "r_iso":
                digest = _unpack(inputs[0], dst)
            elif kind == "r_cso":
                with inputs[0].open("rb") as src:
                    digest = _write_image(src.read, os.fstat(src.fileno()).st_size, dst,
                                          scratch, True)
            else:
                digest = _read_drive(inputs[0], dst, scratch, compressed, track)
        if digest is not None:
            _verify(out, digest, compressed)
    except BaseException:
        out.unlink(missing_ok=True)
        raise
    print("percent=100", flush=True)
