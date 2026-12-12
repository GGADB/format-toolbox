r"""Stage the Windows x64 worker. Run .venv\Scripts\python.exe -B packaging\stage_python.py.

Only .local/pkg/python/py is payload. Install it NEXT TO helpers/, never in it.
Uses the local uv installation and wheel manifests. No installer or network needed.
"""

import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
VENV = ROOT / '.venv'
SITE = VENV / 'Lib/site-packages'
STAGE = ROOT / '.local/pkg/python'

# Wheel names as normalized in .dist-info directory names. Do not pull in new
# developer packages, the PySide meta-wheel's WebEngine/PDF or layout inference.
WHEELS = set('''
    pyside6 pyside6_essentials pyside6_addons shiboken6 pillow pywin32 yt_dlp
    pymupdf pdf2docx opencv_python_headless numpy fonttools python_docx lxml
    openpyxl et_xmlfile python_pptx xlsxwriter typing_extensions packaging
    pyzipper py7zr pycryptodomex pybcj pyppmd inflate64 brotli backports_zstd
    multivolumefile psutil texttable
'''.split())

QT_MODULES = ('Core', 'Gui', 'Widgets', 'Network', 'Svg', 'Multimedia')
QT_FILES = {
    '__init__.py', '_config.py', 'pyside6.abi3.dll',
    'support/__init__.py', 'support/auto_property_helper.py', 'support/deprecated.py',
    *(f'Qt{m}.pyd' for m in QT_MODULES), *(f'Qt6{m}.dll' for m in QT_MODULES),
    'plugins/platforms/qwindows.dll', 'plugins/platforms/qoffscreen.dll',
    'plugins/multimedia/ffmpegmediaplugin.dll', 'plugins/multimedia/windowsmediaplugin.dll',
    'plugins/styles/qmodernwindowsstyle.dll', 'plugins/iconengines/qsvgicon.dll',
    *(f'plugins/imageformats/q{fmt}.dll' for fmt in ('gif', 'ico', 'jpeg', 'svg', 'tga', 'tiff', 'webp')),
}
WIN32_FILES = {
    'pythoncom.py', 'pywin32.version.txt', 'win32/_win32sysloader.pyd',
    'win32/win32api.pyd', 'win32/win32file.pyd', 'win32/win32event.pyd',
    'win32/lib/pywintypes.py', 'win32/lib/winerror.py',
    'win32/lib/win32con.py', 'win32/lib/win32timezone.py',
}


def copy(src, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dest)  # Keep mtimes for pack.py without linking to the uv cache.


def stage_cpython(py):
    cfg = dict(line.split(' = ', 1) for line in (VENV / 'pyvenv.cfg').read_text('utf-8').splitlines()
               if ' = ' in line)
    base = Path(cfg['home']).resolve(strict=True)
    for name in ('python.exe', 'python312.dll', 'python3.dll', 'vcruntime140.dll',
                 'vcruntime140_1.dll', 'LICENSE.txt'):
        copy(base / name, py / name)
    # Share one app-local VC++ runtime with MuPDF, OpenCV, Qt and Shiboken.
    for name in ('msvcp140.dll', 'msvcp140_1.dll', 'msvcp140_2.dll'):
        copy(SITE / 'PySide6' / name, py / name)
    unused = ('_test', '_ctypes_test', '_msi', '_tk', 'tk', 'tcl')
    for f in (base / 'DLLs').iterdir():
        if f.suffix in {'.pyd', '.dll'} and not f.name.startswith(unused):
            copy(f, py / 'DLLs' / f.name)
    skip = {'__pycache__', 'site-packages', 'test', 'tests', 'ensurepip', 'venv', 'idlelib',
            'tkinter', 'turtledemo', 'lib2to3', 'msilib'}
    for directory, dirs, files in os.walk(base / 'Lib'):
        dirs[:] = [d for d in dirs if d not in skip]
        for name in files:
            if name.endswith('.py') and name != 'turtle.py':
                f = Path(directory) / name
                copy(f, py / f.relative_to(base))
    # ._pth isolates from PYTHONHOME/PYTHONPATH, the registry, cwd and user site.
    # Enabling site on 3.12 can still load %APPDATA%/Python. Explicitly supply
    # the sibling script directory and the paths normally in pywin32.pth.
    config = py / 'python312._pth'
    config.write_text(
        'Lib\nDLLs\nLib/site-packages\nLib/site-packages/win32\n'
        'Lib/site-packages/win32/lib\n../helpers\n', encoding='ascii')
    shutil.copystat(__file__, config)


