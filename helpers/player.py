"""格式工具箱 · 本地媒体播放、时间段和画面选框。仅在用户确认后向 --edit 指定的位置写回参数。"""
from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime
from functools import lru_cache
from pathlib import Path

from PySide6.QtCore import (
    QByteArray, QIODevice, QPointF, QRect, QRectF, QSaveFile, QSize, Qt, QTimer,
    QUrl, Signal, Slot,
)
from PySide6.QtGui import (
    QColor, QFont, QIcon, QImage, QImageReader, QKeySequence, QPainter,
    QPainterPath, QPen, QPixmap, QShortcut, QTransform,
)
from PySide6.QtMultimedia import (
    QAudioOutput, QMediaMetaData, QMediaPlayer, QVideoFrame, QVideoSink,
)
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtWidgets import (
    QApplication, QFileDialog, QHBoxLayout, QLabel, QMenu, QPushButton,
    QSizePolicy, QSlider, QToolTip, QVBoxLayout, QWidget,
)

APP_NAME = "格式工具箱"
ACCENT = "#B04928"
ICON = "#544B43"
BLUE = "#2468DD"  # 保留供外部引用的原始蓝色值。
IMAGES = {".png", ".jpg", ".jpeg", ".jfif", ".bmp", ".gif", ".webp", ".tif", ".tiff",
          ".ico", ".svg", ".avif", ".heic", ".heif", ".tga", ".ppm", ".pgm", ".pbm"}
LEFT = Qt.MouseButton.LeftButton
CENTER = Qt.AlignmentFlag.AlignCenter


def seconds(ms: int) -> str:
    return f"{ms // 1000}.{ms % 1000:03d}".rstrip("0").rstrip(".")


def clock(ms: int) -> str:
    minutes, sec = divmod(ms // 1000, 60)
    hours, minutes = divmod(minutes, 60)
    return f"{hours:02}:{minutes:02}:{sec:02}.{ms % 1000:03}"


def same_file(first: Path, second: Path) -> bool:
    # 包括大小写别名、符号链接和硬链接。目标文件可能还不存在。
    return (first.resolve() == second.resolve()
            or (first.exists() and second.exists() and first.samefile(second)))


def write_result(source: Path, target: Path, start: int, end: int | None, rect: QRect) -> None:
    if same_file(source, target):
        raise ValueError("返回文件不能与原文件相同")
    if start < 0 or (end is not None and end <= start):
        raise ValueError("终点必须晚于起点")
    if rect.isValid() and (min(rect.width(), rect.height()) < 2 or max(rect.getRect()) > 65535):
        raise ValueError("选区宽高至少为 2 像素，坐标与尺寸不能超过 65535")
    params = {
        "start": seconds(start), "end": seconds(end) if end is not None else "",
        "rect": ",".join(map(str, rect.getRect())) if rect.isValid() else "",
    }
    data = json.dumps(params, separators=(",", ":")).encode("utf-8")
    output = QSaveFile(str(target))
    if not output.open(QIODevice.OpenModeFlag.WriteOnly):
        raise OSError(output.errorString())
    if output.write(data) != len(data) or not output.commit():
        raise OSError(output.errorString())


# 24 × 24 线性图标，无需额外的图标文件或符号字体。
PATHS = {
    "open": "M3 18V5h7l2 3h8v3M3 19l3-8h16l-3 8Z",
    "camera": "M3 7h4l2-3h6l2 3h4v13H3ZM16 13a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
    "full": "M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5",
    "play": "M7 4.5v15l12-7.5Z", "pause": "M6.5 5h3v14h-3ZM14.5 5h3v14h-3Z",
    "prev": "M15 5l-7 7 7 7", "next": "M9 5l7 7-7 7",
    "back": "M11 6l-6 6 6 6m8-12-6 6 6 6", "forward": "M5 6l6 6-6 6m8-12 6 6-6 6",
    "sound": "M3 9h4l5-4v14l-5-4H3ZM16 9q3 3 0 6m3-9q5 6 0 12",
    "mute": "M3 9h4l5-4v14l-5-4H3ZM16 10l5 5m0-5-5 5",
    "audio": "M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4",
    "sub": "M3 5h18v14H3ZM6 12h4m3 0h5M6 15.5h8m3 0h1",
    "in": "M9 4H5v16h4m1-8h10m-4-4 4 4-4 4",
    "out": "M15 4h4v16h-4M4 12h10m-4-4 4 4-4 4",
    "reset": "M4 5v6h6M4 11a8 8 0 1 1 1.5 6",
    "crop": "M6 3v14h15M3 7h14v14",
    "check": "M4 12l5 5L20 6", "minus": "M5 12h14", "plus": "M5 12h14M12 5v14",
    "fit": "M3 5h18v14H3ZM7 9h10v6H7Z",
}


@lru_cache(maxsize=64)
def icon(name: str, color: str = ICON) -> QIcon:
    fill = color if name in ("play", "pause") else "none"
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">'
           f'<path d="{PATHS[name]}" stroke="{color}" stroke-width="1.9" '
           f'stroke-linecap="round" stroke-linejoin="round" fill="{fill}"/></svg>')
    pix = QPixmap(48, 48)
    pix.fill(Qt.GlobalColor.transparent)
    with QPainter(pix) as painter:
        QSvgRenderer(QByteArray(svg.encode())).render(painter)
    pix.setDevicePixelRatio(2)
    return QIcon(pix)


