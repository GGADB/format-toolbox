"""Build the offline, lazy-loading Windows executable. Run after both staging scripts."""
from pathlib import Path
import argparse, json, hashlib, os, shutil, subprocess, tempfile, struct, sys

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / '.local'
PROGRAM = ROOT / 'packaging/7zr.exe'
ARCHIVES = LOCAL / 'archives'
STAGE = LOCAL / 'pkg'
FFMPEG = ROOT / 'runtime/ffmpeg/btbn-703dcc25b9/bin/ffmpeg.exe'
FFMPEG_SHA256 = '070be6f5202e71a5e0bec88312230eebf2708f9b9ee3694596babf20902dddd2'
PARTS = {'media': ('media',['bin','LICENSE','README.txt']), 'python':('python',['py','helpers','notices']),
         'office':('docs',['runtime/office']), 'calibre':('docs',['runtime/calibre'])}

def digest(path):
    with open(path, 'rb') as fp:
        return hashlib.file_digest(fp,'sha256').hexdigest()

def update(src, dst):
    dst.parent.mkdir(parents=True,exist_ok=True)
    if not dst.exists() or digest(src)!=digest(dst):
        shutil.copy2(src,dst)

def prepare(name):
    if name == 'media':
        if not FFMPEG.is_file():
            raise FileNotFoundError(f'{FFMPEG} missing; see the portable build instructions in README.md')
        if digest(FFMPEG) != FFMPEG_SHA256:
            raise ValueError(f'{FFMPEG} does not match the FFmpeg build documented in packaging/ffmpeg/README.txt')
        media = STAGE / 'media'
        update(FFMPEG, media / 'bin/ffmpeg.exe')
        update(ROOT / 'packaging/licenses/GPL-3.0-only.txt', media / 'LICENSE')
        update(ROOT / 'packaging/ffmpeg/README.txt', media / 'README.txt')
    if name=='python':
        for src in sorted((ROOT/'helpers').glob('*.py')):
            update(src,STAGE/'python/helpers'/src.name)
        notices = STAGE / 'python/notices'
        for relative_path in ('LICENSE', 'assets/LICENSE-lucide.txt', 'helpers/requirements.txt', 'packaging/NOTICE.md'):
            src = ROOT / relative_path
            update(src, notices / src.name)
        for src in sorted((ROOT / 'packaging/licenses').glob('*.txt')):
            update(src, notices / 'licenses' / src.name)

COMPRESSION = ['-mx=9','-md=64m','-mfb=128','-mmt=2','-ms=on','-mqs=on']

def pack(name,force):
    prepare(name)
    base,parts=PARTS[name]; base=STAGE/base
    files=[]
    for part in parts:
        path=base/part
        if not path.exists(): raise FileNotFoundError(path)
        files.extend(sorted(p for p in path.rglob('*') if p.is_file()) if path.is_dir() else [path])
    sig=hashlib.sha256(' '.join(COMPRESSION).encode('ascii'))
    for f in files:
        sig.update(f.relative_to(base).as_posix().encode()); sig.update(struct.pack('<QQ', f.stat().st_size, f.stat().st_mtime_ns))
    target=ARCHIVES/(name+'.7z'); manifest=target.with_suffix('.manifest')
    if not force and target.exists() and manifest.exists() and manifest.read_text()==sig.hexdigest():return target
    print('Packing',name,'...',flush=True)
    with tempfile.TemporaryDirectory(dir=ARCHIVES) as d:
        temp=Path(d)/target.name
        subprocess.run([PROGRAM,'a','-t7z',*COMPRESSION,'-bsp0','-y',temp,*parts],cwd=base,check=True)
        subprocess.run([PROGRAM,'t','-bsp0',temp],cwd=base,check=True,stdout=subprocess.DEVNULL)
        temp.replace(target)
    manifest.write_text(sig.hexdigest())
    return target

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--binary',type=Path,default=Path(os.environ.get('CARGO_TARGET_DIR',Path(os.environ['LOCALAPPDATA'])/'rsf-build'))/'release/rs-factory.exe')
    parser.add_argument('--output',type=Path,default=ROOT.parent/'格式工具箱.exe')
    parser.add_argument('--only',nargs='+',choices=tuple(PARTS))
    parser.add_argument('--repack',action='store_true')
    edition=parser.add_mutually_exclusive_group()
    edition.add_argument('--lite',action='store_true',help='Embed media only; use verified external document components')
    edition.add_argument('--office',action='store_true',help='Embed media, PDF and Office; leave ebooks optional')
    args=parser.parse_args();ARCHIVES.mkdir(parents=True,exist_ok=True)
    if digest(PROGRAM)!='256feca8e274e5da655e2a284fabafd9f554365eb164862089dacd4e8276d282':raise ValueError('Unexpected 7zr build')
    parts=['media'] if args.lite else ['media','python','office'] if args.office else PARTS
    archives={name:pack(name,args.repack) for name in args.only or parts}
    if args.only:return
    output=args.output.resolve();output.parent.mkdir(parents=True,exist_ok=True)
    if (args.lite or args.office) and output==ROOT.parent/'格式工具箱.exe':
        raise ValueError('Use a separate --output for the selected edition')
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        binary=Path(temp)/output.name
        shutil.copyfile(args.binary,binary)
        index={}
        with binary.open('ab') as fp:
            for name,file in archives.items():
                index[name]=dict(offset=fp.tell(),size=file.stat().st_size,sha=digest(file))
                with file.open('rb') as part:shutil.copyfileobj(part,fp,2**20)
            data=json.dumps(index,separators=(',',':')).encode('ascii');fp.write(data);fp.write(struct.pack('<Q',len(data))+b'FTBX0001')
        binary.replace(output)
    print(output,output.stat().st_size,digest(output))
    prefix='lite-' if args.lite else 'office-' if args.office else ''
    (ARCHIVES/(prefix+'index.json')).write_text(json.dumps(index,indent=2))

if __name__=='__main__':main()
