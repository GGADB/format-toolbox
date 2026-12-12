"""格式工具箱 · 本地图片编辑器。用法：python image_editor.py [图片绝对路径]。"""
from __future__ import annotations

import argparse
import math
import os
import re
import sys
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

from PIL import Image, ImageEnhance, ImageFilter, ImageOps, UnidentifiedImageError
from PySide6.QtCore import QPointF, QRectF, QSize, Qt, QTimer, Signal
from PySide6.QtGui import (
    QBrush, QColor, QFont, QFontDatabase, QFontMetrics, QIcon, QImage, QKeySequence, QPainter,
    QPainterPath, QPen, QPixmap, QShortcut,
)
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtWidgets import (
    QAbstractItemView, QApplication, QButtonGroup, QCheckBox, QColorDialog, QComboBox,
    QDialog, QFileDialog, QFrame, QGridLayout, QHBoxLayout, QLabel, QLineEdit,
    QListWidget, QListWidgetItem, QMessageBox, QPushButton, QScrollArea, QSizePolicy,
    QSlider, QSpinBox, QStackedWidget, QToolButton, QVBoxLayout, QWidget,
)

APP_NAME = "格式工具箱"
ACCENT = "#B04928"
ICON = "#544B43"
CENTER = Qt.AlignmentFlag.AlignCenter
LEFT = Qt.MouseButton.LeftButton
LANCZOS = Image.Resampling.LANCZOS
MAX_SIDE = 32768
MAX_PIXELS = 40_000_000
PREVIEW_SIDE = 1440
MAX_TILES = 9
EXTENSIONS = {".png", ".jpg", ".jpeg", ".jfif", ".bmp", ".webp", ".tif", ".tiff",
              ".gif", ".ico", ".tga", ".avif", ".apng", ".ppm", ".pgm", ".pbm"}
OPEN_FILTER = "图片 (" + " ".join("*" + ext for ext in sorted(EXTENSIONS)) + ");;所有文件 (*)"
FORMATS = {".png": "PNG", ".jpg": "JPEG", ".webp": "WebP", ".bmp": "BMP", ".tif": "TIFF"}
FILTERS = ("原色", "黑白", "怀旧", "鲜明", "暖阳", "清凉", "锐化", "柔焦", "反色")
LAYOUTS = ("均分网格", "横向排列", "纵向排列", "左侧大图", "上方大图")
POSITIONS = ("左上", "上方居中", "右上", "左侧居中", "正中", "右侧居中", "左下", "下方居中", "右下")
TOOLS = ("调整", "裁剪", "尺寸", "滤镜", "水印", "拼图")
Box = tuple[int, int, int, int]
Size = tuple[int, int]


def dimensions(size: Size) -> str:
    return f"{size[0]} × {size[1]} px"


def check_size(size: Size) -> None:
    if min(size) < 1 or max(size) > MAX_SIDE or size[0] * size[1] > MAX_PIXELS:
        raise ValueError(f"尺寸须在 1 至 {MAX_SIDE} 像素之间，总像素不能超过 {MAX_PIXELS // 10_000} 万。")


def scaled_size(size: Size, limit: int) -> Size:
    ratio = min(1, limit / max(size))
    return max(1, round(size[0] * ratio)), max(1, round(size[1] * ratio))


def read_image(path: Path, limit: int | None = None) -> Image.Image:
    """只加载静态首帧，按 EXIF 方向展开，随即关闭文件句柄。"""
    try:
        with Image.open(path) as source:
            check_size(source.size)
            if limit:
                source.thumbnail((limit, limit), LANCZOS)
            image = ImageOps.exif_transpose(source).convert("RGBA")
            image.info.clear()
            if getattr(source, "is_animated", False) or getattr(source, "n_frames", 1) > 1:
                image.info["first_frame"] = True
            return image
    except UnidentifiedImageError as exc:
        raise ValueError(f"无法识别图片「{path.name}」，请检查文件格式或内容。") from exc


def siblings(path: Path) -> list[Path]:
    def key(item: Path):
        return [int(s) if s.isdecimal() else s for s in re.split(r"(\d+)", item.name.casefold())]

    try:
        files = [p for p in path.parent.iterdir() if p.suffix.lower() in EXTENSIONS and p.is_file()]
    except OSError:
        return [path]
    if path not in files:
        files.append(path)
    return sorted(files, key=key)


def suggested_path(source: Path, extension: str = ".png") -> Path:
    stem = source.stem + "_编辑"
    candidate = source.with_name(stem + extension)
    index = 1
    while candidate.exists() or candidate.is_symlink():
        candidate = source.with_name(f"{stem}_{index}{extension}")
        index += 1
    return candidate


def save_copy(image: Image.Image, path: Path, quality: int = 95) -> None:
    """使用独占创建，已有文件和指向它的链接都不会被覆盖。"""
    ext = path.suffix.lower()
    fmt = FORMATS.get({".jpeg": ".jpg", ".tiff": ".tif"}.get(ext, ext))
    if not fmt:
        raise ValueError("请选择 PNG、JPEG、WebP、BMP 或 TIFF 格式。")
    options = {}
    if fmt in ("JPEG", "BMP"):
        rgb = Image.new("RGB", image.size, "white")
        rgb.paste(image, mask=image.getchannel("A"))
        image = rgb
    if fmt == "JPEG":
        options.update(quality=quality, subsampling=0)
    elif fmt == "WebP":
        options.update(quality=quality, lossless=quality == 100)
    try:
        stream = path.open("xb")
    except FileExistsError as exc:
        raise FileExistsError("文件已存在，为保护原图请换一个文件名。") from exc
    try:
        with stream:
            image.save(stream, format=fmt, **options)
    except Exception:
        path.unlink(missing_ok=True)
        raise


@dataclass
class Frame:
    image: Image.Image
    action: str
    saved: bool = False


class Document:
    """历史帧只读。滑杆的临时预览不进入历史，另存后保留原文件的浏览位置。"""

    def __init__(self, path: Path):
        self.path = path
        self.original = read_image(path)
        self.frames = [Frame(self.original, "原图", True)]
        self.index = 0

    @property
    def image(self):
        return self.frames[self.index].image

    @property
    def dirty(self):
        return not self.frames[self.index].saved

    def commit(self, image: Image.Image, action: str):
        if image is self.image:
            return
        del self.frames[self.index + 1:]
        self.frames.append(Frame(image, action, saved=image is self.original))
        # 限制解码后的 RGBA 历史占用，至少保留上一步。
        while len(self.frames) > 2 and (len(self.frames) > 25 or sum(
                f.image.width * f.image.height * 4 for f in self.frames) > 224 * 1024**2):
            self.frames.pop(0)
        self.index = len(self.frames) - 1

    def step(self, delta: int):
        if 0 <= self.index + delta < len(self.frames):
            self.index += delta

    def mark_saved(self):
        for frame in self.frames:
            frame.saved = frame.image is self.image


def adjust(image: Image.Image, brightness=0, contrast=0, color=0, warmth=0) -> Image.Image:
    for enhancer, value in ((ImageEnhance.Brightness, brightness), (ImageEnhance.Contrast, contrast),
                            (ImageEnhance.Color, color)):
        if value:
            image = enhancer(image).enhance(1 + value / 100)
    if warmth:
        delta = round(warmth * 0.45)
        lut = [min(255, max(0, i + offset)) for offset in (delta, 0, -delta, 0) for i in range(256)]
        image = image.point(lut)
    return image


def apply_filter(image: Image.Image, name: str, strength: int = 100) -> Image.Image:
    if name == "原色" or not strength:
        return image
    rgb = image.convert("RGB")
    if name == "黑白":
        effect = ImageOps.grayscale(rgb).convert("RGB")
    elif name == "怀旧":
        effect = ImageOps.colorize(ImageOps.grayscale(rgb), "#2B1B19", "#FFF0C5")
    elif name == "鲜明":
        effect = adjust(rgb, 5, 24, 48)
    elif name in ("暖阳", "清凉"):
        effect = adjust(image, 5, 3, 8, 60 if name == "暖阳" else -60)
    elif name == "锐化":
        effect = rgb.filter(ImageFilter.UnsharpMask(radius=2, percent=165))
    elif name == "柔焦":
        effect = rgb.filter(ImageFilter.GaussianBlur(radius=max(1.5, max(image.size) / 300)))
    elif name == "反色":
        effect = ImageOps.invert(rgb)
    else:
        raise ValueError("未知滤镜")
    effect.putalpha(image.getchannel("A"))
    return effect if strength == 100 else Image.blend(image, effect, strength / 100)


