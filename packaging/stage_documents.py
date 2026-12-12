"""Stage the two extracted Windows converters using only the standard library.

    python packaging/stage_documents.py

Only .local/pkg/docs/runtime/{office,calibre} are rebuilt. Keep the entry point
paths used by helpers/documents.py. Copy files independently of the originals.
"""

from pathlib import Path
import shutil
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "runtime"
STAGE = ROOT / ".local/pkg/docs/runtime"
CALIBRE = Path("PFiles64/Calibre2")
LOCALES = CALIBRE / "app/resources/localization/locales.zip"
LANGUAGES = {"en-US", "zh-CN", "zh-TW"}

# mergedlo.dll links even the importers for several uncommon formats, the JVM
# bridge, Skia, PDFium and the Firebird client. Keep native libraries by default.
OFFICE_SKIP_DLLS = {
    "abplo", "dbplo", "engine12", "hsqldb", "inprocserv", "java_uno", "jdbclo",
    "jpipe", "jpipx", "juh", "juhx", "jumplistlo", "languagetoollo", "libpq",
    "migrationoo2lo", "migrationoo3lo", "officebean", "pcrlo", "pdfimportlo",
    "postgresql-sdbc-impllo", "presentationminimizerlo", "so_activex", "unopkgapp",
    "updatecheckuilo", "updchklo", "vbaobjlo", "vbaswobjlo",
}


def office_path(rel):
    """Return the destination relative to office, or None to omit a file."""
    top, *parts = rel.parts
    name = rel.name
    if not parts:
        if name in {"CREDITS.fodt", "LICENSE.html", "license.txt", "NOTICE"}:
            return rel
    elif top == "presets" and parts[0] == "config":
        # A first-run headless profile still has to be seeded from presets.
        return rel
    elif top == "System64" and rel.suffix == ".dll":
        # The administrative MSI layout puts the VC runtime outside the DLL path.
        return Path("program") / name
    elif top == "Fonts" and name.startswith(("opens___", "Caladea-", "Carlito-", "Liberation")):
        return Path("share/fonts/truetype") / name
    elif top == "program":
        if parts[0] in {"types", "opengl", "opencl"} or parts == ["services", "services.rdb"]:
            return rel
        if parts[0] == "resource" and parts[1].replace("_", "-") in LANGUAGES:
            return rel
        if len(parts) != 1:
            return None
        stem = rel.stem.lower()
        if rel.suffix == ".dll":
            if stem not in OFFICE_SKIP_DLLS and not stem.startswith(("python", "cli_", "policy.", "spsupp_")):
                return rel
        elif name in {"soffice.exe", "soffice.bin", "soffice.com", "types.rdb", "services.rdb",
                      "javavendors.xml", "opencltest.exe", "gpgme-w32spawn.exe"}:
            return rel
        elif rel.suffix == ".ini" and name not in {"updater.ini", "pythonloader.uno.ini"}:
            return rel
    elif top == "share":
        # Headless Writer/Calc/Impress also instantiate .ui resources when loading
        # documents. XML layouts alone cause load failures, even with exit code 0.
        if parts[:2] == ["config", "soffice.cfg"] or parts == ["config", "images_colibre.zip"]:
            return rel
        if parts[0] == "registry" and rel.suffix == ".xcd":
            if parts[1] == "res":
                return rel if rel.stem.rsplit("_", 1)[-1] in LANGUAGES else None
            if name.startswith("Langpack-"):
                return rel if rel.stem.removeprefix("Langpack-") in LANGUAGES else None
            if rel.stem not in {"librelogo", "onlineupdate", "pdfimport", "postgresql", "reportbuilder"}:
                return rel
        elif parts[0] in {"calc", "dtd", "filter", "liblangtag", "numbertext", "opengl",
                          "palette", "skia", "svx", "theme_definitions", "themes"}:
            return rel
    return None


