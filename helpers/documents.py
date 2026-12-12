"""文档、电子书和压缩包任务。先在任务临时目录处理，成功后才交付输出。"""

import io
import os
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
from contextlib import ExitStack, closing, contextmanager
from pathlib import Path, PureWindowsPath


_RUNTIME = Path(os.environ.get("RSF_DOCUMENT_RUNTIME", Path(__file__).resolve().parents[1] / "runtime"))
_BOOKS = {"d_epub", "d_azw3", "d_mobi"}
_PACK = {"d_zip", "d_7z"}
_DIRECTORIES = {"d_pdfpic", "d_unpack"}
_PDF = {"d_compress", "d_text", "d_word", "d_excel", "d_unlock", "d_lock", "d_pages"}


class DocumentError(ValueError):
    """可直接显示给用户的任务错误。"""


def _number(cfg, key, label, default, low, high):
    raw = cfg.get(key, "").strip()
    if not raw:
        return default
    if not re.fullmatch(r"[0-9]{1,9}", raw) or not low <= int(raw) <= high:
        raise DocumentError(f"{label}应为 {low} 到 {high} 之间的整数")
    return int(raw)


def _progress(done, total):
    percent = done * 95 // total
    if percent > (done - 1) * 95 // total:
        print(f"percent={percent}", flush=True)


def _page_indices(spec, count):
    indices = []
    for token in spec.replace("，", ",").split(","):
        match = re.fullmatch(r"([0-9]{1,9})(?:\s*-\s*([0-9]{1,9}))?", token.strip())
        if not match:
            raise DocumentError("请填写有效页码，例如 1,3-5")
        start = int(match[1])
        end = int(match[2] or start)
        if not 1 <= start <= end <= count:
            raise DocumentError(f"页码范围无效，文档共 {count} 页，区间应从小到大填写")
        indices.extend(range(start - 1, end))
    return indices


@contextmanager
def _open_pdf(source, password, *, unlock=False):
    import pymupdf as pdf

    with pdf.open(source) as doc:
        if not doc.is_pdf:
            raise DocumentError(f"不是有效的 PDF 文档：{source.name}")
        if unlock and not doc.needs_pass and not doc.metadata.get("encryption"):
            raise DocumentError("此 PDF 没有设置密码")
        if unlock or doc.needs_pass:
            if not password:
                raise DocumentError("请输入 PDF 密码")
            if not doc.authenticate(password):
                raise DocumentError("PDF 密码不正确")
        if not doc.page_count:
            raise DocumentError(f"PDF 中没有页面：{source.name}")
        yield doc


def _add_image(result, source, dpi, quality):
    if source.suffix.lower() == ".svg":
        import pymupdf as pdf

        with pdf.open(source) as svg, pdf.open(stream=svg.convert_to_pdf(), filetype="pdf") as vector:
            result.insert_pdf(vector)
        return

    from PIL import Image, ImageOps

    with Image.open(source) as original:
        image = ImageOps.exif_transpose(original)
        if "A" in image.getbands() or "transparency" in image.info:
            rgba = image.convert("RGBA")
            image = Image.new("RGB", image.size, "white")
            image.paste(rgba, mask=rgba.getchannel("A"))
        buf = io.BytesIO()
        image.convert("RGB").save(buf, "JPEG", quality=quality)
        page = result.new_page(width=image.width * 72 / dpi, height=image.height * 72 / dpi)
        page.insert_image(page.rect, stream=buf.getvalue())


def _combine(kind, inputs, target, cfg):
    import pymupdf as pdf

    if kind == "d_picpdf":
        dpi = _number(cfg, "dpi", "分辨率", 150, 1, 1200)
        quality = _number(cfg, "quality", "图片质量", 90, 1, 100)
    with pdf.open() as result:
        for i, source in enumerate(inputs, 1):
            if kind == "d_merge":
                with _open_pdf(source, cfg.get("password", "")) as doc:
                    result.insert_pdf(doc)
            else:
                _add_image(result, source, dpi, quality)
            _progress(i, len(inputs))
        result.save(target, garbage=3, deflate=True)