STYLE = """
QWidget#window, QWidget#transport { background: #FFFEFB; }
QWidget#editor { background: #F8F5EF; border-top: 1px solid #E1DCD2; }
QWidget#divider { background: #E1DCD2; }
QLabel, QPushButton, QMenu { color: #2E2A25; font-size: 13px; }
QLabel#heading { font-size: 17px; font-weight: 600; }
QLabel#name { font-size: 15px; font-weight: 600; }
QLabel#section { font-size: 14px; font-weight: 600; }
QLabel#info { font-size: 12px; color: #6E6860; }
QLabel#quiet { color: #6E6860; }
QLabel#time, QLabel#total { font-family: Consolas, monospace; font-size: 14px; }
QLabel#total { color: #6E6860; }
QLabel#metric { color: #9D4426; font-weight: 600; }
QLabel#logo { background: #FAEADE; border-radius: 10px; }
QLabel#notice { color: white; background: rgba(47,41,35,235); padding: 9px 15px; border-radius: 8px; }
QPushButton { padding: 0 10px; min-height: 32px; background: transparent; color: #4D4740;
              border: 1px solid transparent; border-radius: 8px; }
QPushButton#outline { background: #FFFEFB; border-color: #DAD3C8; }
QPushButton:hover, QPushButton#outline:hover { background: #F3EEE6; border-color: #DAD3C8; }
QPushButton:pressed, QPushButton#outline:pressed { background: #EDE4D9; }
QPushButton#primary, QPushButton#round { background: $accent; color: white; font-weight: 600; }
QPushButton#primary { padding: 0 16px; min-height: 36px; }
QPushButton#round { min-height: 38px; border-radius: 20px; padding: 0; }
QPushButton#primary:hover, QPushButton#round:hover { background: #993D21; }
QPushButton#primary:pressed, QPushButton#round:pressed { background: #81331C; }
QPushButton#primary:disabled, QPushButton#round:disabled { color: #85786D; background: #EBE4DB; }
QPushButton#link { color: #9D4426; }
QPushButton:focus, QPushButton#outline:focus { border-color: $accent; }
QPushButton#primary:focus, QPushButton#round:focus { border-color: #70301B; }
QPushButton:disabled, QLabel:disabled { color: #9E958B; }
QPushButton::menu-indicator { subcontrol-position: right center; right: 3px; width: 8px; }
QSlider::groove:horizontal { height: 4px; border-radius: 2px; background: #E4DDD3; }
QSlider::sub-page:horizontal { background: $accent; border-radius: 2px; }
QSlider::handle:horizontal { background: $accent; width: 12px; margin: -4px 0; border-radius: 6px; }
QSlider::handle:horizontal:hover, QSlider::handle:horizontal:focus { background: #81331C; }
QSlider::sub-page:horizontal:disabled, QSlider::handle:horizontal:disabled { background: #C5BBAE; }
QMenu { background: #FFFEFB; border: 1px solid #DAD3C8; padding: 5px; }
QMenu::item { padding: 7px 18px 7px 25px; border-radius: 5px; }
QMenu::item:selected { background: #FAEADE; color: #953F23; }
QToolTip { color: white; background: #39332D; border: none; padding: 5px; }
""".replace("$accent", ACCENT)