def keep_file(wheel, path):
    name, parts = path.name, path.parts
    rel = path.as_posix()
    if 'licenses' in parts or name.lower().startswith(('licen', 'copying', 'notice', 'copyright')):
        return True
    if parts[0].endswith('.dist-info'):
        return name in {'METADATA', 'WHEEL'}
    if wheel == 'pywin32':
        if parts[0] != 'win32com':
            return rel in WIN32_FILES
        com = len(parts) == 2 or parts[1] in {'client', 'server'}
        return com and path.suffix == '.py' and name not in {'combrowse.py', 'tlbrowse.py'}
    if parts[0] == 'PySide6':
        return False  # copied explicitly below, including versioned FFmpeg DLLs
    if parts[0] == 'shiboken6':
        return name in {'__init__.py', '_config.py', 'Shiboken.pyd', 'shiboken6.abi3.dll'}
    unused = {'__pycache__', 'tests', 'test', 'SelfTest', 'include', '_pyinstaller',
              'f2py', 'testing', '_examples', 'default-docx-template'}
    if not unused.isdisjoint(parts) or name in {'conftest.py', 'testutils.py', 'testTools.py',
                                               'doctestcompare.py', 'usedoctest.py'}:
        return False
    if wheel == 'numpy' and '_tests.' in name:
        return False
    # PDF2docx uses image operations, never OpenCV video I/O. PyMuPDF has a
    # native table finder when its optional ML layout analyzer is absent.
    if rel.startswith(('pymupdf/layout/', 'pymupdf/mupdf-devel/', 'pymupdf4llm/',
                       'cv2/opencv_videoio_', 'numpy/doc/', 'numpy/_core/lib/',
                       'lxml/includes/', 'lxml/objectify.', 'lxml/isoschematron/')):
        return False
    return path.suffix not in {'.pyc', '.pyi', '.typed', '.c', '.h', '.cpp', '.pxi', '.pxd',
                               '.pyx', '.pdb', '.lib', '.exe', '.bat', '.chm'}


def stage_packages(py):
    target = py / 'Lib/site-packages'
    for name in ('pythoncom312.dll', 'pywintypes312.dll'):
        copy(SITE / 'pywin32_system32' / name, py / name)
    for wheel in sorted(WHEELS):
        matches = list(SITE.glob(f'{wheel}-*.dist-info'))
        if len(matches) != 1:
            raise RuntimeError(f'Expected one installed {wheel} wheel in {SITE}, found {len(matches)}')
        info = matches[0]
        with (info / 'RECORD').open(encoding='utf-8', newline='') as stream:
            for filename, *_ in csv.reader(stream):
                path = Path(filename)
                if path.anchor or '..' in path.parts:  # e.g. entry points in ../../Scripts
                    continue
                if keep_file(wheel, path):
                    copy(SITE / path, target / path)
    qt = SITE / 'PySide6'
    for name in sorted(QT_FILES):
        copy(qt / name, target / 'PySide6' / name)
    for lib in ('avcodec', 'avformat', 'avutil', 'swresample', 'swscale'):
        (dll,) = qt.glob(f'{lib}-*.dll')
        copy(dll, target / 'PySide6' / dll.name)