def _table_rows(table):
    rows = table.extract()
    # 有些 PDF 的边框会被识别成极窄的空列，保留正常宽度的空单元格。
    geometry = table.rows
    for col in reversed(range(table.col_count)):
        if any(row[col] for row in rows):
            continue
        boxes = [row.cells[col] for row in geometry]
        if all(box and box[2] - box[0] <= 3 for box in boxes):
            for row in rows:
                del row[col]
    return rows


def _to_excel(doc, target):
    from openpyxl import Workbook
    from openpyxl.cell.cell import ILLEGAL_CHARACTERS_RE

    with closing(Workbook()) as book:
        book.remove(book.active)
        has_text = False
        for page in doc:
            sheet = book.create_sheet(f"第{page.number + 1}页")
            tables = page.find_tables().tables
            if tables:
                blocks = [_table_rows(table) for table in tables]
            else:
                lines = page.get_text("text", sort=True).splitlines()
                blocks = [[re.split(r"\t+| {2,}", line.strip()) for line in lines if line.strip()]]
            row = 1
            for block in blocks:
                for values in block:
                    for col, text in enumerate(values, 1):
                        if text:
                            cell = sheet.cell(row, col, ILLEGAL_CHARACTERS_RE.sub("", text))
                            cell.data_type = "s"  # PDF 中的等号开头文本不能作为公式执行。
                            has_text = True
                    row += 1
                row += 1
            _progress(page.number + 1, len(doc))
        if not has_text:
            raise DocumentError("PDF 中未找到表格或文字，扫描件请先进行 OCR 识别")
        book.save(target)


def _convert_pdf(kind, source, target, cfg):
    import pymupdf as pdf

    password = cfg.get("password", "")
    with _open_pdf(source, password, unlock=kind == "d_unlock") as doc:
        if kind == "d_lock":
            if not password or len(password) > 40 or "\0" in password:
                raise DocumentError("请设置 1 到 40 个字符的有效 PDF 密码")
            doc.save(target, encryption=pdf.PDF_ENCRYPT_AES_256, user_pw=password, owner_pw=password)
        elif kind == "d_unlock":
            doc.save(target, encryption=pdf.PDF_ENCRYPT_NONE, garbage=3, deflate=True)
        elif kind == "d_pages":
            doc.select(_page_indices(cfg.get("pages", ""), len(doc)))
            doc.save(target, garbage=3, deflate=True, encryption=pdf.PDF_ENCRYPT_KEEP)
        elif kind == "d_compress":
            dpi = _number(cfg, "dpi", "分辨率", 150, 1, 1200)
            quality = _number(cfg, "quality", "图片质量", 75, 1, 100)
            encrypted = bool(doc.metadata.get("encryption")) or doc.needs_pass
            doc.rewrite_images(dpi_threshold=dpi + 1, dpi_target=dpi, quality=quality, bitonal=False)
            doc.save(target, garbage=4, deflate=True, deflate_images=True, deflate_fonts=True,
                     use_objstms=not encrypted, encryption=pdf.PDF_ENCRYPT_KEEP)
            # Some readers cannot enumerate pages in encrypted object streams.
            # Reopen encrypted files before handing them off. Keep security and page count.
            if encrypted:
                try:
                    with pdf.open(target) as test:
                        if (doc.needs_pass and not test.needs_pass) or (test.needs_pass and not test.authenticate(password)) or test.page_count != doc.page_count or not test.metadata.get("encryption"):
                            raise ValueError("无法验证加密文档")
                        test.load_page(0)
                except Exception:
                    shutil.copyfile(source, target)
            if target.stat().st_size >= source.stat().st_size:
                shutil.copyfile(source, target)
        elif kind == "d_pdfpic":
            dpi = _number(cfg, "dpi", "分辨率", 150, 1, 1200)
            digits = max(4, len(str(len(doc))))
            for page in doc:
                if page.rect.get_area() * (dpi / 72) ** 2 > 100_000_000:
                    raise DocumentError(f"第 {page.number + 1} 页图片过大，请降低分辨率")
                path = target / f"page-{page.number + 1:0{digits}d}.png"
                page.get_pixmap(dpi=dpi, alpha=False).save(path)
                _progress(page.number + 1, len(doc))
        elif kind == "d_text":
            has_text = False
            with target.open("w", encoding="utf-8", newline="\n") as text:
                for page in doc:
                    content = page.get_text("text", sort=True)
                    if page.number:
                        text.write("\n\f\n")
                    text.write(content)
                    has_text |= bool(content.strip())
                    _progress(page.number + 1, len(doc))
            if not has_text:
                raise DocumentError("PDF 中未找到文字，扫描件请先进行 OCR 识别")
        elif kind == "d_excel":
            _to_excel(doc, target)
        elif kind == "d_word":
            from pdf2docx import Converter

            with closing(Converter(str(source), password=password)) as converter:
                converter.convert(str(target), ignore_page_error=False)


