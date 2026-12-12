"""Build the offline, lazy-loading Windows executable. Run after both staging scripts."""
from pathlib import Path
import argparse, json, hashlib, os, shutil, subprocess, tempfile, struct, sys

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / '.local'
PROGRAM = ROOT / 'packaging/7zr.exe'
ARCHIVES = LOCAL / 'archives'
STAGE = LOCAL / 'pkg'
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
    if name=='media':
        src=next((ROOT/'runtime/ffmpeg').glob('*/bin/ffmpeg.exe')).parents[1]
        for path in ('bin/ffmpeg.exe','LICENSE','README.txt'):
            update(src/path, STAGE/'media'/path)
    if name=='python':
        for src in sorted((ROOT/'helpers').glob('*.py')):
            update(src,STAGE/'python/helpers'/src.name)
        notices = STAGE / 'python/notices'
        for relative_path in ('LICENSE', 'assets/LICENSE-lucide.txt', 'helpers/requirements.txt', 'packaging/NOTICE.md'):
            src = ROOT / relative_path
            update(src, notices / src.name)
        for src in sorted((ROOT / 'packaging/licenses').glob('*.txt')):
            update(src, notices / 'licenses' / src.name)

def pack(name,force):
    prepare(name)
    base,parts=PARTS[name]; base=STAGE/base
    files=[]
    for part in parts:
        path=base/part
        if not path.exists(): raise FileNotFoundError(path)
        files.extend(sorted(p for p in path.rglob('*') if p.is_file()) if path.is_dir() else [path])
    sig=hashlib.sha256()
    for f in files:
        sig.update(f.relative_to(base).as_posix().encode()); sig.update(struct.pack('<QQ', f.stat().st_size, f.stat().st_mtime_ns))
    target=ARCHIVES/(name+'.7z'); manifest=target.with_suffix('.manifest')
    if not force and target.exists() and manifest.exists() and manifest.read_text()==sig.hexdigest():return target
    print('Packing',name,'...',flush=True)
    with tempfile.TemporaryDirectory(dir=ARCHIVES) as d:
        temp=Path(d)/target.name
        subprocess.run([PROGRAM,'a','-t7z','-mx=7','-mmt=3','-ms=on','-bsp0','-y',temp,*parts],cwd=base,check=True)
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
    args=parser.parse_args();ARCHIVES.mkdir(parents=True,exist_ok=True)
    if digest(PROGRAM)!='256feca8e274e5da655e2a284fabafd9f554365eb164862089dacd4e8276d282':raise ValueError('Unexpected 7zr build')
    archives={name:pack(name,args.repack) for name in args.only or PARTS}
    if args.only:return
    output=args.output.resolve();output.parent.mkdir(parents=True,exist_ok=True)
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
    (ARCHIVES/'index.json').write_text(json.dumps(index,indent=2))

if __name__=='__main__':main()