def ensure_fonts():
    # Windows 离屏平台可能不枚举系统字体。只在进程内注册，不写入系统。
    if not QFontDatabase.families() and os.environ.get("WINDIR"):
        folder = Path(os.environ["WINDIR"]) / "Fonts"
        for filename in ("msyh.ttc", "msyhbd.ttc", "segoeui.ttf"):
            QFontDatabase.addApplicationFont(str(folder / filename))
        if QFontDatabase.families():
            QApplication.setFont(QFont("Microsoft YaHei UI", 10))


def text_stamp(text: str, size: int, color: str) -> Image.Image:
    """用 Qt 的系统字体回退渲染中文。"""
    ensure_fonts()
    if not text.strip():
        raise ValueError("请输入水印文字。")
    font = QApplication.font()
    font.setPixelSize(size)
    font.setWeight(QFont.Weight.DemiBold)
    bounds = QFontMetrics(font).boundingRect(text)
    width, height = bounds.width() + 6, bounds.height() + 6
    check_size((width, height))
    buffer = QImage(width, height, QImage.Format.Format_RGBA8888)
    buffer.fill(Qt.GlobalColor.transparent)
    with QPainter(buffer) as painter:
        painter.setFont(font)
        painter.setRenderHint(QPainter.RenderHint.TextAntialiasing)
        x, y = 2 - bounds.x(), 2 - bounds.y()
        painter.setPen(QColor(0, 0, 0, 95))
        painter.drawText(x + 1, y + 1, text)
        painter.setPen(QColor(color))
        painter.drawText(x, y, text)
    stamp = Image.frombytes("RGBA", (width, height), bytes(buffer.constBits()))
    if not stamp.getbbox():
        raise ValueError("无法绘制文字，请检查本机字体。")
    return stamp


