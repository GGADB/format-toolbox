# 格式工具箱

Windows 64 位桌面工具，支持批量处理视频、音频、图片、文档和压缩包。选择或拖入文件后，首页会推荐适用操作。选好输出格式和保存位置即可开始，运行进度和结果会出现在任务队列中。

## 下载和使用

从 GitHub Releases 下载 `格式工具箱.exe`，双击运行。首次使用相应功能时，内置引擎会解压到本机缓存。默认输出位置是 EXE 同目录的 `输出文件夹`，可在设置中更改。

## 构建源码

当前构建目标为 `x86_64-pc-windows-gnu`。需要安装带 GNU 工具链的 Rust 和提供 `gcc`、`windres` 的 Windows 工具链。将工具链的 `bin` 目录加入 `PATH`，也可用 `W64DEVKIT_BIN` 指定。

```powershell
.\build.ps1 build --release --locked
```

`build.ps1` 在未设置 `CARGO_TARGET_DIR` 时将编译产物写入 `%LOCALAPPDATA%\rsf-build\release`。开发构建可在 `PATH` 上寻找 FFmpeg，或通过 `RSF_FFMPEG` 指定。需要 Python 的功能使用项目目录下的 `.venv`，安装依赖前请先创建 Python 3.12 的 64 位虚拟环境，再使用 `helpers/requirements.txt` 安装依赖。

## 打包便携版

1. 将 FFmpeg essentials 构建放入 `runtime/ffmpeg/<版本>/`，保留 `bin/ffmpeg.exe`、`LICENSE` 和 `README.txt`。将 LibreOffice 和 calibre 的 Windows x64 发行物分别解包到 `runtime/office/` 和 `runtime/calibre/`。所需目录结构可见 `packaging/stage_documents.py`。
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

第三方运行组件及其许可文件位置见 [组件说明](packaging/NOTICE.md)。
