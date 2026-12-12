"""Developer-only, exact-revision public source fetch. End-user runtime never imports this."""
from pathlib import Path
import json,hashlib,urllib.request,shutil,uuid
root=Path(__file__).resolve().parents[2];source=Path(__file__).parent;downloads=root/'qa/visual-encoder/downloads';downloads.mkdir(parents=True,exist_ok=True)
lock=json.loads((source/'sources.lock.json').read_text())
def sha(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
    return h.hexdigest()
for asset in lock['assets']:
    path=downloads/asset['path']
    assert path.parent==downloads and asset['url'].startswith('https://huggingface.co/OFA-Sys/chinese-clip-vit-base-patch16/resolve/'+lock['modelRevision']+'/')
    if path.exists() and path.stat().st_size==asset['bytes'] and sha(path)==asset['sha256']:continue
    partial=downloads/(asset['path']+'.part-'+str(uuid.uuid4()))
    with urllib.request.urlopen(asset['url'],timeout=180) as response,partial.open('xb') as output:
        shutil.copyfileobj(response,output,length=1024*1024)
    assert partial.stat().st_size==asset['bytes'] and sha(partial)==asset['sha256'],asset['path']
    if path.exists():path.rename(downloads/(asset['path']+'.previous-'+str(uuid.uuid4())))
    partial.rename(path)
    print(asset['path'],asset['sha256'],flush=True)
