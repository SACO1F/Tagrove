"""Developer host preflight. Pin manifest digest out of band before executing DLLs."""
import hashlib,json,stat
from pathlib import Path
def sha(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for data in iter(lambda:f.read(1024*1024),b''):h.update(data)
    return h.hexdigest()

def verify(root,expected):
    root=Path(root)
    def ordinary(p):
        m=p.lstat()
        if p.is_symlink() or getattr(m,'st_file_attributes',0)&getattr(stat,'FILE_ATTRIBUTE_REPARSE_POINT',0):raise ValueError('REPARSE_POINT')
    ordinary(root)
    manifest=root/'encoder.manifest.json';ordinary(manifest)
    if manifest.stat().st_size>2*1024*1024 or sha(manifest)!=expected:raise ValueError('UNAPPROVED_MANIFEST')
    data=json.loads(manifest.read_text(encoding='utf-8'))
    if data['format']!=1 or data['platform']!='windows-x64' or len(data['files'])>10000:raise ValueError('CAPABILITY_FORMAT')
    names={'encoder.manifest.json'}
    for f in data['files']:
        n=f['path']
        if Path(n).is_absolute() or any(x in n for x in ('..','\\',':')) or n.casefold() in names:raise ValueError('ASSET_PATH')
        names.add(n.casefold());p=root/n
        for parent in [p,*p.parents]:
            ordinary(parent)
            if parent==root:break
        if not p.is_file() or p.stat().st_size!=f['bytes'] or sha(p)!=f['sha256']:raise ValueError('ASSET_HASH')
    seen=set()
    for p in root.rglob('*'):
        ordinary(p)
        if p.is_file():seen.add(p.relative_to(root).as_posix().casefold())
    if seen!=names:raise ValueError('EXTRA_ASSET')
    return data