def _executable(folder, name):
    root = _RUNTIME / folder
    for exe in root.rglob(name + ".exe"):
        if exe.is_file():
            return str(exe)
    found = shutil.which(name + ".exe") or shutil.which(name)
    if not found:
        raise DocumentError(f"找不到 {name}.exe，请检查 runtime/{folder} 或 PATH")
    return found


def _external(kind, source, work):
    # The UNO configuration tree may add over 160 characters. Keep its root short
    # even when the output name is deep in a user's folder hierarchy.
    if kind == "d_pdf" and os.name == "nt" and len(str(work)) > 80:
        with tempfile.TemporaryDirectory(prefix="ft-") as tmp:
            converted = _convert_external(kind, source, Path(tmp))
            target = work / "office.pdf"
            shutil.copyfile(converted, target)
            return target
    return _convert_external(kind, source, work)


def _convert_external(kind, source, work):
    # 独立配置目录能避免请求转发给已打开的 LibreOffice 实例。
    profile = work / "profile"
    env = dict(os.environ, TMP=str(work), TEMP=str(work))
    if kind == "d_pdf":
        target = work / (source.stem + ".pdf")
        args = [_executable("office", "soffice"), f"-env:UserInstallation={profile.as_uri()}",
                "--headless", "--nologo", "--nodefault", "--norestore", "--nofirststartwizard",
                "--convert-to", "pdf", "--outdir", str(work), str(source)]
    else:
        target = work / ("book." + kind[2:])
        env.update(CALIBRE_CONFIG_DIRECTORY=str(profile), CALIBRE_TEMP_DIR=str(work),
                   CALIBRE_CACHE_DIRECTORY=str(work / "cache"))
        args = [_executable("calibre", "ebook-convert"), str(source), str(target)]
    result = subprocess.run(args, cwd=work, env=env, stdin=subprocess.DEVNULL, capture_output=True,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode or not target.is_file() or not target.stat().st_size:
        detail = (result.stderr or result.stdout).decode("utf-8", "replace").strip()[-600:]
        raise DocumentError(f"{Path(args[0]).name} 转换失败（退出码 {result.returncode}）："
                            f"{detail or '未生成有效文件，请检查输入格式'}")
    return target


def _is_link(path):
    info = path.lstat()
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def _pack_items(path, name, work):
    if _is_link(path) or not (path.is_file() or path.is_dir()):
        raise DocumentError(f"不能压缩链接或特殊文件：{path.name}")
    yield path, name
    if path.is_dir():
        for child in sorted(path.iterdir()):
            if child != work:
                yield from _pack_items(child, f"{name}/{child.name}", work)


def _pack(kind, inputs, target, cfg):
    level = _number(cfg, "level", "压缩级别", 6, 0, 9)
    password = cfg.get("password") or None
    if kind == "d_zip":
        import pyzipper

        method = pyzipper.ZIP_DEFLATED if level else pyzipper.ZIP_STORED
        archive = pyzipper.AESZipFile(target, "x", compression=method, compresslevel=level,
                                      strict_timestamps=False)
    else:
        import py7zr

        filters = [{"id": py7zr.FILTER_LZMA2, "preset": level}] if level else [{"id": py7zr.FILTER_COPY}]
        if password:
            filters.append({"id": py7zr.FILTER_CRYPTO_AES256_SHA256})
        archive = py7zr.SevenZipFile(target, "x", filters=filters, password=password,
                                     header_encryption=bool(password))
    used = set()
    with archive:
        if kind == "d_zip" and password:
            archive.setpassword(password.encode("utf-8"))
            archive.setencryption(pyzipper.WZ_AES, nbits=256)
        for i, source in enumerate(inputs, 1):
            name = source.name
            if not name:
                raise DocumentError("不能直接压缩磁盘根目录")
            serial = 2
            while name.casefold() in used:
                name = f"{source.stem} ({serial}){source.suffix}"
                serial += 1
            used.add(name.casefold())
            for path, arcname in _pack_items(source, name, target.parent):
                archive.write(path, arcname)
            _progress(i, len(inputs))


def _member(root, name, directory):
    # 统一检查两种分隔符，禁止驱动器、UNC、数据流、设备名和 Windows 路径别名。
    name = name.replace("\\", "/")
    parts = [part for part in name.split("/") if part not in ("", ".")]
    if (name.startswith("/") or ".." in parts or (not parts and not directory)
            or any(part.endswith((".", " ")) or re.search(r'[\x00-\x1f:<>"|?*]', part)
                   or PureWindowsPath(part).is_reserved() for part in parts)):
        raise DocumentError(f"压缩包中有不安全的路径：{name!r}")
    path = root.joinpath(*parts)
    if directory:
        path.mkdir(parents=True, exist_ok=True)
    else:
        path.parent.mkdir(parents=True, exist_ok=True)
    return path


def _unzip(source, root, password):
    import pyzipper

    with pyzipper.AESZipFile(source) as archive:
        if password:
            archive.setpassword(password.encode("utf-8"))
        entries = archive.infolist()
        for i, item in enumerate(entries, 1):
            mode = stat.S_IFMT(item.external_attr >> 16)
            if mode not in (0, stat.S_IFREG, stat.S_IFDIR) or item.external_attr & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                raise DocumentError("压缩包中含有链接或特殊文件")
            directory = item.is_dir() or mode == stat.S_IFDIR
            path = _member(root, item.orig_filename, directory)
            if not directory:
                with archive.open(item) as src, path.open("xb") as dst:
                    shutil.copyfileobj(src, dst)
            _progress(i, len(entries))


def _un7z(source, root, password):
    import py7zr
    from py7zr.io import WriterFactory

    # 仅允许库向已审核的普通文件写字节，目录和路径只由本模块创建。
    pending = set()
    with ExitStack() as stack:
        class Files(WriterFactory):
            def create(self, filename):
                path = Path(filename)
                if path not in pending:
                    raise DocumentError("7z 解压路径与文件清单不符")
                pending.remove(path)
                return stack.enter_context(path.open("xb"))

        stream = stack.enter_context(source.open("rb"))
        archive = stack.enter_context(py7zr.SevenZipFile(stream, password=password or None))
        for item in archive.files:
            if item.is_symlink or item.is_junction or not (item.is_file or item.is_directory):
                raise DocumentError("压缩包中含有链接或特殊文件")
            path = _member(root, item.filename, item.is_directory)
            if not item.is_directory:
                if path in pending:
                    raise DocumentError(f"压缩包中含有重名文件：{path.name}")
                pending.add(path)
        archive.extractall(path=root, factory=Files())
        if pending:
            raise DocumentError("7z 解压不完整，请检查压缩包")


def _unpack(source, root, password):
    import bz2
    import gzip
    import lzma
    import zipfile

    import py7zr

    if py7zr.is_7zfile(source):
        return _un7z(source, root, password)
    if zipfile.is_zipfile(source):
        return _unzip(source, root, password)
    decoder = {".gz": gzip.open, ".bz2": bz2.open, ".xz": lzma.open}.get(source.suffix.lower())
    if decoder and not source.stem.lower().endswith(".tar"):
        # 单文件流的全零内容也可能符合空 TAR 的格式。按扩展名分流，并忽略流头路径。
        path = _member(root, source.stem, False)
        with decoder(source, "rb") as src, path.open("xb") as dst:
            shutil.copyfileobj(src, dst)
        return
    try:
        archive = tarfile.open(source, "r:*")
    except tarfile.ReadError as exc:
        raise DocumentError("无法识别压缩包，请检查文件格式或完整性") from exc
    with archive:
        for item in archive:
            if not (item.isfile() or item.isdir()):
                raise DocumentError("压缩包中含有链接或特殊文件")
            path = _member(root, item.name, item.isdir())
            if item.isfile():
                with archive.extractfile(item) as src, path.open("xb") as dst:
                    shutil.copyfileobj(src, dst)


def _publish(target, out):
    # 只移动顶层条目，不合并至输出目录中已经存在的目录或链接。
    if target.is_dir():
        if _is_link(out) or not out.is_dir():
            raise DocumentError("输出目录必须是普通目录，不能是链接")
        moves = [(child, out / child.name) for child in target.iterdir()]
    else:
        moves = [(target, out)]
    for _, dest in moves:
        if os.path.lexists(dest):
            raise DocumentError(f"输出中已存在同名文件或目录：{dest.name}")
    for source, dest in moves:
        shutil.move(source, dest)


def run(kind: str, inputs: list[Path], out: Path, cfg: dict[str, str], scratch: Path) -> None:
    if kind not in _BOOKS | _PACK | _DIRECTORIES | _PDF | {"d_pdf", "d_merge", "d_picpdf"}:
        raise DocumentError(f"不支持的文档任务：{kind}")
    if not inputs:
        raise DocumentError("请先选择输入文件")
    if len(inputs) > 1 and kind not in _PACK | {"d_merge", "d_picpdf"}:
        raise DocumentError("此任务每次只能处理一个文件")
    try:
        with tempfile.TemporaryDirectory(prefix="docs-", dir=scratch) as temp:
            work = Path(temp)
            target = work / ("result" + out.suffix)
            if kind in _DIRECTORIES:
                target.mkdir()
            if kind in _BOOKS or kind == "d_pdf":
                target = _external(kind, inputs[0], work)
            elif kind in _PACK:
                _pack(kind, inputs, target, cfg)
            elif kind == "d_unpack":
                _unpack(inputs[0], target, cfg.get("password", ""))
            elif kind in {"d_merge", "d_picpdf"}:
                _combine(kind, inputs, target, cfg)
            else:
                _convert_pdf(kind, inputs[0], target, cfg)
            _publish(target, out)
    except DocumentError:
        raise
    except FileExistsError as exc:
        raise DocumentError("文件或目录重名，请检查输入和输出路径") from exc
    except PermissionError as exc:
        raise DocumentError("无法读写文件，请检查访问权限或文件是否被占用") from exc
    except Exception as exc:
        if kind == "d_unpack":
            raise DocumentError("解压失败，请检查密码、压缩包完整性和可用空间") from exc
        raise DocumentError(f"文档处理失败：{exc}") from exc
    print("percent=100", flush=True)
