# 格式工具箱组件说明

单文件 EXE 按需解压第三方运行组件。原始许可和署名保存在对应缓存目录。此构建供私人使用。公开或向他人分发前，请核对相应组件的许可、对应源代码、署名和编解码条款。

| 组件 | 许可文件与源码位置 |
| --- | --- |
| FFmpeg 9.1 essentials | Gyan Windows 构建。`media` 组件内的 `LICENSE` 和 `README.txt` 有 GPLv3 文本、构建选项和 [上游提交](https://github.com/FFmpeg/FFmpeg/commit/74e4393595)。 |
| LibreOffice | `runtime/office` 目录内有 `license.txt`、`LICENSE.html`、`NOTICE` 和 `CREDITS.fodt`。上游在 [LibreOffice 下载站](https://download.documentfoundation.org/libreoffice/src/) 提供源码。 |
| calibre 9.20 | `runtime/calibre/PFiles64/Calibre2/LICENSE` 含 GPLv3 文本。上游源码见 [calibre](https://github.com/kovidgoyal/calibre)。 |
| Python 3.12 和 Python 依赖 | `py/LICENSE.txt` 及 `py/Lib/site-packages` 中的包许可文件。依赖版本记录在 `helpers/requirements.txt`。其中包括 PySide6/Qt 和 PyMuPDF，后者采用 AGPLv3 或商业许可。 |
| 7-Zip 26.04 | `packaging/7zr.exe` 为 Igor Pavlov 发布的缩减独立程序，程序标记为 Public domain。 |
| Lucide 图标 | 见 `assets/LICENSE-lucide.txt`。应用图标与首页插图由本项目绘制。界面使用系统字体。 |
| Rust 依赖 | 版本及依赖树见 `Cargo.lock`。 |