# EPUB, MOBI and AZW3 don't need the Chromium-based PDF *writer*. Keep the
# Poppler tools for PDF input, image codecs, archive readers and worker process.
QT_MODULES = {"Core", "Gui", "Widgets", "Network", "PrintSupport", "Svg", "SvgWidgets", "Xml"}
CALIBRE_SKIP = (
    "qtwebengine", "opengl32sw", "d3dcompiler_", "onnxruntime", "directml", "piper.",
    "seq2seq.", "espeak-", "langtool.", "hunspell.", "libhunspell.", "hyphen.",
    "avcodec-", "avdevice-", "avfilter-", "avformat-", "avutil-", "swresample-", "swscale-",
    "ffmpeg.", "_test", "_ctypes_test.", "calibre-eject.", "calibre-file-dialog.", "pyshellext.",
)


def calibre_path(rel):
    if not rel.is_relative_to(CALIBRE):
        return None
    path = rel.relative_to(CALIBRE)
    if path.as_posix() in {"LICENSE", "ebook-convert.exe", "calibre-parallel.exe"}:
        return rel
    if len(path.parts) < 3 or path.parts[0] != "app":
        return None
    _, folder, item, *_ = path.parts
    if folder == "bin":
        for prefix in ("Qt6", "pyqt6.Qt"):
            if path.stem.startswith(prefix):
                return rel if path.stem.removeprefix(prefix) in QT_MODULES else None
        if not item.lower().startswith(CALIBRE_SKIP):
            return rel
    elif folder == "plugins":
        if item in {"imageformats", "iconengines", "tls", "styles"} or path.name in {"qwindows.dll", "qoffscreen.dll"}:
            return rel
    elif folder == "resources":
        if item in {"fonts", "jacket", "localization", "templates", "calibre-mimetypes.xml",
                    "common-english-words.txt", "default_tweaks.py", "icons.rcc", "mime.types",
                    "scripts.calibre_msgpack", "user-agent-data.json"}:
            return rel
    return None


def copy_locales(src, dst):
    # English is built in. Filter only the staged translation archive, leaving
    # the frozen Python package and the bytes of the retained catalogs intact.
    with ZipFile(src) as original, ZipFile(dst, "x") as reduced:
        for item in original.infolist():
            if item.filename.startswith(("zh_", "zh/", "en_", "en/")):
                reduced.writestr(item, original.read(item))
        for lang in ("zh_CN", "zh_TW"):
            reduced.getinfo(f"{lang}/messages.mo")


def stage(name, select):
    src, dst = SOURCE / name, STAGE / name
    if name not in {"office", "calibre"} or dst.resolve() != dst or src.resolve() != src:
        raise ValueError(f"Unexpected runtime path: {src} -> {dst}")
    if dst.exists():
        shutil.rmtree(dst)
    before = after = count = 0
    for source in src.rglob("*"):
        if not source.is_file():
            continue
        before += source.stat().st_size
        rel = select(source.relative_to(src))
        if rel is None:
            continue
        target = dst / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if rel == LOCALES:
            copy_locales(source, target)
        else:
            # The extracted Calibre files are read-only. Do not inherit that flag.
            shutil.copyfile(source, target)
        after += target.stat().st_size
        count += 1
    print(f"{dst}  {count:,} files  {before/2**20:.2f} -> {after/2**20:.2f} MiB")
    return before, after


def main():
    # Fail before clearing a previous build if the extracted payload is absent.
    for file in ("office/program/soffice.exe", "office/program/soffice.bin", "office/program/mergedlo.dll",
                 "office/share/registry/main.xcd", "office/LICENSE.html", "office/license.txt", "office/NOTICE",
                 Path("calibre") / CALIBRE / "ebook-convert.exe", Path("calibre") / CALIBRE / "LICENSE",
                 Path("calibre") / CALIBRE / "app/bin/python-lib.bypy.frozen", Path("calibre") / LOCALES):
        if not (SOURCE / file).is_file():
            raise FileNotFoundError(SOURCE / file)
    office = stage("office", office_path)
    calibre = stage("calibre", calibre_path)
    before, after = map(sum, zip(office, calibre))
    print(f"Total: {after:,} bytes ({after/2**20:.2f} MiB), saved {1-after/before:.1%}")


if __name__ == "__main__":
    main()