class Timeline(QWidget):
    """用毫秒保存播放头和选段，不将长视频量化到固定的滑块步数。"""
    pressed = Signal()
    seek = Signal("qint64")
    released = Signal()

    def __init__(self):
        super().__init__()
        self.setFixedHeight(28)
        self.setAccessibleName("播放进度，拖动可调整播放位置")
        self.setMouseTracking(True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.duration = self.position = self.start = 0
        self.end = None
        self.dragging = False

    def _x(self, ms: int) -> float:
        return 8 + (self.width() - 16) * min(ms / max(self.duration, 1), 1)

    def _ms(self, x: float) -> int:
        return round(self.duration * max(0, min((x - 8) / max(self.width() - 16, 1), 1)))

    def paintEvent(self, event):
        with QPainter(self) as p:
            p.setRenderHint(QPainter.RenderHint.Antialiasing)
            y = self.height() / 2

            def line(a, b, color, width=5):
                p.setPen(QPen(QColor(color), width, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
                p.drawLine(QPointF(a, y), QPointF(b, y))

            line(8, self.width() - 8, "#E4DDD3")
            x = self._x(self.position)
            selected = self.start > 0 or self.end is not None
            line(8, x, "#B7AB9D" if selected else ACCENT)
            if selected:
                a, b = self._x(self.start), self._x(self.end or self.duration)
                line(a, b, "#E99B74", 8)
                p.setPen(QPen(QColor(ACCENT), 3))
                for x in (a, b):
                    p.drawLine(QPointF(x, y - 9), QPointF(x, y + 9))
            p.setBrush(QColor(ACCENT))
            p.setPen(QPen(QColor("white"), 2))
            p.drawEllipse(QPointF(x, y), 7, 7)

    def mousePressEvent(self, event):
        if event.button() == LEFT and self.duration > 0:
            self.dragging = True
            self.pressed.emit()
            self.seek.emit(self._ms(event.position().x()))

    def mouseMoveEvent(self, event):
        ms = self._ms(event.position().x())
        if self.dragging:
            self.seek.emit(ms)
        if self.duration:
            QToolTip.showText(event.globalPosition().toPoint(), clock(ms), self)

    def mouseReleaseEvent(self, event):
        if event.button() == LEFT and self.dragging:
            self.seek.emit(self._ms(event.position().x()))
            self.dragging = False
            self.released.emit()
            QToolTip.hideText()


class Canvas(QWidget):
    """画面、字幕和选区共用一套变换。选区始终保存在原图像素空间。"""
    regionChanged = Signal()
    zoomChanged = Signal()
    selecting = Signal()
    doubleClicked = Signal()

    def __init__(self, editing: bool):
        super().__init__()
        self.editing = editing
        self.setMinimumHeight(140)
        self.setMouseTracking(True)
        self.notice = QLabel(self)
        self.notice.setObjectName("notice")
        self.notice.setTextFormat(Qt.TextFormat.PlainText)
        self.notice.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.timer = QTimer(self, singleShot=True)
        self.timer.timeout.connect(self.notice.hide)
        self.reset(False)

    def reset(self, picture: bool):
        self.picture = picture
        self.image = QImage()
        self.region = QRect()
        self.subtitle = self.message = ""
        self.audio_only = False
        self.drag = None
        self.zoom = None
        self.pan = QPointF()
        self.notice.hide()
        self.unsetCursor()
        self.update()

    def notify(self, text: str):
        self.notice.setText(self.notice.fontMetrics().elidedText(text, Qt.TextElideMode.ElideRight,
                                                                 max(100, self.width() - 60)))
        self.notice.adjustSize()
        self.notice.move((self.width() - self.notice.width()) // 2, 16)
        self.notice.show()
        self.timer.start(2500)

    def set_image(self, image: QImage):
        if self.image.size() != image.size():
            self.drag = None
            self.clear_region()
            if self.editing:
                self.setCursor(Qt.CursorShape.CrossCursor)
            elif self.picture:
                self.setCursor(Qt.CursorShape.OpenHandCursor)
        self.image = image
        self.update()

    def clear_region(self):
        self.region = QRect()
        self.regionChanged.emit()
        self.update()

    @property
    def scale(self) -> float:
        if self.image.isNull():
            return 1.0
        return self.zoom or min(self.width() / self.image.width(), self.height() / self.image.height())

    def image_rect(self) -> QRectF:
        w, h = self.image.width() * self.scale, self.image.height() * self.scale
        return QRectF((self.width() - w) / 2 + self.pan.x(), (self.height() - h) / 2 + self.pan.y(), w, h)

    def _clamp_pan(self):
        bounds = self.image_rect()
        mx = max(0., (bounds.width() - self.width()) / 2)
        my = max(0., (bounds.height() - self.height()) / 2)
        self.pan = QPointF(max(-mx, min(mx, self.pan.x())), max(-my, min(my, self.pan.y())))

    def resizeEvent(self, event):
        self._clamp_pan()
        self.zoomChanged.emit()

    def set_zoom(self, scale: float | None, anchor: QPointF | None = None):
        if self.image.isNull() or not self.picture:
            return
        old = self.scale
        self.zoom = None if scale is None else max(0.01, min(scale, 32.0))
        center = QRectF(self.rect()).center()
        offset = anchor - center if anchor is not None else QPointF()
        self.pan = offset - (offset - self.pan) * (self.scale / old) if self.zoom else QPointF()
        self._clamp_pan()
        self.zoomChanged.emit()
        self.update()

    def wheelEvent(self, event):
        if self.picture:
            self.set_zoom(self.scale * 1.2 ** (event.angleDelta().y() / 120), event.position())

    def _source(self, point: QPointF):
        # 使用半开区间边界，拖到画面右下角时可准确选中最后一个像素。
        pos = (point - self.image_rect().topLeft()) / self.scale
        return (max(0, min(self.image.width(), round(pos.x()))),
                max(0, min(self.image.height(), round(pos.y()))))

    def _outline(self):
        x, y, w, h = self.region.getRect()
        s = self.scale
        return QRectF(x * s, y * s, w * s, h * s).translated(self.image_rect().topLeft())

    def _corners(self):
        box = self._outline()
        return [box.topLeft(), box.topRight(), box.bottomRight(), box.bottomLeft()]

    def mousePressEvent(self, event):
        pos = event.position()
        if self.image.isNull() or not self.image_rect().contains(pos):
            return
        if event.button() == LEFT and self.editing:
            self.selecting.emit()
            self.drag = "draw"
            self.origin = self._source(pos)
            if self.region.isValid():
                corners = self._corners()
                for i, pt in enumerate(corners):
                    if (pt - pos).manhattanLength() <= 12:
                        self.origin = self._source(corners[(i + 2) % 4])
                        break
                else:
                    if self._outline().contains(pos):
                        self.drag = "move"
                        self.previous = QRect(self.region)
        elif self.picture:
            self.drag = "pan"
            self.offset = self.pan - pos
            self.setCursor(Qt.CursorShape.ClosedHandCursor)

    def _drag_to(self, pos: QPointF):
        if self.drag == "pan":
            self.pan = self.offset + pos
            self._clamp_pan()
        else:
            a, b = self.origin
            x, y = self._source(pos)
            if self.drag == "move":
                before = self.previous
                self.region.moveTo(max(0, min(before.x() + x - a, self.image.width() - before.width())),
                                   max(0, min(before.y() + y - b, self.image.height() - before.height())))
            elif abs(x - a) >= 2 and abs(y - b) >= 2:
                self.region = QRect(min(a, x), min(b, y), abs(x - a), abs(y - b))
            self.regionChanged.emit()
        self.update()

    def mouseMoveEvent(self, event):
        if self.drag:
            self._drag_to(event.position())
        elif self.editing and self.region.isValid():
            inside = self._outline().contains(event.position())
            self.setCursor(Qt.CursorShape.SizeAllCursor if inside else Qt.CursorShape.CrossCursor)

    def mouseReleaseEvent(self, event):
        if self.drag:
            self._drag_to(event.position())
            self.drag = None
            self.setCursor(Qt.CursorShape.CrossCursor if self.editing else Qt.CursorShape.OpenHandCursor)

    def mouseDoubleClickEvent(self, event):
        if event.button() == LEFT:
            self.drag = None
            self.doubleClicked.emit()

    def paintEvent(self, event):
        with QPainter(self) as p:
            # 视频留边用深色，图片、音频与等待画面沿用浅米色。
            empty = self.image.isNull()
            video = not self.picture and not empty
            p.fillRect(self.rect(), QColor("#231F1C" if video else "#F1EFE8"))
            p.setRenderHints(QPainter.RenderHint.Antialiasing | QPainter.RenderHint.SmoothPixmapTransform)
            if empty:
                if self.audio_only:
                    center = self.rect().center()
                    p.setBrush(QColor("#F4DFD1"))
                    p.setPen(Qt.PenStyle.NoPen)
                    p.drawEllipse(center.x() - 40, center.y() - 56, 80, 80)
                    icon("audio", ACCENT).paint(p, center.x() - 22, center.y() - 38, 44, 44)
                p.setPen(QColor("#514940"))
                p.drawText(self.rect().adjusted(20, 90 if self.audio_only else 0, -20, 0),
                           CENTER | Qt.TextFlag.TextWordWrap, self.message)
                return
            target = self.image_rect()
            p.drawImage(target, self.image)
            if self.region.isValid():
                box = self._outline()
                mask = QPainterPath()
                mask.addRect(target)
                mask.addRect(box)
                p.fillPath(mask, QColor(30, 26, 21, 150))
                p.setPen(QPen(QColor(ACCENT), 3))
                p.drawRect(box)
                p.setPen(QPen(QColor("white"), 1))
                p.drawRect(box)
                p.setBrush(QColor(ACCENT))
                for pt in self._corners():
                    p.drawEllipse(pt, 5, 5)
            if self.subtitle:
                font = p.font()
                font.setPixelSize(max(16, min(36, self.height() // 20)))
                p.setFont(font)
                flags = CENTER | Qt.TextFlag.TextWordWrap
                space = target.intersected(QRectF(self.rect())).adjusted(10, 5, -10, -15)
                text = p.boundingRect(space, flags, self.subtitle)
                text.moveBottom(space.bottom())
                p.fillRect(text.adjusted(-7, -3, 7, 3), QColor(0, 0, 0, 170))
                p.setPen(QColor("white"))
                p.drawText(text, flags, self.subtitle)


def row(widget=None, margin=0, vertical=0, spacing=6):
    layout = QHBoxLayout(widget)
    layout.setSpacing(spacing)
    layout.setContentsMargins(margin, vertical, margin, vertical)
    return layout


def column(widget, margin=0, vertical=0, spacing=0):
    layout = QVBoxLayout(widget)
    layout.setSpacing(spacing)
    layout.setContentsMargins(margin, vertical, margin, vertical)
    return layout


def label(layout, text="", style="", stretch=0):
    item = QLabel(text)
    item.setTextFormat(Qt.TextFormat.PlainText)
    item.setObjectName(style)
    layout.addWidget(item, stretch)
    return item


def button(layout, text, symbol, tip, action=None, style=""):
    item = QPushButton(text)
    item.setObjectName(style)
    item.setToolTip(tip)
    item.setAccessibleName(text or tip)
    item.setCursor(Qt.CursorShape.PointingHandCursor)
    item.setFocusPolicy(Qt.FocusPolicy.TabFocus)
    if action:
        item.clicked.connect(action)
    if symbol:
        color = "white" if style in ("round", "primary") else ICON
        item.setIcon(icon(symbol, color))
        item.setIconSize(QSize(18, 18))
    if not text:
        item.setFixedSize(36, 36)
    layout.addWidget(item)
    return item


def menu_button(layout, text, symbol, tip, action):
    item = button(layout, text, symbol, tip)
    menu = QMenu(item)
    menu.triggered.connect(lambda choice: action(choice.data()))
    item.setMenu(menu)
    return item


def menu_options(item, options, active):
    menu = item.menu()
    menu.clear()
    for key, title in options:
        choice = menu.addAction(title.replace("&", "&&"))
        choice.setData(key)
        choice.setCheckable(True)
        choice.setChecked(key == active)
    item.setEnabled(bool(options))


class PlayerWindow(QWidget):
    def __init__(self, edit_path: Path | None = None):
        super().__init__()
        self.edit_path = edit_path
        self.path = None
        self.ready = self.previewing = self.resume = False
        self.setObjectName("window")
        self.setStyleSheet(STYLE)
        self.setWindowIcon(icon("play", ACCENT))
        self.mode = "转换预览" if edit_path else "媒体预览"
        self.setWindowTitle(f"{APP_NAME} · {self.mode}")
        available = self.screen().availableGeometry()
        self.resize(min(1000, available.width() - 32), min(740 if edit_path else 660, available.height() - 72))
        self.player = QMediaPlayer(self)
        self.sink = QVideoSink(self)
        self.audio = QAudioOutput(self)
        self.player.setAudioOutput(self.audio)
        self.player.setVideoSink(self.sink)
        self.canvas = Canvas(bool(edit_path))
        self.timeline = Timeline()
        main = column(self)
        self.header = QWidget()
        self.transport = QWidget()
        self.transport.setObjectName("transport")
        self.editor = QWidget()
        self.editor.setObjectName("editor")
        main.addWidget(self.header)
        main.addWidget(self.canvas, 1)
        main.addWidget(self.transport)
        main.addWidget(self.editor)
        self._build_header()
        self._build_transport()
        self._build_editor()
        self.editor.setVisible(bool(edit_path))
        self._shortcuts()
        self.canvas.setFocusPolicy(Qt.FocusPolicy.ClickFocus)
        self.canvas.setFocus()

        self.timeline.pressed.connect(self._begin_seek)
        self.timeline.seek.connect(self.seek)
        self.timeline.released.connect(self._end_seek)
        self.canvas.selecting.connect(self.pause)
        self.canvas.regionChanged.connect(self._region_changed)
        self.canvas.doubleClicked.connect(self.toggle_fullscreen)
        self.canvas.zoomChanged.connect(self._zoom_changed)
        self.sink.videoFrameChanged.connect(self._frame)
        self.sink.subtitleTextChanged.connect(self._subtitle)
        self.player.positionChanged.connect(self._position)
        self.player.durationChanged.connect(self._duration)
        self.player.playbackStateChanged.connect(self._play_state)
        self.player.mediaStatusChanged.connect(self._status)
        self.player.errorOccurred.connect(self._error)
        self.player.tracksChanged.connect(self._tracks)
        self.player.activeTracksChanged.connect(self._tracks)
        self.player.seekableChanged.connect(self._seekable)

    def _build_header(self):
        top = row(self.header, 20, 11, 10)
        logo = label(top, style="logo")
        logo.setFixedSize(36, 36)
        logo.setAlignment(CENTER)
        logo.setPixmap(icon("play", ACCENT).pixmap(22, 22))
        brand = QVBoxLayout()
        brand.setSpacing(0)
        label(brand, APP_NAME, "heading")
        label(brand, self.mode, "info")
        top.addLayout(brand)
        top.addSpacing(6)
        divider = QWidget(objectName="divider")
        divider.setFixedSize(1, 30)
        top.addWidget(divider)
        top.addSpacing(6)
        names = QVBoxLayout()
        names.setSpacing(2)
        top.addLayout(names, 1)
        self.name = label(names, style="name")
        self.name.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        self.info = label(names, style="info")
        if not self.edit_path:
            button(top, "打开文件", "open", "打开文件  Ctrl+O", self.choose_file, "outline")
        self.snap = button(top, "截图", "camera", "保存当前画面为 PNG 图片，不含字幕和选框  Ctrl+S", self.screenshot)
        button(top, "全屏", "full", "全屏  F11 / 双击画面", self.toggle_fullscreen)

    def _build_transport(self):
        wrap = column(self.transport, 14, 9, 4)
        wrap.addWidget(self.timeline)
        self.controls = QWidget()
        wrap.addWidget(self.controls)
        bar = row(self.controls, 3, 1, 4)
        self.play = button(bar, "", "play", "播放  空格", self.toggle_play, "round")
        self.play.setFixedSize(40, 40)
        self.play.setIconSize(QSize(22, 22))
        bar.addSpacing(4)
        self.back = button(bar, "", "back", "后退 5 秒  ←    微调 0.1 秒  Shift+←", lambda: self.skip(-5000))
        self.forward = button(bar, "", "forward", "前进 5 秒  →    微调 0.1 秒  Shift+→", lambda: self.skip(5000))
        self.current = label(bar, clock(0), "time")
        self.total = label(bar, "/  " + clock(0), "total")
        bar.addStretch()
        self.speed = menu_button(bar, "1×", "", "播放速度", self._set_speed)
        self._set_speed(1.)
        self.audio_menu = menu_button(bar, "音轨", "audio", "选择要播放的声音或语言", self._set_audio_track)
        self.sub_menu = menu_button(bar, "字幕", "sub", "选择文件自带的字幕，或关闭字幕", self._set_subtitle)
        self.mute = button(bar, "", "sound", "静音  M", self.toggle_mute)
        self.volume = QSlider(Qt.Orientation.Horizontal)
        self.volume.setRange(0, 100)
        self.volume.setFixedWidth(86)
        self.volume.setAccessibleName("音量")
        self.volume.valueChanged.connect(self._volume)
        self.volume.setValue(70)
        self.audio.mutedChanged.connect(self._volume_icon)
        bar.addWidget(self.volume)

        self.pictures = QWidget()
        wrap.addWidget(self.pictures)
        pics = row(self.pictures, 3, 2)
        if not self.edit_path:
            button(pics, "上一张", "prev", "上一张  ←", lambda: self.browse(-1))
            button(pics, "下一张", "next", "下一张  →", lambda: self.browse(1))
        label(pics, "滚轮缩放  ·  " + ("按住右键拖动图片" if self.edit_path else "放大后可拖动图片"), "quiet")
        pics.addStretch()
        button(pics, "", "minus", "缩小  −", lambda: self.canvas.set_zoom(self.canvas.scale / 1.25))
        self.percent = button(pics, "100%", "", "查看原始大小  1", lambda: self.canvas.set_zoom(1))
        self.percent.setFixedWidth(78)
        button(pics, "", "plus", "放大  +", lambda: self.canvas.set_zoom(self.canvas.scale * 1.25))
        button(pics, "适应窗口", "fit", "适应窗口  0", lambda: self.canvas.set_zoom(None), "outline")

    def _build_editor(self):
        wrap = column(self.editor, 20, 13, 12)
        self.segment = QWidget()
        wrap.addWidget(self.segment)
        segment = column(self.segment, spacing=9)
        guide = row(spacing=12)
        segment.addLayout(guide)
        label(guide, "保留时间段", "section")
        label(guide, "拖动进度条，先设起点，再设终点。不设终点就保留到结尾。", "quiet")
        guide.addStretch()
        self.range_summary = label(guide, style="metric")
        times = row(spacing=9)
        segment.addLayout(times)
        self.mark_in = button(times, "设为起点", "in", "从当前播放位置开始保留  I", self.set_start, "outline")
        self.start_label = label(times, clock(0), "time")
        self.start_label.setToolTip("开始时间，依次为时、分、秒和毫秒")
        times.addSpacing(10)
        self.mark_out = button(times, "设为终点", "out", "保留到当前播放位置  O", self.set_end, "outline")
        self.end_label = label(times, "到结尾", "time")
        self.end_label.setToolTip("结束时间，依次为时、分、秒和毫秒")
        times.addStretch()
        self.preview = button(times, "预览这段", "play", "从起点播放到终点", self.preview_segment, "outline")
        button(times, "重置时间", "reset", "重新保留整段，画面选框不变", self.reset_segment)
        divider = QWidget(objectName="divider")
        divider.setFixedHeight(1)
        segment.addWidget(divider)

        area = row(spacing=9)
        wrap.addLayout(area)
        self.crop_icon = label(area)
        self.crop_icon.setPixmap(icon("crop", ACCENT).pixmap(20, 20))
        details = QVBoxLayout()
        details.setSpacing(2)
        area.addLayout(details, 1)
        self.region_label = label(details, style="section")
        self.region_hint = label(details, style="quiet")
        self.clear = button(area, "清除选框", "", "清除选框，保留所选时间段  Delete", self.canvas.clear_region, "link")
        button(area, "取消", "", "放弃本次设置并返回  Esc", self.close)
        self.apply_button = button(area, "应用到转换参数", "check", "把本次设置带回主窗口，原文件不变",
                                   self.apply, "primary")

    def _shortcuts(self):
        actions = {
            "Space": self.toggle_play, "M": self.toggle_mute, "F11": self.toggle_fullscreen,
            "Esc": self.escape, "Ctrl+S": self.screenshot,
            "Left": lambda: self.skip(-5000), "Right": lambda: self.skip(5000),
            "Shift+Left": lambda: self.skip(-100), "Shift+Right": lambda: self.skip(100),
            "0": lambda: self.canvas.set_zoom(None), "1": lambda: self.canvas.set_zoom(1),
            "+": lambda: self.canvas.set_zoom(self.canvas.scale * 1.25),
            "-": lambda: self.canvas.set_zoom(self.canvas.scale / 1.25),
        }
        if self.edit_path:
            actions.update({"I": self.set_start, "O": self.set_end, "Delete": self.canvas.clear_region})
        else:
            actions["Ctrl+O"] = self.choose_file
        for key, action in actions.items():
            shortcut = QShortcut(QKeySequence(key), self)
            shortcut.activated.connect(action)

    def toggle_fullscreen(self):
        enter = not self.isFullScreen()
        self.header.setVisible(not enter)
        self.transport.setVisible(not enter)
        self.editor.setVisible(not enter and bool(self.edit_path))
        if enter:
            self.was_maximized = self.isMaximized()
            self.showFullScreen()
            self.canvas.notify("双击或按 Esc 退出全屏")
        elif self.was_maximized:
            self.showMaximized()
        else:
            self.showNormal()

    def escape(self):
        if self.isFullScreen():
            self.toggle_fullscreen()
        elif self.edit_path:
            self.close()

    def _zoom_changed(self):
        self.percent.setText(f"{self.canvas.scale:.0%}")

    def _volume_icon(self):
        muted = self.audio.isMuted() or self.volume.value() == 0
        self.mute.setIcon(icon("mute" if muted else "sound"))
        self.mute.setToolTip("取消静音  M" if muted else "静音  M")

    def _volume(self, value):
        self.audio.setVolume(value / 100)
        self.audio.setMuted(False)
        self.volume.setToolTip(f"音量 {value}%")
        self._volume_icon()

    def toggle_mute(self):
        if self.volume.value() == 0:
            self.volume.setValue(50)
        else:
            self.audio.setMuted(not self.audio.isMuted())

    def _set_speed(self, value):
        self.player.setPlaybackRate(value)
        self.speed.setText(f"{value:g}×")
        rates = (0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 3)
        menu_options(self.speed, [(n, f"{n:g}×") for n in rates], value)

    def _set_audio_track(self, index):
        self._switch_track(self.player.setActiveAudioTrack, index)

    def _set_subtitle(self, index):
        self._subtitle("")
        self._switch_track(self.player.setActiveSubtitleTrack, index)

    def _switch_track(self, setter, index):
        # 暂停时连续切换音轨和字幕后，重新定位能让解码器从同一时间继续送帧。
        ms = self.player.position()
        setter(index)
        if self.player.isSeekable():
            self.player.setPosition(ms)

    def _tracks(self):
        def options(tracks):
            result = []
            for i, track in enumerate(tracks):
                parts = [track.stringValue(key) for key in (QMediaMetaData.Key.Language, QMediaMetaData.Key.Title)]
                desc = " · ".join(part for part in parts if part)
                result.append((i, f"{i + 1}  {desc}" if desc else f"轨道 {i + 1}"))
            return result

        audio = options(self.player.audioTracks())
        subs = options(self.player.subtitleTracks())
        if subs:
            subs.insert(0, (-1, "关闭字幕"))
        menu_options(self.audio_menu, audio, self.player.activeAudioTrack())
        menu_options(self.sub_menu, subs, self.player.activeSubtitleTrack())
        self.volume.setEnabled(bool(audio))
        self.mute.setEnabled(bool(audio))

    def choose_file(self):
        if self.edit_path:
            return
        path, _ = QFileDialog.getOpenFileName(self, "打开媒体文件", str(self.path.parent),
                                              "媒体文件 (*.mp4 *.mkv *.mov *.avi *.webm *.m4v *.flv *.wmv "
                                              "*.mp3 *.wav *.flac *.aac *.m4a *.ogg *.opus "
                                              + " ".join("*" + ext for ext in sorted(IMAGES)) + ");;所有文件 (*)")
        if path:
            self.open_media(Path(path))

    def browse(self, direction: int):
        if self.edit_path or not self.canvas.picture:
            return
        try:
            files = sorted((f for f in self.path.parent.iterdir() if f.suffix.lower() in IMAGES and f.is_file()),
                           key=lambda f: f.name.casefold())
            index = files.index(self.path)
            if len(files) > 1:
                self.open_media(files[(index + direction) % len(files)])
            else:
                self.canvas.notify("文件夹中只有这一张图片")
        except (ValueError, OSError):
            self.canvas.notify("无法读取当前图片或所在文件夹")

    def open_media(self, path: Path):
        if self.edit_path and self.path is not None:
            return  # 返回协议没有文件名，编辑时固定来源。
        self.player.stop()
        self.player.setSource(QUrl())
        self.path = path
        self.ready = self.resume = False
        self.timeline.dragging = False
        picture = path.suffix.lower() in IMAGES
        self.canvas.reset(picture)
        self.reset_segment()
        self._duration(0)
        self._position(0)
        self._seekable(False)
        self._tracks()
        self._region_changed()
        self.name.setText(path.name)
        self.name.setToolTip(str(path))
        self.setWindowTitle(f"{APP_NAME} · {self.mode} · {path.name}")
        self.pictures.setVisible(picture)
        self.controls.setVisible(not picture)
        self.timeline.setVisible(not picture)
        self.segment.setVisible(not picture)
        self.canvas.message = "正在打开文件…"
        self._update_info()
        if picture:
            reader = QImageReader(str(path))
            reader.setAutoTransform(True)
            image = reader.read()
            if image.isNull():
                self._error(None, reader.errorString())
                return
            self.canvas.set_image(image)
            self.ready = True
            self._zoom_changed()
            self._update_info()
        else:
            self.player.setSource(QUrl.fromLocalFile(str(path)))
            if self.edit_path:
                self.player.pause()  # 让解码器送出首帧，等待选段。
            else:
                self.player.play()

    def _status(self, status):
        if status == QMediaPlayer.MediaStatus.LoadedMedia:
            self.ready = self.player.hasAudio() or self.player.hasVideo()
            self.canvas.audio_only = self.player.hasAudio() and not self.player.hasVideo()
            self.canvas.message = "音频文件" if self.canvas.audio_only else "正在读取画面…"
            self.canvas.update()
            self._tracks()
            self._seekable(self.player.isSeekable())
            self._update_info()
        elif status == QMediaPlayer.MediaStatus.EndOfMedia:
            self._preview_state(False)

    def _error(self, error, detail):
        self.ready = False
        self.canvas.reset(self.canvas.picture)
        self.canvas.message = "无法打开这个文件，请检查文件是否完整或换一种格式。\n" + detail
        self._preview_state(False)
        self._seekable(False)
        self._update_info()

    def _update_info(self):
        description = [self.path.suffix[1:].upper() or "媒体文件"]
        if not self.canvas.image.isNull():
            description.append(f"{self.canvas.image.width()} × {self.canvas.image.height()}")
        elif self.canvas.audio_only:
            description.append("音频")
        self.info.setText("  ·  ".join(description))
        self.play.setEnabled(self.ready)
        self.snap.setEnabled(not self.canvas.image.isNull())
        self.apply_button.setEnabled(self.ready)
        self._region_changed()

    @Slot(QVideoFrame)
    def _frame(self, frame):
        if self.canvas.picture or not self.ready or not frame.isValid():
            return
        # toImage 已应用 surface 的变换，单帧上的呈现变换还需额外处理。
        image = frame.toImage()
        if image.isNull():
            return
        if frame.rotation().value:
            image = image.transformed(QTransform().rotate(frame.rotation().value))
        if frame.mirrored():
            image = image.transformed(QTransform().scale(-1, 1))
        changed = image.size() != self.canvas.image.size()
        self.canvas.set_image(image)
        if changed:
            self._update_info()

    @Slot(str)
    def _subtitle(self, text):
        self.canvas.subtitle = text if not self.canvas.picture else ""
        self.canvas.update()

    def screenshot(self):
        if self.canvas.image.isNull():
            return
        frame = QImage(self.canvas.image)  # 固定点击时的帧，不截取界面、字幕或选框。
        stamp = datetime.now().strftime("%Y%m%d_%H%M%S")
        default = self.path.with_name(f"{self.path.stem}_截图_{stamp}.png")
        name, _ = QFileDialog.getSaveFileName(self, "保存截图", str(default), "PNG 图片 (*.png)")
        if not name:
            return
        path = Path(name)
        if path.suffix.lower() != ".png":
            path = Path(name + ".png")
            if path.exists():
                self.canvas.notify("同名 PNG 文件已存在，请另选文件名")
                return
        try:
            if same_file(self.path, path) or (self.edit_path and same_file(self.edit_path, path)):
                self.canvas.notify("请另选文件名，不能覆盖原文件或参数文件")
            elif frame.save(str(path), "PNG"):
                self.canvas.notify("截图已保存到 " + str(path))
            else:
                self.canvas.notify("无法保存截图，请检查保存位置和权限")
        except OSError as exc:
            self.canvas.notify(str(exc))

    def _seekable(self, ok):
        for widget in (self.timeline, self.back, self.forward, self.segment):
            widget.setEnabled(ok)

    def _duration(self, ms):
        self.timeline.duration = ms
        self.total.setText("/  " + clock(ms))
        self.timeline.update()

    def _position(self, ms):
        self.timeline.position = ms
        self.timeline.update()
        self.current.setText(clock(ms))
        if self.previewing and self.timeline.end is not None and ms >= self.timeline.end:
            self.pause()
            self.player.setPosition(self.timeline.end)

    def _play_state(self, state):
        playing = state == QMediaPlayer.PlaybackState.PlayingState
        self.play.setIcon(icon("pause" if playing else "play", "white"))
        self.play.setToolTip("暂停  空格" if playing else "播放  空格")
        self.play.setAccessibleName("暂停" if playing else "播放")

    def pause(self):
        self._preview_state(False)
        if self.player.isPlaying():
            self.player.pause()

    def toggle_play(self):
        if not self.ready or self.canvas.picture:
            return
        if self.player.isPlaying():
            self.pause()
        else:
            if self.timeline.position >= self.timeline.duration:
                self.player.setPosition(0)
            self.player.play()

    def _begin_seek(self):
        self.resume = self.player.isPlaying()
        self.pause()

    def _end_seek(self):
        if self.resume:
            self.player.play()
        self.resume = False

    def seek(self, ms):
        if self.player.isSeekable():
            self._preview_state(False)
            self.player.setPosition(max(0, min(ms, self.timeline.duration)))

    def skip(self, amount: int):
        if self.canvas.picture:
            self.browse(1 if amount > 0 else -1)
        else:
            self.seek(self.timeline.position + amount)

    def _preview_state(self, active):
        if self.previewing == active:
            return
        self.previewing = active
        self.preview.setText("暂停预览" if active else "预览这段")
        self.preview.setAccessibleName(self.preview.text())
        self.preview.setToolTip("暂停播放这一段" if active else "从起点播放到终点")
        self.preview.setIcon(icon("pause" if active else "play"))

    def preview_segment(self):
        if self.previewing:
            self.pause()
        else:
            self.seek(self.timeline.start)
            self._preview_state(True)
            self.player.play()

    def _segment_changed(self):
        self._preview_state(False)
        self.start_label.setText(clock(self.timeline.start))
        self.end_label.setText("到结尾" if self.timeline.end is None else clock(self.timeline.end))
        if self.timeline.end is None:
            summary = "保留到结尾" if self.timeline.start else "保留全部"
        else:
            summary = "已选时长  " + clock(self.timeline.end - self.timeline.start)
        self.range_summary.setText(summary)
        self.timeline.update()

    def reset_segment(self):
        self.timeline.start = 0
        self.timeline.end = None
        self._segment_changed()

    def set_start(self):
        t = self.timeline
        if not t.isEnabled():
            return
        if t.position >= (t.end or t.duration):
            self.canvas.notify("起点要早于终点。请把进度条往左拖，再设起点。")
            return
        t.start = t.position
        self._segment_changed()

    def set_end(self):
        t = self.timeline
        if not t.isEnabled():
            return
        if t.position <= t.start:
            self.canvas.notify("终点要晚于起点。请把进度条往右拖，再设终点。")
            return
        t.end = t.position
        self._segment_changed()

    def _region_changed(self):
        rect = self.canvas.region
        self.clear.setVisible(rect.isValid())
        self.crop_icon.setVisible(not self.canvas.audio_only)
        if rect.isValid():
            x, y, w, h = rect.getRect()
            title = f"已框选 {w} × {h} 像素  ·  距左 {x}  距上 {y}"
            hint = "在框内拖动可移动选框，拖动四角可调整大小。"
        elif self.canvas.audio_only:
            title = "选好时间段后，点击「应用到转换参数」"
            hint = "返回主窗口后再开始转换，原文件不会改变。"
        else:
            title = "裁剪或去水印时，用鼠标在画面上拖出选框"
            hint = "裁剪只保留框内的画面。去水印时，请框住水印。"
        self.region_label.setText(title)
        self.region_hint.setText(hint)

    def apply(self):
        if not self.edit_path or not self.ready:
            return
        try:
            write_result(self.path, self.edit_path, self.timeline.start, self.timeline.end, self.canvas.region)
        except (ValueError, OSError) as exc:
            self.canvas.notify(f"无法写入本次设置：{exc}")
            return
        self.close()

    def closeEvent(self, event):
        self.player.stop()
        self.player.setSource(QUrl())
        super().closeEvent(event)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=f"{APP_NAME} · 播放本地文件，预览时间段和裁剪范围")
    parser.add_argument("media", type=Path, help="媒体文件绝对路径")
    parser.add_argument("--edit", type=Path, metavar="JSON", help="应用转换参数时写入的 JSON 绝对路径")
    args = parser.parse_args(argv)
    if not args.media.is_absolute() or not args.media.is_file():
        parser.error("请提供现有媒体文件的绝对路径")
    if args.edit:
        if not args.edit.is_absolute() or args.edit.is_dir():
            parser.error("--edit 需要提供 JSON 文件的绝对路径")
        if same_file(args.media, args.edit):
            parser.error("返回文件不能与原文件相同")
    app = QApplication([sys.argv[0]])
    app.setApplicationName(APP_NAME)
    app.setFont(QFont("Microsoft YaHei UI", 10))
    window = PlayerWindow(args.edit)
    window.open_media(args.media)
    window.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