PROBE = r'''
import sys, struct, ssl, sqlite3
from pathlib import Path
py = Path(sys.executable).resolve().parent
assert sys.version_info[:2] == (3, 12) and struct.calcsize('P') == 8
assert sys.flags.utf8_mode and sys.flags.isolated and sys.flags.no_site, sys.flags
assert Path(sys.prefix) == Path(sys.base_prefix) == py
assert all(Path(p).resolve().is_relative_to(py.parent) for p in sys.path), sys.path
import win32file, pythoncom, pywintypes
from win32com.client import Dispatch
import yt_dlp, openpyxl, pptx, docx, py7zr, pyzipper, pymupdf, cv2, numpy
from pdf2docx import Converter
assert cv2.countNonZero(numpy.eye(4, dtype=numpy.uint8)) == 4
import documents, utilities, discs, image_editor, player
from PySide6.QtWidgets import QApplication
from PySide6.QtCore import QLibraryInfo, QPluginLoader
app = QApplication([])
assert app.platformName() == 'offscreen'
plugins = Path(QLibraryInfo.path(QLibraryInfo.LibraryPath.PluginsPath)).resolve()
assert plugins == py / 'Lib/site-packages/PySide6/plugins', plugins
# Load the DLLs without creating a media player, audio output or device.
for dll in plugins.rglob('*.dll'):
    loader = QPluginLoader(str(dll))
    assert loader.load(), (dll, loader.errorString())
for mod in list(sys.modules.values()):
    f = getattr(mod, '__file__', None)
    if f and Path(f).is_absolute():
        assert Path(f).resolve().is_relative_to(py.parent), f
print('Isolated CPython', sys.version.split()[0], 'imports and offscreen plugins OK')
'''


def verify(cache, work):
    # Only this disposable cache gets sibling helpers. Never ship a second copy.
    for src in (ROOT / 'helpers').glob('*.py'):
        copy(src, cache / 'helpers' / src.name)
    (work / 'Python/Python312/site-packages').mkdir(parents=True)
    windows = os.environ['SystemRoot']
    env = dict(SystemRoot=windows, WINDIR=windows, PATH=str(Path(windows) / 'System32'),
               TEMP=str(work), TMP=str(work), USERPROFILE=str(work), HOME=str(work),
               APPDATA=str(work), LOCALAPPDATA=str(work), PYTHONHOME=str(work / 'missing'),
               PYTHONPATH=str(work), QT_QPA_PLATFORM='offscreen', QT_OPENGL='software',
               OPENBLAS_NUM_THREADS='1', OPENCV_OPENCL_RUNTIME='disabled')
    cmd = [cache / 'py/python.exe', '-X', 'utf8', '-B']
    subprocess.run([*cmd, '-'], input=PROBE.encode('utf-8'), cwd=work, env=env, check=True, timeout=90)
    sample = work / '校验 样本.txt'
    sample.write_bytes(b'abc')
    output = work / 'hash.txt'
    job = dict(id='t_hash', inputs=[str(sample)], out=str(output), cfg={})
    subprocess.run([*cmd, '-u', cache / 'helpers/run.py'], cwd=work, env=env, check=True,
                   input=json.dumps(job, ensure_ascii=False).encode('utf-8'), timeout=30)
    if hashlib.sha256(b'abc').hexdigest() not in output.read_text('utf-8'):
        raise RuntimeError('Worker hash mismatch')


def main():
    if os.name != 'nt' or STAGE.resolve() != STAGE:
        raise RuntimeError('Expected a local Windows build directory')
    STAGE.mkdir(parents=True, exist_ok=True)
    dest = STAGE / 'py'
    if dest.resolve() != dest or (dest.exists() and not (dest / 'python312._pth').is_file()):
        raise RuntimeError(f'Refusing to replace unrelated directory {dest}')
    with tempfile.TemporaryDirectory(prefix='build-', dir=STAGE) as folder:
        tmp = Path(folder)
        py = tmp / 'py'
        stage_cpython(py)
        stage_packages(py)
        cache = tmp / '迁移 cache'
        cache.mkdir()
        py.rename(cache / 'py')
        verify(cache, tmp / 'scratch')
        # Keep a known-good build if staging or verification failed.
        previous = tmp / 'previous'
        if dest.exists():
            dest.rename(previous)
        try:
            (cache / 'py').rename(dest)
        except OSError:
            if previous.exists():
                previous.rename(dest)
            raise
    files = [f for f in dest.rglob('*') if f.is_file()]
    total = sum(f.stat().st_size for f in files)
    qt = sum(f.stat().st_size for f in files if 'PySide6' in f.parts)
    print(f'{dest} | {len(files)} files | {total / 2**20:.2f} MiB (PySide6 {qt / 2**20:.2f} MiB)')


if __name__ == '__main__':
    main()