def watermark(image: Image.Image, stamp: Image.Image, position: int, opacity: int,
              margin: int, width: int | None = None) -> Image.Image:
    margin = min(margin, (min(image.size) - 1) // 2)
    scale = min((width or stamp.width) / stamp.width, (image.width - 2 * margin) / stamp.width,
                (image.height - 2 * margin) / stamp.height)
    size = max(1, round(stamp.width * scale)), max(1, round(stamp.height * scale))
    mark = stamp.resize(size, LANCZOS)
    mark.putalpha(mark.getchannel("A").point(lambda v: round(v * opacity / 100)))
    x = (margin, (image.width - mark.width) // 2, image.width - mark.width - margin)[position % 3]
    y = (margin, (image.height - mark.height) // 2, image.height - mark.height - margin)[position // 3]
    result = image.copy()
    result.alpha_composite(mark, (x, y))
    return result


def layout_boxes(count: int, layout: str, size: Size, gap: int) -> list[Box]:
    """按像素分配余数，最后一排铺满，不留空格。"""
    check_size(size)
    if not 2 <= count <= MAX_TILES:
        raise ValueError(f"拼图需要 2 至 {MAX_TILES} 张图片。")
    if layout not in LAYOUTS or gap < 0:
        raise ValueError("请检查拼图布局与间距。")

    def split(start, end, n):
        space = end - start - (n - 1) * gap
        if space < n:
            raise ValueError("拼图间距过大，请缩小间距或增加输出尺寸。")
        return [(start + space * i // n + i * gap, start + space * (i + 1) // n + i * gap)
                for i in range(n)]

    w, h = size
    if layout in ("左侧大图", "上方大图"):
        if layout == "上方大图":
            return [(t, l, b, r) for l, t, r, b in layout_boxes(count, "左侧大图", (h, w), gap)]
        edge = gap + round((w - 3 * gap) * 0.62)
        if edge <= gap or edge + gap >= w - gap:
            raise ValueError("拼图间距过大。")
        return [(gap, gap, edge, h - gap)] + [(edge + gap, t, w - gap, b)
                                              for t, b in split(gap, h - gap, count - 1)]
    cols = {"横向排列": count, "纵向排列": 1}.get(layout, math.ceil(math.sqrt(count)))
    boxes = []
    for row, (top, bottom) in enumerate(split(gap, h - gap, math.ceil(count / cols))):
        for left, right in split(gap, w - gap, min(cols, count - row * cols)):
            boxes.append((left, top, right, bottom))
    return boxes


def collage(sources: list[Image.Image | Path], layout: str, size: Size, gap: int,
            background: str, fill: bool) -> Image.Image:
    boxes = layout_boxes(len(sources), layout, size, gap)
    result = Image.new("RGBA", size, background)
    for source, (l, t, r, b) in zip(sources, boxes):
        image = read_image(source) if isinstance(source, Path) else source
        if fill:
            tile = ImageOps.fit(image, (r - l, b - t), LANCZOS)
        else:
            scale = min((r - l) / image.width, (b - t) / image.height)
            tile = image.resize((max(1, round(image.width * scale)), max(1, round(image.height * scale))), LANCZOS)
        result.alpha_composite(tile, (l + (r - l - tile.width) // 2, t + (b - t - tile.height) // 2))
    return result


def qimage(image: Image.Image) -> QImage:
    # PySide 持有传入的 bytes，画布不依赖 Pillow 图像的生命周期。
    return QImage(image.tobytes(), image.width, image.height, image.width * 4, QImage.Format.Format_RGBA8888)


class Canvas(QWidget):
    zoomChanged = Signal(float)
    selectionChanged = Signal()
    activated = Signal()

    def __init__(self):
        super().__init__()
        self.setMouseTracking(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)
        self.bitmap = QImage()
        self.pixels = (1, 1)
        self.zoom = None
        self.offset = QPointF()
        self.crop_mode = False
        self.ratio = None
        self.box: Box | None = None
        self.drag = None
        self.badge = ""
        tile = QPixmap(20, 20)
        tile.fill(QColor("#FFFFFF"))
        with QPainter(tile) as painter:
            painter.fillRect(0, 0, 10, 10, QColor("#E5E2DC"))
            painter.fillRect(10, 10, 10, 10, QColor("#E5E2DC"))
        self.checkers = QBrush(tile)

    @property
    def scale(self):
        return self.zoom or min(max(1, self.width() - 64) / self.pixels[0],
                                max(1, self.height() - 64) / self.pixels[1], 32)

    def bounds(self):
        w, h = (n * self.scale for n in self.pixels)
        return QRectF((self.width() - w) / 2 + self.offset.x(), (self.height() - h) / 2 + self.offset.y(), w, h)

    def display(self, image, size=None, badge="", fit=False):
        self.bitmap = qimage(image)
        self.badge = badge
        self.pixels = size or image.size
        self.drag = None
        self.set_zoom(None if fit else self.zoom)
        self.setCursor(Qt.CursorShape.CrossCursor if self.crop_mode else Qt.CursorShape.OpenHandCursor)

    def _constrain(self):
        # 放大后允许拖到任一边缘，缩小后居中。
        for attr, side, length in (("x", self.width(), self.pixels[0]), ("y", self.height(), self.pixels[1])):
            extent = max(0, (length * self.scale - side) / 2 + 25)
            if attr == "x":
                self.offset.setX(max(-extent, min(extent, self.offset.x())))
            else:
                self.offset.setY(max(-extent, min(extent, self.offset.y())))
        self.zoomChanged.emit(self.scale)
        self.update()

    def set_zoom(self, value, anchor=None):
        old = self.scale
        if value is None:
            self.zoom = None
            self.offset = QPointF()
        else:
            self.zoom = max(0.001, min(32.0, value))
            if anchor is not None:
                self.offset += (anchor - self.bounds().center()) * (1 - self.scale / old)
            else:
                self.offset *= self.scale / old
        self._constrain()

    def resizeEvent(self, event):
        self._constrain()

    def wheelEvent(self, event):
        if not self.bitmap.isNull():
            self.set_zoom(self.scale * 1.2 ** (event.angleDelta().y() / 120), event.position())
            event.accept()

    def pixel(self, point):
        delta = (point - self.bounds().topLeft()) / self.scale
        return (max(0, min(self.pixels[0], round(delta.x()))),
                max(0, min(self.pixels[1], round(delta.y()))))

    def selection_rect(self):
        l, t, r, b = self.box
        rect = QRectF(l * self.scale, t * self.scale, (r - l) * self.scale, (b - t) * self.scale)
        return rect.translated(self.bounds().topLeft())

    def select(self, box):
        self.box = box
        self.selectionChanged.emit()
        self.update()

    def set_ratio(self, ratio):
        self.ratio = ratio
        if ratio is None:
            return
        w, h = self.pixels
        width, height = max(1, min(w, round(h * ratio))), max(1, min(h, round(w / ratio)))
        if (width, height) == (w, h):
            # 原图比例下留出重新构图的空间，避免初始选区无法拖动。
            width, height = max(1, round(w * 0.8)), max(1, round(h * 0.8))
        x, y = (w - width) // 2, (h - height) // 2
        self.select((x, y, x + width, y + height))

    def corners(self):
        rect = self.selection_rect()
        return rect.topLeft(), rect.topRight(), rect.bottomRight(), rect.bottomLeft()

    def _hit(self, point):
        if self.box:
            for i, corner in enumerate(self.corners()):
                if (point - corner).manhattanLength() < 13:
                    return i
            if self.selection_rect().contains(point):
                return "move"
        return "new"

    def mousePressEvent(self, event):
        if self.bitmap.isNull():
            if event.button() == LEFT:
                self.activated.emit()
            return
        point = event.position()
        if event.button() == Qt.MouseButton.MiddleButton or (event.button() == LEFT and not self.crop_mode):
            self.drag = "pan", point, self.offset
            self.setCursor(Qt.CursorShape.ClosedHandCursor)
        elif event.button() == LEFT:
            hit = self._hit(point)
            if isinstance(hit, int):
                self.drag = "new", self.pixel(self.corners()[(hit + 2) % 4]), self.box
            elif hit == "move" or self.bounds().contains(point):
                self.drag = hit, self.pixel(point), self.box

    def mouseMoveEvent(self, event):
        point = event.position()
        if not self.drag:
            if self.crop_mode:
                self.setCursor({0: Qt.CursorShape.SizeFDiagCursor, 1: Qt.CursorShape.SizeBDiagCursor,
                                2: Qt.CursorShape.SizeFDiagCursor, 3: Qt.CursorShape.SizeBDiagCursor,
                                "move": Qt.CursorShape.SizeAllCursor}.get(self._hit(point), Qt.CursorShape.CrossCursor))
            return
        mode, start, box = self.drag
        if mode == "pan":
            self.offset = box + (point - start)
            self._constrain()
            return
        x, y = self.pixel(point)
        x0, y0 = start
        w, h = self.pixels
        if mode == "move":
            l, t, r, b = box
            dx, dy = max(-l, min(w - r, x - x0)), max(-t, min(h - b, y - y0))
            self.select((l + dx, t + dy, r + dx, b + dy))
            return
        if self.ratio and (x, y) != start:
            sx = 1 if x > x0 or (x == x0 and x0 < w) else -1
            sy = 1 if y > y0 or (y == y0 and y0 < h) else -1
            width = min(max(abs(x - x0), abs(y - y0) * self.ratio),
                        w - x0 if sx > 0 else x0, (h - y0 if sy > 0 else y0) * self.ratio)
            x, y = x0 + sx * round(width), y0 + sy * round(width / self.ratio)
        self.select((min(x0, x), min(y0, y), max(x0, x), max(y0, y)) if x0 != x and y0 != y else None)

    def mouseReleaseEvent(self, event):
        if self.drag:
            self.mouseMoveEvent(event)
            self.drag = None
            self.setCursor(Qt.CursorShape.CrossCursor if self.crop_mode else Qt.CursorShape.OpenHandCursor)

    def mouseDoubleClickEvent(self, event):
        self.drag = None
        if self.crop_mode and self.box:
            self.activated.emit()
        elif not self.bitmap.isNull():
            self.set_zoom(None)

    @staticmethod
    def _pill(painter, text, center, top):
        width = painter.fontMetrics().horizontalAdvance(text) + 24
        rect = QRectF(center - width / 2, top, width, 28)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(47, 41, 35, 225))
        painter.drawRoundedRect(rect, 7, 7)
        painter.setPen(Qt.GlobalColor.white)
        painter.drawText(rect, CENTER, text)

    def paintEvent(self, event):
        with QPainter(self) as p:
            p.fillRect(self.rect(), QColor("#F1EFE8"))
            p.setRenderHint(QPainter.RenderHint.Antialiasing)
            if self.bitmap.isNull():
                center = self.rect().center()
                icon("image", ACCENT).paint(p, center.x() - 29, center.y() - 72, 58, 58)
                p.setPen(QColor("#2E2A25"))
                font = self.font()
                font.setPixelSize(18)
                font.setBold(True)
                p.setFont(font)
                p.drawText(self.rect().translated(0, 12), CENTER, "点击这里打开图片")
                p.setFont(self.font())
                p.setPen(QColor("#6E6860"))
                p.drawText(self.rect().translated(0, 46), CENTER, "也可以拖入图片，一次拖入多张就能拼图")
                return
            rect = self.bounds()
            for i in range(1, 9):
                p.fillRect(rect.adjusted(-i, -i + 3, i, i + 3), QColor(57, 46, 34, 4))
            p.fillRect(rect, self.checkers)
            p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, self.scale < 4)
            p.drawImage(rect, self.bitmap)
            if self.crop_mode and self.box:
                crop = self.selection_rect()
                shade = QPainterPath()
                shade.addRect(rect)
                shade.addRect(crop)
                p.fillPath(shade, QColor(30, 26, 21, 148))
                p.setPen(QPen(QColor(255, 255, 255, 165), 1))
                for i in (1, 2):
                    x, y = crop.left() + crop.width() * i / 3, crop.top() + crop.height() * i / 3
                    p.drawLine(QPointF(x, crop.top()), QPointF(x, crop.bottom()))
                    p.drawLine(QPointF(crop.left(), y), QPointF(crop.right(), y))
                p.setPen(QPen(QColor("white"), 2))
                p.drawRect(crop)
                p.setBrush(QColor(ACCENT))
                for point in self.corners():
                    p.drawEllipse(point, 5.0, 5.0)
                l, t, r, b = self.box
                self._pill(p, dimensions((r - l, b - t)), max(90, min(self.width() - 90, crop.center().x())),
                           max(6, min(self.height() - 32, crop.top() - 38)))
            elif self.badge:
                self._pill(p, self.badge, self.width() / 2, 14)


# 内嵌线条图标，脚本可以独立运行。
PATHS = {
    "image": "M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2ZM3 17l6-6 4 4 3-3 5 5M16 7a1 1 0 1 0 .01 0",
    "folder": "M3 18V5h7l2 3h8v3M3 19l3-8h16l-3 8Z",
    "prev": "M15 5l-7 7 7 7", "next": "M9 5l7 7-7 7",
    "undo": "M9 4l-6 6 6 6M3 10h11q7 0 7 7v2", "redo": "M15 4l6 6-6 6m6-6H10q-7 0-7 7v2",
    "compare": "M12 2v20M8 5H3v14h5m8 0h5V5h-5M6 9v6m12-6v6",
    "save": "M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
    "调整": "M3 5h4m4 0h10M3 12h11m4 0h3M3 19h4m4 0h10M7 5a2 2 0 1 0 4 0 2 2 0 1 0-4 0M14 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0M7 19a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
    "裁剪": "M6 3v15h15M3 6h15v15M13 11l8-8m-5 0h5v5",
    "尺寸": "M4 10V4h6m4 16h6v-6M4 4l6 6m4 4 6 6M4 14v6h6m4-16h6v6",
    "滤镜": "M12 3a5.5 5.5 0 1 0 .01 0M8 10a5.5 5.5 0 1 0 .01 0M16 10a5.5 5.5 0 1 0 .01 0",
    "水印": "M3 21h18M4 18v-3q0-2 2-2h3q1-1-1-5a4.2 4.2 0 1 1 8 0q-2 4-1 5h3q2 0 2 2v3Z",
    "拼图": "M4 3h16q1 0 1 1v16q0 1-1 1H4q-1 0-1-1V4q0-1 1-1ZM12 3v18M12 12h9",
    "left": "M3 4v6h6M3 10a9 9 0 1 1 1 7", "right": "M21 4v6h-6m6 0a9 9 0 1 0-1 7",
    "horizontal": "M12 3v18M8 5v14H2ZM16 5v14h6Z", "vertical": "M3 12h18M5 8h14V2ZM5 16h14v6Z",
    "fit": "M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5", "check": "M4 12l5 5L20 6",
    "plus": "M5 12h14M12 5v14", "minus": "M5 12h14",
}


@lru_cache(maxsize=64)
def icon(name, color=ICON):
    result = QIcon()
    for mode, stroke in ((QIcon.Mode.Normal, color), (QIcon.Mode.Disabled, "#B2A89C")):
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{PATHS[name]}" '
               f'stroke="{stroke}" stroke-width="1.8" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>')
        pix = QPixmap(64, 64)
        pix.fill(Qt.GlobalColor.transparent)
        with QPainter(pix) as painter:
            QSvgRenderer(svg.encode()).render(painter)
        pix.setDevicePixelRatio(2)
        result.addPixmap(pix, mode)
    return result


STYLE = """
QWidget { color: #2E2A25; font-size: 13px; }
QWidget#shell, QDialog, QWidget#page, QScrollArea, QWidget#panel { background: #FAF9F5; }
QWidget#top { background: #FFFEFB; border-bottom: 1px solid #E1DCD2; }
QWidget#bottom, QWidget#footer { background: #FFFEFB; border-top: 1px solid #E1DCD2; }
QWidget#rail { background: #F8F5EF; border-right: 1px solid #E1DCD2; }
QWidget#panel { border-left: 1px solid #E1DCD2; }
QLabel#heading { font-size: 17px; font-weight: 600; }
QLabel#section { font-size: 14px; font-weight: 600; }
QLabel#dim { color: #6E6860; font-size: 12px; }
QLabel#metric { color: #9D4426; font-weight: 600; }
QLabel#logo { background: #FAEADE; border-radius: 10px; }
QLabel#note { background: #F3EFE6; color: #5D5349; padding: 12px; border-radius: 8px; }
QFrame#line { background: #E1DCD2; }
QPushButton, QToolButton { border: 1px solid transparent; border-radius: 8px; padding: 0 8px;
    background: transparent; min-height: 32px; color: #4D4740; }
QToolButton#tile { padding: 0 2px; }
QPushButton#outline, QToolButton#tile { border-color: #DAD3C8; background: #FFFEFB; }
QPushButton#link { color: #9D4426; }
QPushButton:hover, QToolButton:hover, QPushButton#outline:hover, QToolButton#tile:hover {
    background: #F3EEE6; border-color: #DAD3C8; }
QToolButton#railItem:checked, QToolButton#tile:checked {
    background: #FAEADE; color: #953F23; font-weight: 600; border-color: #DAA589; }
QToolButton#railItem:checked { border-color: transparent; }
QPushButton:pressed, QToolButton:pressed, QPushButton#outline:pressed, QToolButton#tile:pressed {
    background: #EDE4D9; }
QPushButton#primary { background: $accent; color: white; font-weight: 600; padding: 0 15px; min-height: 35px; }
QPushButton#primary:hover { background: #993D21; }
QPushButton#primary:pressed { background: #81331C; }
QPushButton#primary:disabled { color: #85786D; background: #EBE4DB; }
QPushButton:disabled, QToolButton:disabled, QLabel:disabled, QPushButton#link:disabled,
QLabel#metric:disabled, QToolButton#railItem:checked:disabled { color: #9E958B; }
QPushButton:focus, QPushButton#outline:focus, QToolButton#railItem:focus, QToolButton#tile:focus {
    border-color: $accent; }
QPushButton#primary:focus { border-color: #70301B; }
QComboBox, QLineEdit, QSpinBox, QListWidget { background: #FFFEFB; border-radius: 7px; border: 1px solid #DAD3C8;
    min-height: 32px; padding: 0 8px; selection-background-color: $accent; selection-color: white; }
QComboBox::drop-down { border: none; width: 25px; }
QSpinBox::up-button, QSpinBox::down-button { border: none; width: 20px; }
QComboBox:focus, QLineEdit:focus, QSpinBox:focus, QListWidget:focus { border-color: $accent; }
QComboBox QAbstractItemView { background: #FFFEFB; selection-background-color: #FAEADE; selection-color: #953F23; }
QListWidget::item { padding: 4px; border-radius: 5px; }
QListWidget::item:selected { color: #953F23; background: #FAEADE; }
QSlider::groove:horizontal { height: 4px; border-radius: 2px; background: #E4DDD3; }
QSlider::sub-page:horizontal { background: $accent; border-radius: 2px; }
QSlider::handle:horizontal { background: #FFFEFB; border: 2px solid $accent; width: 11px; margin: -5px 0; border-radius: 7px; }
QSlider::handle:horizontal:hover, QSlider::handle:horizontal:focus { background: #F7D8C6; }
QSlider::sub-page:horizontal:disabled { background: #D6CDC1; }
QSlider::handle:horizontal:disabled { border-color: #C5BBAE; }
QScrollBar:vertical { background: transparent; width: 7px; }
QScrollBar::handle:vertical { background: #D4CBBD; min-height: 25px; border-radius: 3px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QToolTip { color: white; background: #39332D; padding: 5px; border: none; }
""".replace("$accent", ACCENT)


def label(text="", style=""):
    widget = QLabel(text)
    widget.setTextFormat(Qt.TextFormat.PlainText)
    widget.setObjectName(style)
    widget.setWordWrap(style == "note")
    return widget


def button(text, slot=None, glyph="", style="", tip=""):
    widget = QPushButton(text)
    widget.setObjectName(style)
    widget.setCursor(Qt.CursorShape.PointingHandCursor)
    if slot:
        widget.clicked.connect(slot)
    if glyph:
        widget.setIcon(icon(glyph, "white" if style == "primary" else ICON))
        widget.setIconSize(QSize(18, 18))
    if not text:
        widget.setFixedWidth(34)
    if tip:
        widget.setToolTip(tip)
        widget.setAccessibleName(tip)
    return widget


def tile(text, glyph="", style="tile"):
    widget = QToolButton()
    widget.setText(text)
    widget.setObjectName(style)
    widget.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextUnderIcon)
    widget.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
    widget.setFixedHeight(60)
    widget.setCursor(Qt.CursorShape.PointingHandCursor)
    if glyph:
        widget.setIcon(icon(glyph))
        widget.setIconSize(QSize(22, 22))
    return widget


def row(layout, *items):
    line = QHBoxLayout()
    line.setSpacing(8)
    for item in items:
        if item is None:
            line.addStretch()
        elif isinstance(item, str):
            line.addWidget(label(item))
        else:
            line.addWidget(item)
    layout.addLayout(line)
    return line


def separator(vertical=False):
    line = QFrame()
    line.setObjectName("line")
    if vertical:
        line.setFixedSize(1, 22)
    else:
        line.setFixedHeight(1)
    return line


def chevron(widget, center, direction):
    with QPainter(widget) as painter:
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        pen = QPen(QColor("#746A5F"), 1.5)
        pen.setCapStyle(Qt.PenCapStyle.RoundCap)
        painter.setPen(pen)
        x = widget.width() - 13
        painter.drawLine(x - 3, center - direction, x, center + 2 * direction)
        painter.drawLine(x, center + 2 * direction, x + 3, center - direction)


class Choice(QComboBox):
    def paintEvent(self, event):
        super().paintEvent(event)
        chevron(self, self.height() // 2, 1)


class Number(QSpinBox):
    def paintEvent(self, event):
        super().paintEvent(event)
        chevron(self, self.height() // 2 - 6, -1)
        chevron(self, self.height() // 2 + 6, 1)


def combo(items, index=0):
    widget = Choice()
    widget.addItems(items)
    widget.setCurrentIndex(index)
    widget.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
    return widget


def spin(low=1, high=MAX_SIDE, value=1, suffix=" px"):
    widget = Number()
    widget.setRange(low, high)
    widget.setValue(value)
    widget.setSuffix(suffix)
    widget.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
    return widget


def slider(layout, name, minimum, maximum, value, suffix="", slot=None):
    control = QSlider(Qt.Orientation.Horizontal)
    control.setRange(minimum, maximum)
    control.setAccessibleName(name)
    control.setFixedHeight(20)
    control.setValue(value)
    number = label(style="metric")

    def display(n):
        number.setText(("+" if minimum < 0 < n else "") + str(n) + suffix)

    display(value)
    control.valueChanged.connect(display)
    if slot:
        control.valueChanged.connect(slot)
    group = QVBoxLayout()
    group.setSpacing(4)
    row(group, name, None, number)
    group.addWidget(control)
    layout.addLayout(group)
    return control


class ColorButton(QPushButton):
    changed = Signal()

    def __init__(self, color):
        super().__init__()
        self.setObjectName("outline")
        self.set_color(color)
        self.clicked.connect(self.choose)

    def set_color(self, color):
        self.color = color
        self.setText(color.upper())
        pix = QPixmap(16, 16)
        pix.fill(QColor(color))
        with QPainter(pix) as p:
            p.setPen(QColor("#CFC5B7"))
            p.drawRect(0, 0, 15, 15)
        self.setIcon(QIcon(pix))
        self.changed.emit()

    def choose(self):
        color = QColorDialog.getColor(QColor(self.color), self, "选择颜色")
        if color.isValid():
            self.set_color(color.name())


class ExportDialog(QDialog):
    def __init__(self, parent, source: Path, size: Size):
        super().__init__(parent)
        self.setWindowTitle(f"{APP_NAME} · 保存副本")
        self.setFixedWidth(438)
        self.source = source
        self.folder = source.parent
        layout = QVBoxLayout(self)
        layout.setContentsMargins(24, 22, 24, 22)
        layout.setSpacing(15)
        row(layout, label("保存图片副本", "heading"), None, label(dimensions(size), "dim"))
        self.name = QLineEdit(suggested_path(source).stem)
        self.name.setPlaceholderText("输入文件名")
        self.name.setToolTip("只需填写名称，右侧选择图片格式")
        self.ext = combo([f"{v}  ({k})" for k, v in FORMATS.items()])
        self.ext.setFixedWidth(135)
        row(layout, self.name, self.ext)
        self.location = QLineEdit(str(self.folder))
        self.location.setReadOnly(True)
        self.location.setCursorPosition(len(str(self.folder)))
        row(layout, self.location, button("更换文件夹", self.browse, "folder", "outline"))
        self.quality_row = QWidget()
        quality_layout = QVBoxLayout(self.quality_row)
        quality_layout.setContentsMargins(0, 0, 0, 0)
        self.quality = slider(quality_layout, "图片质量", 1, 100, 95, "%")
        layout.addWidget(self.quality_row)
        self.note = label(style="note")
        layout.addWidget(self.note)
        self.error = label()
        self.error.setStyleSheet("color: #A53525")
        self.error.setWordWrap(True)
        self.error.hide()
        layout.addWidget(self.error)
        save = button("保存副本", self.accept, "save", "primary")
        save.setDefault(True)
        row(layout, None, button("取消", self.reject), save)
        self.ext.currentIndexChanged.connect(self.update_options)
        self.update_options()
        self.name.selectAll()

    @property
    def extension(self):
        return list(FORMATS)[self.ext.currentIndex()]

    @property
    def target(self):
        return self.folder / (self.name.text().strip() + self.extension)

    def update_options(self):
        self.quality_row.setVisible(self.extension in (".jpg", ".webp"))
        message = {".jpg": "透明区域将填充为白色。", ".bmp": "透明区域将填充为白色。",
                   ".webp": "保留透明度，质量 100% 时使用无损压缩。"}.get(self.extension, "无损保存，保留透明度。")
        self.note.setText(message + "\n不会覆盖原图或其他已有文件。")
        self.adjustSize()

    def browse(self):
        directory = QFileDialog.getExistingDirectory(self, "保存到文件夹", str(self.folder))
        if directory:
            self.folder = Path(directory)
            self.location.setText(directory)

    def accept(self):
        name = self.name.text().strip()
        if not name or re.search(r'[\\/:*?"<>|]', name) or name.endswith("."):
            error = "请填写有效的文件名，格式请在右侧选择。"
        elif self.target == self.source or self.target.exists() or self.target.is_symlink():
            error = "该名称已被使用，请换一个文件名。"
        else:
            super().accept()
            return
        self.error.setText(error)
        self.error.show()
        self.name.setFocus()


class ImageEditor(QWidget):
    def __init__(self, path: Path | None = None):
        super().__init__()
        ensure_fonts()
        self.setObjectName("shell")
        self.setStyleSheet(STYLE)
        self.setWindowIcon(icon("image", ACCENT))
        self.setWindowTitle(f"{APP_NAME} · 图片编辑")
        self.setMinimumSize(900, 610)
        self.resize(1200, 780)
        self.setAcceptDrops(True)
        self.doc: Document | None = None
        self.files = []
        self.tool = "调整"
        self.resetting = True
        self.comparing = False
        self.preview_base = None
        self.logo_image = None
        self.preview_timer = QTimer(self, singleShot=True, interval=70)
        self.preview_timer.timeout.connect(self.preview)
        self.message_timer = QTimer(self, singleShot=True, interval=3400)
        self.message_timer.timeout.connect(self._status)
        self.canvas = Canvas()
        self.canvas.activated.connect(self._activate)
        self.canvas.selectionChanged.connect(self._selection)
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)
        root.addWidget(self._toolbar())
        body = QHBoxLayout()
        body.setSpacing(0)
        root.addLayout(body, 1)
        self.rail = self._rail()
        body.addWidget(self.rail)
        center = QVBoxLayout()
        center.setSpacing(0)
        center.addWidget(self.canvas, 1)
        self.bottom = self._bottom()
        center.addWidget(self.bottom)
        body.addLayout(center, 1)
        self.panel = self._panel()
        body.addWidget(self.panel)
        for sequence, slot in {
            "Ctrl+O": self.choose_file, "Ctrl+S": self.export, "Ctrl+Shift+S": self.export,
            "Ctrl+Z": self.undo, "Ctrl+Y": self.redo, "Ctrl+Shift+Z": self.redo,
            "Ctrl+0": self.fit_button.click, "Ctrl+1": self.actual_button.click,
            "Ctrl+=": self.zoom_in.click, "Ctrl++": self.zoom_in.click, "Ctrl+-": self.zoom_out.click,
            "PgUp": self.previous.click, "PgDown": self.following.click,
            "Esc": self.cancel, "Return": self.apply, "Enter": self.apply,
        }.items():
            QShortcut(QKeySequence(sequence), self).activated.connect(slot)
        self.resetting = False
        self._sync()
        if path is not None:
            self.open_path(path)

    def _toolbar(self):
        top = QWidget(objectName="top")
        bar = QHBoxLayout(top)
        bar.setContentsMargins(18, 12, 18, 12)
        bar.setSpacing(6)
        logo = label(style="logo")
        logo.setFixedSize(36, 36)
        logo.setAlignment(CENTER)
        logo.setPixmap(icon("image", ACCENT).pixmap(24, 24))
        bar.addWidget(logo)
        bar.addSpacing(3)
        brand = QVBoxLayout()
        brand.setSpacing(0)
        brand.addWidget(label(APP_NAME, "heading"))
        brand.addWidget(label("图片编辑", "dim"))
        bar.addLayout(brand)
        bar.addSpacing(12)
        bar.addWidget(button("打开图片", self.choose_file, "folder", "outline", "打开本地图片  Ctrl+O"))
        bar.addSpacing(4)
        self.previous = button("", lambda: self.navigate(-1), "prev", tip="上一张  ← / PgUp")
        self.following = button("", lambda: self.navigate(1), "next", tip="下一张  → / PgDown")
        self.counter = label("0 / 0", "dim")
        self.filename = label()
        self.filename.setAlignment(CENTER)
        self.filename.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        self.back = button("", self.undo, "undo", tip="撤销  Ctrl+Z")
        self.forward = button("", self.redo, "redo", tip="重做  Ctrl+Y")
        self.compare = button("按住看原图", glyph="compare", tip="按住看原图，松开看编辑效果")
        self.compare.pressed.connect(lambda: self._compare(True))
        self.compare.released.connect(lambda: self._compare(False))
        self.save = button("保存副本", self.export, "save", "primary", "另存为新图片，原图不变  Ctrl+S")
        for widget in (self.previous, self.counter, self.following, separator(True), self.filename,
                       self.back, self.forward, separator(True), self.compare, self.save):
            bar.addWidget(widget, int(widget is self.filename))
        return top

    def _rail(self):
        rail = QWidget(objectName="rail")
        rail.setFixedWidth(80)
        layout = QVBoxLayout(rail)
        layout.setContentsMargins(9, 15, 9, 15)
        layout.setSpacing(7)
        self.tabs = QButtonGroup(rail)
        for index, name in enumerate(TOOLS):
            tab = tile(name, name, "railItem")
            tab.setFixedHeight(64)
            tab.setCheckable(True)
            tab.setChecked(index == 0)
            if index == 0:
                tab.setIcon(icon(name, ACCENT))
            self.tabs.addButton(tab, index)
            layout.addWidget(tab)
        self.tabs.idClicked.connect(self.switch)
        layout.addStretch()
        return rail

    def _bottom(self):
        bottom = QWidget(objectName="bottom")
        bar = QHBoxLayout(bottom)
        bar.setContentsMargins(16, 8, 12, 8)
        bar.setSpacing(3)
        self.info = label(style="dim")
        self.info.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        bar.addWidget(self.info, 1)
        self.percent = label()
        self.percent.setFixedWidth(59)
        self.percent.setAlignment(CENTER)
        self.canvas.zoomChanged.connect(self._zoom_label)
        self.zoom_out = button("", lambda: self.canvas.set_zoom(self.canvas.scale / 1.25), "minus", tip="缩小  Ctrl+−")
        self.zoom_in = button("", lambda: self.canvas.set_zoom(self.canvas.scale * 1.25), "plus", tip="放大  Ctrl++")
        self.actual_button = button("1:1", lambda: self.canvas.set_zoom(1), tip="按实际大小显示  Ctrl+1")
        self.fit_button = button("适应窗口", lambda: self.canvas.set_zoom(None), "fit", tip="显示整张图片  Ctrl+0")
        for widget in (self.zoom_out, self.percent, self.zoom_in, separator(True), self.actual_button, self.fit_button):
            bar.addWidget(widget)
        return bottom

    def _panel(self):
        panel = QWidget(objectName="panel")
        panel.setFixedWidth(302)
        layout = QVBoxLayout(panel)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(0)
        self.stack = QStackedWidget()
        layout.addWidget(self.stack, 1)
        for title, build in (("基础调整", self._adjust_page), ("裁剪图片", self._crop_page),
                             ("调整尺寸", self._size_page), ("滤镜效果", self._filter_page),
                             ("添加水印", self._watermark_page), ("拼图", self._collage_page)):
            scroll = QScrollArea()
            scroll.setWidgetResizable(True)
            scroll.setFrameShape(QFrame.Shape.NoFrame)
            scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
            page = QWidget(objectName="page")
            form = QVBoxLayout(page)
            form.setContentsMargins(20, 18, 20, 12)
            form.setSpacing(12)
            form.addWidget(label(title, "heading"))
            build(form)
            form.addStretch()
            scroll.setWidget(page)
            self.stack.addWidget(scroll)
        footer = QWidget(objectName="footer")
        controls = QVBoxLayout(footer)
        controls.setContentsMargins(18, 12, 18, 16)
        self.hint = label(style="dim")
        self.hint.setAlignment(CENTER)
        self.hint.setWordWrap(True)
        controls.addWidget(self.hint)
        self.cancel_button = button("取消", self.cancel, style="outline", tip="放弃这一步的修改  Esc")
        self.cancel_button.setFixedWidth(80)
        self.apply_button = button("确认调整", self.apply, "check", "primary", "确认这一步的修改  Enter")
        row(controls, self.cancel_button, self.apply_button)
        layout.addWidget(footer)
        return panel

    def _adjust_page(self, form):
        form.addWidget(label("旋转与翻转", "section"))
        buttons = []
        for name, glyph, method, tip in (
            ("左转", "left", Image.Transpose.ROTATE_90, "向左旋转 90°"),
            ("右转", "right", Image.Transpose.ROTATE_270, "向右旋转 90°"),
            ("水平", "horizontal", Image.Transpose.FLIP_LEFT_RIGHT, "左右翻转"),
            ("垂直", "vertical", Image.Transpose.FLIP_TOP_BOTTOM, "上下翻转"),
        ):
            item = tile(name, glyph)
            item.setToolTip(tip)
            item.clicked.connect(lambda checked=False, op=method, text=name: self.transform(op, text))
            buttons.append(item)
        row(form, *buttons)
        form.addWidget(separator())
        self.restore = button("还原原图", self.restore_original, style="link", tip="恢复打开时的图片，可撤销")
        row(form, label("色彩调整", "section"), None, self.restore)
        self.adjustments = [slider(form, name, -100, 100, 0, slot=self.changed)
                            for name in ("亮度", "对比度", "饱和度", "色温")]
        form.addWidget(label("用滚轮缩放，放大后拖动查看细节。", "note"))

    def _crop_page(self, form):
        form.addWidget(label("在图片上按住鼠标左键拖出选框。裁剪后只保留框内的部分。", "note"))
        form.addWidget(label("裁剪比例", "section"))
        self.ratios = combo(["自由裁剪", "原图比例", "1 : 1", "4 : 3", "3 : 4", "16 : 9", "9 : 16", "3 : 2", "2 : 3"])
        self.ratios.currentIndexChanged.connect(self._ratio)
        form.addWidget(self.ratios)
        form.addWidget(separator())
        self.crop_size = label("尚未框选", "metric")
        self.crop_origin = label(style="dim")
        row(form, "裁剪后尺寸", None, self.crop_size)
        row(form, "左上角位置", None, self.crop_origin)
        form.addWidget(button("清除选框", lambda: self.canvas.select(None), style="outline",
                              tip="移除选框，保留当前图片和裁剪比例"))
        form.addWidget(label("在框内拖动可移动选框。\n拖动四角可调整大小。\n"
                             "按住鼠标中键可拖动整张图片。\n\n双击框内或按 Enter 确认裁剪。", "note"))

    def _size_page(self, form):
        self.original_size = label(style="metric")
        row(form, "当前尺寸", None, self.original_size)
        self.wide, self.high = spin(), spin()
        row(form, "宽度", self.wide)
        row(form, "高度", self.high)
        self.lock = QCheckBox("保持宽高比例，避免图片变形")
        self.lock.setChecked(True)
        self.wide.valueChanged.connect(lambda: self._resize_from(True))
        self.high.valueChanged.connect(lambda: self._resize_from(False))
        self.lock.toggled.connect(lambda: self._resize_from(True))
        form.addWidget(self.lock)
        form.addWidget(separator())
        form.addWidget(label("快捷缩放", "section"))
        row(form, *(button(f"{n}%", lambda checked=False, v=n: self._scale_size(v / 100), style="outline")
                    for n in (25, 50, 150, 200)))
        form.addWidget(label("百分比按当前图片尺寸计算。滚轮缩放不改变保存尺寸。", "note"))

    def _filter_page(self, form):
        self.filters = QButtonGroup(self)
        grid = QGridLayout()
        grid.setSpacing(7)
        for i, name in enumerate(FILTERS):
            item = tile(name)
            item.setFixedHeight(82)
            item.setIconSize(QSize(66, 44))
            item.setCheckable(True)
            item.setChecked(i == 0)
            self.filters.addButton(item, i)
            grid.addWidget(item, i // 3, i % 3)
        self.filters.idClicked.connect(self.changed)
        form.addLayout(grid)
        self.intensity = slider(form, "滤镜强度", 0, 100, 100, "%", self.changed)

    def _watermark_page(self, form):
        self.kind = combo(["文字水印", "图片水印"])
        form.addWidget(self.kind)
        self.watermark_pages = QStackedWidget()
        for is_text in (True, False):
            page = QWidget()
            layout = QVBoxLayout(page)
            layout.setContentsMargins(0, 0, 0, 0)
            layout.setSpacing(10)
            if is_text:
                self.text = QLineEdit()
                self.text.setMaxLength(80)
                self.text.setPlaceholderText("输入署名或水印文字")
                self.text.textChanged.connect(self.changed)
                layout.addWidget(self.text)
                self.font_size = spin(4, 512, 48)
                self.font_size.valueChanged.connect(self.changed)
                self.ink = ColorButton("#ffffff")
                self.ink.changed.connect(self.changed)
                row(layout, "字号", self.font_size, self.ink)
            else:
                self.logo_button = button("选择水印图片", self.choose_logo, "folder", "outline")
                layout.addWidget(self.logo_button)
                self.logo_scale = slider(layout, "水印宽度占图片的比例", 1, 100, 25, "%", self.changed)
            self.watermark_pages.addWidget(page)
        self.watermark_pages.setFixedHeight(100)
        form.addWidget(self.watermark_pages)
        self.kind.currentIndexChanged.connect(self.watermark_pages.setCurrentIndex)
        self.kind.currentIndexChanged.connect(self.changed)
        form.addWidget(separator())
        self.position = combo(POSITIONS, 8)
        self.position.currentIndexChanged.connect(self.changed)
        self.margin = spin(0, 4096, 20)
        self.margin.valueChanged.connect(self.changed)
        row(form, "位置", self.position)
        row(form, "边距", self.margin)
        self.opacity = slider(form, "不透明度", 1, 100, 80, "%", self.changed)
        form.addWidget(label("水印过大时会自动缩小。使用透明背景的 PNG 图片可以避免白底。", "note"))

    def _collage_page(self, form):
        self.tiles = QListWidget()
        self.tiles.setIconSize(QSize(33, 30))
        self.tiles.setFixedHeight(124)
        self.tiles.setDragDropMode(QAbstractItemView.DragDropMode.InternalMove)
        self.tiles.model().rowsMoved.connect(self.changed)
        self.thumbs = {}
        self.add_button = button("添加图片", self.choose_tiles, "plus", "outline")
        self.remove_button = button("移除", self.remove_tile, "minus", "outline")
        row(form, self.add_button, self.remove_button)
        form.addWidget(self.tiles)
        form.addWidget(label("拖动图片可排序，含当前图片最多 9 张。", "dim"))
        self.layout_type = combo(LAYOUTS)
        self.tile_fit = combo(["铺满格子，裁掉多余部分", "完整显示"])
        self.aspect = combo(["1 : 1", "4 : 3", "3 : 4", "16 : 9", "9 : 16", "3 : 1", "1 : 3"])
        for name, field in (("布局", self.layout_type), ("填充", self.tile_fit), ("比例", self.aspect)):
            field.currentIndexChanged.connect(self.changed)
            row(form, name, field)
        self.long_edge = spin(128, 6000, 1800)
        self.gutter = spin(0, 100, 12)
        self.paper = ColorButton("#ffffff")
        self.paper.changed.connect(self.changed)
        self.long_edge.valueChanged.connect(self.changed)
        self.gutter.valueChanged.connect(self.changed)
        row(form, "长边", self.long_edge)
        row(form, "间距", self.gutter, self.paper)

    def _zoom_label(self, scale):
        if not self.doc:
            self.percent.setText("—")
            return
        self.percent.setText(f"{scale:.1%}" if scale < 0.1 else f"{scale:.0%}")
        self.fit_button.setStyleSheet(f"color: {ACCENT}" if self.canvas.zoom is None else "")

    def _status(self):
        if self.doc:
            detail = self.doc.path.suffix[1:].upper()
            if self.doc.original.info.get("first_frame"):
                detail += " · 只编辑第一帧"
            self.info.setText(f"{detail}    {dimensions(self._output_size())}")
            self.info.setToolTip(self.info.text())

    def _message(self, text):
        self.info.setText(self.info.fontMetrics().elidedText(text, Qt.TextElideMode.ElideMiddle, self.info.width()))
        self.info.setToolTip(text)
        self.message_timer.start()

    def _title(self):
        if self.doc:
            name = self.doc.path.name + ("  •" if self.doc.dirty or self.pending() else "")
            self.setWindowTitle(f"{APP_NAME} · 图片编辑 · {name}")
            self.filename.setText(self.filename.fontMetrics().elidedText(
                name, Qt.TextElideMode.ElideMiddle, max(10, self.filename.width() - 10)))
            self.filename.setToolTip(str(self.doc.path))

    def resizeEvent(self, event):
        self._title()

    def _sync(self):
        ready = self.doc is not None
        for widget in (self.panel, self.rail, self.bottom, self.save):
            widget.setEnabled(ready)
        self.previous.setEnabled(len(self.files) > 1)
        self.following.setEnabled(len(self.files) > 1)
        draft = self.pending()
        self.back.setEnabled(ready and (draft or self.doc.index > 0))
        self.forward.setEnabled(ready and not draft and self.doc.index + 1 < len(self.doc.frames))
        self.restore.setEnabled(ready and (draft or self.doc.image is not self.doc.original))
        self.compare.setEnabled(self.restore.isEnabled())
        self.cancel_button.setEnabled(draft)
        self.apply_button.setEnabled(draft)
        self.apply_button.setText("确认" + self.tool)
        self.hint.setText("切换工具或保存时会自动应用这一步" if draft else "保存副本时会保留原图")
        self.add_button.setEnabled(self.tiles.count() < MAX_TILES)
        self.remove_button.setEnabled(self.tiles.count() > 1)
        if ready:
            self.back.setToolTip("取消预览  Ctrl+Z" if draft else f"撤销{self.doc.frames[self.doc.index].action}  Ctrl+Z")
            self._title()
            self._status()

    def _activate(self):
        if self.doc:
            self.apply()
        else:
            self.choose_file()

    def _ask_leave(self):
        if not self.doc or not (self.doc.dirty or self.pending()):
            return True
        box = QMessageBox(self)
        box.setWindowTitle("未保存的修改")
        box.setTextFormat(Qt.TextFormat.PlainText)
        box.setText(f"要保存对「{self.doc.path.name}」的修改吗？")
        box.setInformativeText("选择「另存为」可以保存一份新图片。放弃修改不会影响原图。")
        save = box.addButton("另存为", QMessageBox.ButtonRole.AcceptRole)
        discard = box.addButton("放弃修改", QMessageBox.ButtonRole.DestructiveRole)
        cancel = box.addButton("取消", QMessageBox.ButtonRole.RejectRole)
        box.setDefaultButton(save)
        box.setEscapeButton(cancel)
        box.exec()
        return box.clickedButton() == discard or (box.clickedButton() == save and self.export())

    def closeEvent(self, event):
        if self._ask_leave():
            self.preview_timer.stop()
            self.message_timer.stop()
            event.accept()
        else:
            event.ignore()

    def choose_file(self):
        names, _ = QFileDialog.getOpenFileNames(self, "打开图片 · 多选可拼图", self._directory(), OPEN_FILTER)
        if names:
            self.open_many([Path(n) for n in names])

    def _directory(self):
        return str(self.doc.path.parent) if self.doc else ""

    def open_path(self, path):
        path = Path(path).absolute()
        try:
            new = Document(path)
        except Exception as error:
            QMessageBox.warning(self, "无法打开图片", str(error))
            return False
        if not self._ask_leave():
            return False
        self._load(new, siblings(path))
        return True

    def _load(self, doc, files):
        self.doc, self.files = doc, files
        self.counter.setText(f"{self.files.index(doc.path) + 1} / {len(files)}")
        self._set_tab(0)
        self._refresh(fit=True)
        self.canvas.setFocus()

    def navigate(self, step):
        if len(self.files) < 2:
            return
        index = self.files.index(self.doc.path)
        for i in range(1, len(self.files)):
            path = self.files[(index + step * i) % len(self.files)]
            try:
                new = Document(path)
            except (OSError, ValueError, Image.DecompressionBombError):
                continue
            if self._ask_leave():
                self._load(new, self.files)
                if i > 1:
                    self._message(f"已跳过 {i - 1} 张无法读取的图片")
            return
        self._message("同目录下没有其他可读取的图片")

    def keyPressEvent(self, event):
        if event.key() in (Qt.Key.Key_Left, Qt.Key.Key_Right):
            self.navigate(1 if event.key() == Qt.Key.Key_Right else -1)
        else:
            super().keyPressEvent(event)

    def open_many(self, paths):
        if paths and self.open_path(paths[0]) and len(paths) > 1:
            self.switch(TOOLS.index("拼图"))
            self.add_tiles(paths[1:])

    def dragEnterEvent(self, event):
        if any(url.isLocalFile() for url in event.mimeData().urls()):
            event.acceptProposedAction()

    def dropEvent(self, event):
        paths = [Path(url.toLocalFile()) for url in event.mimeData().urls() if url.isLocalFile()]
        if paths:
            event.acceptProposedAction()
            if self.tool == "拼图" and self.doc:
                self.add_tiles(paths)
            else:
                self.open_many(paths)

    def _set_tab(self, index):
        self.tabs.button(TOOLS.index(self.tool)).setIcon(icon(self.tool))
        if self.tool == "水印":
            self.logo_image = None
        if self.tool == "拼图":
            self.thumbs.clear()
        self.tool = TOOLS[index]
        self.tabs.button(index).setChecked(True)
        self.tabs.button(index).setIcon(icon(self.tool, ACCENT))
        self.stack.setCurrentIndex(index)
        self.canvas.crop_mode = self.tool == "裁剪"

    def switch(self, index):
        if not self.doc or index == TOOLS.index(self.tool):
            return
        if not self.apply():
            self.tabs.button(TOOLS.index(self.tool)).setChecked(True)
            return
        self._set_tab(index)
        self._refresh()
        self.canvas.setFocus()

    def _refresh(self, fit=False):
        """切换工具、撤销或提交之后，统一从已提交的像素初始化预览。"""
        self.preview_timer.stop()
        self.comparing = False
        self.canvas.crop_mode = self.tool == "裁剪"
        self.preview_base = None
        self.resetting = True
        image = self.doc.image
        self.canvas.box = None
        self.canvas.ratio = None
        self.canvas.display(image, fit=fit)
        if self.tool == "调整":
            for field in self.adjustments:
                field.setValue(0)
        elif self.tool == "裁剪":
            self.ratios.setCurrentIndex(0)
            self._selection()
        elif self.tool == "尺寸":
            self.wide.setValue(image.width)
            self.high.setValue(image.height)
            self.original_size.setText(dimensions(image.size))
        elif self.tool == "滤镜":
            thumb = ImageOps.fit(image, (132, 88), LANCZOS)
            for i, name in enumerate(FILTERS):
                pix = QPixmap.fromImage(qimage(apply_filter(thumb, name)))
                self.filters.button(i).setIcon(QIcon(pix))
            self.filters.button(0).setChecked(True)
            self.intensity.setValue(100)
        elif self.tool == "水印":
            self.text.clear()
            self.font_size.setValue(max(6, min(image.size) // 14))
            self.margin.setValue(min(image.size) // 30)
            self.logo_image = None
            self.logo_button.setText("选择水印图片")
        elif self.tool == "拼图":
            self.tiles.clear()
            self.thumbs.clear()
            self._tile_item(None, image)
        self.resetting = False
        self._sync()

    def _selection(self):
        if self.canvas.box:
            x, y, r, b = self.canvas.box
            self.crop_size.setText(dimensions((r - x, b - y)))
            self.crop_origin.setText(f"距左 {x}   距上 {y} 像素")
        else:
            self.crop_size.setText("尚未框选")
            self.crop_origin.setText("—")
        self.changed()

    def _ratio(self, index):
        if not self.resetting:
            w, h = self.doc.image.size
            self.canvas.set_ratio([None, w / h, 1, 4/3, 3/4, 16/9, 9/16, 3/2, 2/3][index])

    def _resize_from(self, width):
        if self.resetting or not self.doc:
            return
        if self.lock.isChecked():
            w, h = self.doc.image.size
            self._scale_size(self.wide.value() / w if width else self.high.value() / h)
        else:
            self.changed()

    def _scale_size(self, factor):
        w, h = self.doc.image.size
        factor = min(factor, MAX_SIDE / max(w, h))
        self.resetting = True
        self.wide.setValue(round(w * factor))
        self.high.setValue(round(h * factor))
        self.resetting = False
        self.changed()

    def choose_logo(self):
        name, _ = QFileDialog.getOpenFileName(self, "选择图片水印", self._directory(), OPEN_FILTER)
        if name:
            try:
                self.logo_image = read_image(Path(name))
            except Exception as error:
                QMessageBox.warning(self, "无法添加水印", str(error))
                return
            self.logo_button.setText(self.fontMetrics().elidedText(Path(name).name, Qt.TextElideMode.ElideMiddle, 184))
            self.changed()

    def choose_tiles(self):
        names, _ = QFileDialog.getOpenFileNames(self, "添加拼图素材", self._directory(), OPEN_FILTER)
        self.add_tiles([Path(name) for name in names])

    def _tile_item(self, path, image):
        pix = QPixmap.fromImage(qimage(ImageOps.fit(image, (66, 60), LANCZOS)))
        item = QListWidgetItem(QIcon(pix), path.name if path else "当前图片", self.tiles)
        item.setData(Qt.ItemDataRole.UserRole, str(path) if path else "")
        item.setToolTip(str(path) if path else "当前编辑结果")
        self.tiles.setCurrentItem(item)

    def add_tiles(self, paths):
        errors = []
        for path in paths:
            if self.tiles.count() >= MAX_TILES:
                errors.append(f"一次最多拼接 {MAX_TILES} 张图片。")
                break
            try:
                thumb = read_image(path, 800)
            except Exception as error:
                errors.append(str(error))
                continue
            self.thumbs[str(path)] = thumb
            self._tile_item(path, thumb)
        self.changed()
        if errors:
            QMessageBox.warning(self, "部分图片未添加", "\n".join(errors[:3]))

    def remove_tile(self):
        item = self.tiles.currentItem()
        if item and item.data(Qt.ItemDataRole.UserRole):
            path = item.data(Qt.ItemDataRole.UserRole)
            self.tiles.takeItem(self.tiles.currentRow())
            if not any(self.tiles.item(i).data(Qt.ItemDataRole.UserRole) == path for i in range(self.tiles.count())):
                self.thumbs.pop(path, None)
            self.changed()
        else:
            self._message("请选择要移除的素材，当前图片需要保留")

    def _output_size(self):
        if self.tool == "尺寸":
            return self.wide.value(), self.high.value()
        if self.tool == "拼图" and self.tiles.count() > 1:
            w, h = map(int, self.aspect.currentText().split(":"))
            k = self.long_edge.value() / max(w, h)
            return round(w * k), round(h * k)
        if self.tool == "裁剪" and self.canvas.box:
            l, t, r, b = self.canvas.box
            return r - l, b - t
        return self.doc.image.size

    def pending(self):
        if not self.doc:
            return False
        if self.tool == "调整":
            return any(field.value() for field in self.adjustments)
        if self.tool == "裁剪":
            return self.canvas.box is not None
        if self.tool == "尺寸":
            return self._output_size() != self.doc.image.size
        if self.tool == "滤镜":
            return self.filters.checkedId() > 0 and self.intensity.value() > 0
        if self.tool == "水印":
            return bool(self.text.text().strip()) if self.kind.currentIndex() == 0 else self.logo_image is not None
        return self.tiles.count() > 1

    def changed(self, *_):
        if not self.resetting and self.doc:
            self._sync()
            if self.tool != "裁剪":
                self.preview_timer.start()

    def _render(self, preview: bool):
        source = self.doc.image
        size = self._output_size()
        check_size(size)
        if self.tool == "裁剪":
            return source.crop(self.canvas.box)
        target = scaled_size(size, PREVIEW_SIDE) if preview else size
        factor = max(target) / max(size)
        if self.tool == "尺寸":
            return source.resize(target, LANCZOS)
        image = source
        if preview and max(source.size) > PREVIEW_SIDE:
            if self.preview_base is None:
                self.preview_base = source.resize(scaled_size(source.size, PREVIEW_SIDE), LANCZOS)
            image = self.preview_base
        if self.tool == "调整":
            return adjust(image, *(field.value() for field in self.adjustments))
        if self.tool == "滤镜":
            return apply_filter(image, FILTERS[self.filters.checkedId()], self.intensity.value())
        if self.tool == "水印":
            if self.kind.currentIndex() == 0:
                stamp = text_stamp(self.text.text(), self.font_size.value(), self.ink.color)
                width = max(1, round(stamp.width * factor))
            else:
                stamp = self.logo_image
                width = max(1, round(image.width * self.logo_scale.value() / 100))
            return watermark(image, stamp, self.position.currentIndex(), self.opacity.value(),
                             round(self.margin.value() * factor), width)
        sources = []
        for i in range(self.tiles.count()):
            path = self.tiles.item(i).data(Qt.ItemDataRole.UserRole)
            sources.append((self.thumbs[path] if preview else Path(path)) if path else image)
        return collage(sources, self.layout_type.currentText(), target, round(self.gutter.value() * factor),
                       self.paper.color, self.tile_fit.currentIndex() == 0)

    def preview(self):
        if not self.doc or self.comparing or self.tool == "裁剪":
            return
        if not self.pending():
            self.canvas.display(self.doc.image)
            return
        try:
            image = self._render(True)
        except Exception as error:
            self.hint.setText(str(error))
            self.apply_button.setEnabled(False)
            self.canvas.display(self.doc.image)
            return
        self.canvas.display(image, self._output_size(), "预览 · " + self.tool, fit=self.tool in ("尺寸", "拼图"))

    def _compare(self, show):
        if not self.doc or self.comparing == show:
            return
        self.comparing = show
        if show:
            self.old_view = self.canvas.zoom, QPointF(self.canvas.offset), self.canvas.crop_mode
            self.canvas.crop_mode = False
            self.canvas.display(self.doc.original, badge="原图", fit=self.canvas.pixels != self.doc.original.size)
        else:
            self.canvas.zoom, self.canvas.offset, self.canvas.crop_mode = self.old_view
            if self.tool == "裁剪":
                self.canvas.display(self.doc.image)
            else:
                self.preview()

    def apply(self):
        if not self.pending():
            return True
        self.preview_timer.stop()
        try:
            image = self._render(False)
        except Exception as error:
            QMessageBox.warning(self, "暂时无法应用", str(error))
            return False
        fit = image.size != self.doc.image.size
        self.doc.commit(image, self.tool)
        self._refresh(fit)
        return True

    def cancel(self):
        if self.doc:
            self._refresh(fit=self.tool in ("尺寸", "拼图"))

    def transform(self, method, name):
        if self.apply():
            self.doc.commit(self.doc.image.transpose(method), name)
            self._refresh(fit=True)

    def restore_original(self):
        self.doc.commit(self.doc.original, "还原原图")
        self._refresh(fit=True)

    def undo(self):
        if self.pending():
            self.cancel()
        elif self.doc and self.doc.index:
            self._step(-1)

    def redo(self):
        if self.doc and not self.pending() and self.doc.index + 1 < len(self.doc.frames):
            self._step(1)

    def _step(self, delta):
        old = self.doc.image.size
        self.doc.step(delta)
        self._refresh(fit=old != self.doc.image.size)

    def export(self):
        if not self.doc:
            return False
        try:
            check_size(self._output_size())
        except ValueError as error:
            QMessageBox.warning(self, "请调整输出尺寸", str(error))
            return False
        dialog = ExportDialog(self, self.doc.path, self._output_size())
        accepted = dialog.exec()
        target, quality = dialog.target, dialog.quality.value()
        dialog.deleteLater()
        if not accepted or not self.apply():
            return False
        try:
            save_copy(self.doc.image, target, quality)
        except Exception as error:
            QMessageBox.warning(self, "保存失败", str(error))
            return False
        self.doc.mark_saved()
        self._sync()
        self._message(f"已保存  {target}")
        return True


def main(argv=None):
    parser = argparse.ArgumentParser(description=f"{APP_NAME} · 本地图片编辑器")
    parser.add_argument("image", nargs="?", type=Path, help="本地图片的绝对路径")
    args = parser.parse_args(argv)
    app = QApplication.instance() or QApplication([sys.argv[0]])
    app.setApplicationName(APP_NAME)
    app.setFont(QFont("Microsoft YaHei UI", 10))
    window = ImageEditor(args.image)
    window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
