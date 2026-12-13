# 格式工具箱

Windows 64 位桌面工具，支持批量处理视频、音频、图片、文档和压缩包。选择或拖入文件后，首页会推荐适用操作。选好输出格式和保存位置即可开始，运行进度和结果会出现在任务队列中。

## 下载和使用

从 [GitHub Releases](https://github.com/GGADB/format-toolbox/releases/latest) 下载 `FormatToolbox.exe`，双击运行。首次使用相应功能时，内置引擎会解压到本机缓存。默认输出位置是 EXE 同目录的 `输出文件夹`，可在设置中更改。

v1.0.6 办公版内置影音、图片、PDF 工具和 Word、Excel、PPT 转 PDF 引擎，无需联网安装。电子书转换可在「组件管理」中按需安装。Excel 导出时会保留原表列宽，若文字被截断，请先加宽对应列。

## 界面预览

### 首页

![格式工具箱的橙色主题首页，中央可添加文件，下方可选视频、音频、图片和文档工具](docs/images/home.png)

### 工作页面

![格式工具箱的橙色主题任务列表，展示三个待转换为 MP4 的示例视频](docs/images/workspace.png)

## 构建源码

复现办公版时，在下方 `pack.py` 打包命令中添加 `--office --output FormatToolbox.exe`。使用 `--lite` 可改为仅内置影音组件。

当前构建目标为 `x86_64-pc-windows-gnu`。需要安装带 GNU 工具链的 Rust 和提供 `gcc`、`windres` 的 Windows 工具链。将工具链的 `bin` 目录加入 `PATH`，也可用 `W64DEVKIT_BIN` 指定。

```powershell
.\build.ps1 build --release --locked
```

`build.ps1` 在未设置 `CARGO_TARGET_DIR` 时将编译产物写入 `%LOCALAPPDATA%\rsf-build\release`。开发构建可在 `PATH` 上寻找 FFmpeg，或通过 `RSF_FFMPEG` 指定。需要 Python 的功能使用项目目录下的 `.venv`，安装依赖前请先创建 Python 3.12 的 64 位虚拟环境，再使用 `helpers/requirements.txt` 安装依赖。

## 打包便携版

1. 从 [FFmpeg 构建发布页](https://github.com/Reubencfernandes/Open-Video-Craft/releases/tag/v1.0.5) 下载 `ffmpeg-n8.1.2-29-g703dcc25b9-win64-gpl.exe` 并保存为 `runtime/ffmpeg/btbn-703dcc25b9/bin/ffmpeg.exe`。打包脚本会核对二进制的 SHA-256，并随包放入[许可和对应源码下载地址](packaging/ffmpeg/README.txt)。将 LibreOffice 和 calibre 的 Windows x64 发行物分别解包到 `runtime/office/` 和 `runtime/calibre/`。所需目录结构可见 `packaging/stage_documents.py`。
2. 在已安装依赖的 Python 3.12 虚拟环境中运行 `packaging/stage_python.py` 和 `packaging/stage_documents.py` 准备运行组件。
3. 以 `portable` 功能重新构建，再由 `packaging/pack.py` 将编译产物和内置组件组装成单个 EXE。发布构建可用下面的命令移除本地路径。

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$PWD=/src/format-toolbox"
    "--remap-path-prefix=$HOME=/build"
) -join [char]31
.\build.ps1 build --release --features portable --locked
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $env:LOCALAPPDATA 'rsf-build' }
.\.venv\Scripts\python.exe -X utf8 packaging/pack.py --binary (Join-Path $target 'release/rs-factory.exe')
```

## 许可证

项目自有源代码，包括 Python 助手和打包脚本，按 [GNU AGPL 第 3 版（AGPL-3.0-only）](LICENSE) 授权。第三方运行组件、依赖和图标适用各自的许可证，详见 [第三方组件、许可与源码](packaging/NOTICE.md)。
