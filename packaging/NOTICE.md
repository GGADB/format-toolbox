# 格式工具箱组件说明

格式工具箱的自有代码采用 [GNU AGPL 第 3 版](../LICENSE)。便携版单文件 EXE 按需将第三方组件解压到 `%LOCALAPPDATA%\FormatToolbox\runtime` 下的组件目录，随附的许可和署名保存在对应目录。下表中的版本对应 v1.0.1 便携版的运行组件。

| 组件 | 许可文件与源码位置 |
| --- | --- |
| FFmpeg n8.1.2-29-g703dcc25b9 | BtbN 的 Windows x64 静态构建，适用 GPLv3 或更新版本。`media` 缓存目录带有 `LICENSE` 与 `README.txt`。[FFmpeg 完整对应源码下载地址、构建记录及二进制 SHA-256](ffmpeg/README.txt)。 |
| LibreOffice 26.8.3 | 缓存中的 `runtime/office` 含 `license.txt`、`LICENSE.html`、`NOTICE` 和 `CREDITS.fodt`。[对应版本的上游源码](https://download.documentfoundation.org/libreoffice/src/26.8.3/)。 |
| calibre 9.20.0 | 缓存中的 `runtime/calibre/PFiles64/Calibre2/LICENSE` 含 GPLv3 文本。[对应版本的项目源码](https://github.com/kovidgoyal/calibre/tree/v9.20.0) 和 [构建依赖清单](https://github.com/kovidgoyal/calibre/blob/v9.20.0/bypy/sources.json)。 |
| Python 3.12 和 Python 依赖 | 参见缓存中的 `py/LICENSE.txt` 及 `py/Lib/site-packages` 各包的许可文件。依赖版本见 [Python 依赖清单](../helpers/requirements.txt)。 |
| PySide6、Shiboken6 和 Qt 6.12.1 | 参见 [LGPLv3](licenses/LGPL-3.0-only.txt) 和 [GPLv3](licenses/GPL-3.0-only.txt)、[Qt for Python 源码](https://download.qt.io/official_releases/QtForPython/pyside6/PySide6-6.12.1-src/pyside-setup-everywhere-src-6.12.1.tar.xz) 及 [Qt 各模块源码](https://download.qt.io/official_releases/qt/6.12/6.12.1/submodules/)。内置播放器的 FFmpeg 动态库见下文。 |
| PyMuPDF 2.2 和 MuPDF 1.28.6 | 采用 AGPLv3 或商业许可。参见 [PyMuPDF 2.2 源码发行包](https://pypi.org/project/PyMuPDF/2.2/#files) 和 [MuPDF 1.28.6 源码发行包](https://mupdf.com/downloads/archive/mupdf-1.28.6-source.tar.gz)。 |
| 7-Zip 26.04 | `packaging/7zr.exe` 为 Igor Pavlov 发布的精简独立程序，程序标记为 Public domain。[对应版本的源码及发行文件](https://github.com/ip7z/7zip/releases/tag/26.04)。 |
| Lucide 图标 | 参见 [ISC 许可](../assets/LICENSE-lucide.txt)。 |
| Rust 依赖 | 依赖版本见 [Cargo.lock](../Cargo.lock)。 |

## 播放器的 FFmpeg 动态库

Qt Multimedia 随带的 `avcodec`、`avformat`、`avutil`、`swresample` 和 `swscale` 是独立的 FFmpeg 9.0.2 构建，适用 [LGPL 2.1 或更新版本](licenses/LGPL-2.1-or-later.txt)。对应材料包括 [FFmpeg 9.0.2 源码](https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.gz)、[zlib 1.3.1 源码](https://github.com/madler/zlib/releases/tag/v1.3.1) 和 [Qt 6.12.1 的 Windows 构建脚本](https://github.com/qt/qt5/tree/0469a4e719b20586379a94c396ba50ee104a596e/coin/provisioning/common/windows)。构建所用公共选项见 [Qt 的 FFmpeg 配置](https://github.com/qt/qt5/blob/0469a4e719b20586379a94c396ba50ee104a596e/coin/provisioning/common/shared/ffmpeg_config_options.txt)。这五个 DLL 可按下文在 `PySide6` 目录中替换为兼容构建。

## 更换 PySide6 和 Qt 库

首次打开内置播放器后，程序会准备 Python 缓存。退出格式工具箱和播放器，在 `%LOCALAPPDATA%\FormatToolbox\runtime\python-<哈希>\py\Lib\site-packages` 中备份 `PySide6` 和 `shiboken6`，再放入同架构、同 ABI 的兼容库。保留缓存根目录的 `.ready` 和 `py\python.exe`，重新打开同一个 EXE 即可加载替换后的库。
