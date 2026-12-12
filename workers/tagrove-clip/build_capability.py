"""Build V01 experimental encoder archive, separate from the approved OCR pack.
Reuses only pinned CPython, ORT, NumPy/Pillow and transitive runtime assets.
No export dependencies (Torch, Transformers, ONNX) ship in this archive.
"""
from pathlib import Path
import json,hashlib,shutil,zipfile
root=Path(__file__).resolve().parents[2];source=Path(__file__).parent;qa=root/'qa/visual-encoder';out=qa/'private-capability'
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
ocr=root/'qa/ocr-worker/tagrove-ocr-windows-x64-v1.sqvisionpack'
assert sha(ocr)=='a7661827c6bf9183d70b1e4f7d7c7274a2107f33a207f6b8ede66c32d910c488'
assert not out.exists(),'Use a fresh capability output; do not overwrite earlier evidence'
out.mkdir()
allowed=('PIL','pillow-','numpy','onnxruntime','flatbuffers','google','protobuf-','packaging')
with zipfile.ZipFile(ocr) as z:
    for n in z.namelist():
        parts=Path(n).parts
        if n.startswith('site-packages/onnxruntime/') and not (n=='site-packages/onnxruntime/__init__.py' or n.startswith('site-packages/onnxruntime/capi/')):continue
        if n.startswith('runtime/') or (len(parts)>1 and parts[0]=='site-packages' and any(parts[1]==a or parts[1].startswith(a) for a in allowed)):
            assert not Path(n).is_absolute() and '..' not in parts
            p=out/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(z.read(n))
for name in ['image.onnx','text.onnx','vocab.txt','config.json','preprocessor_config.json']:
    shutil.copyfile(qa/'encoder'/name,out/name)
for name in ['preprocess.py','worker.py']:
    shutil.copyfile(source/name,out/name)
licenses=out/'licenses';licenses.mkdir()
for name in ['MIT-LICENSE.txt.reference','bert_tokenizer.py.reference','APACHE-2.0.txt']:
    shutil.copyfile(source/name,licenses/name)
shutil.copyfile(qa/'downloads/README.md',licenses/'official-model-card.md')
shutil.copyfile(source/'sources.lock.json',out/'sources.lock.json')
(out/'THIRD_PARTY_NOTICES.txt').write_text('Experimental Tagrove paired encoder.\nOFA-Sys Chinese-CLIP source/model provenance: licenses/official-model-card.md and licenses/MIT-LICENSE.txt.reference.\nBERT tokenizer reference: Apache-2.0 header retained in licenses/bert_tokenizer.py.reference. Runtime reimplementation in preprocess.py.\nCPython: PSF; runtime/LICENSE.txt. ONNX Runtime: MIT, NumPy: BSD, Pillow: HPND; all wheel dist-info licenses retained.\nNo Torch, Transformers, ONNX export library, OCR model, or remote downloader is included.\n',encoding='utf-8')
files=[{'path':p.relative_to(out).as_posix(),'bytes':p.stat().st_size,'sha256':sha(p)} for p in sorted(out.rglob('*')) if p.is_file()]
space={'model':'OFA-Sys/chinese-clip-vit-base-patch16','revision':'36e679e65c2a2fead755ae21162091293ad37834','sourceWeightSha256':'7b7b583c210c867410bc6bdb8a55fe14eec62999e0a9ea31ff222dc501f9cfbe','precision':'fp32','opset':17,'dimension':512,'contextLength':52,'preprocess':'tagrove-cnclip-exif-rgb-square224-v1','tokenizer':'original-bert-wordpiece-lowercase-maxword200-v1','versions':{'python':'3.13.17','unicode':'15.1.0','pillow':'13.0.0','numpy':'2.5.4','onnxruntime':'1.31.0'},'assetSha256':{f['path']:f['sha256'] for f in files if f['path'] in ['image.onnx','text.onnx','vocab.txt','config.json','preprocessor_config.json','preprocess.py','worker.py']}}
space_id=hashlib.sha256(json.dumps(space,sort_keys=True,separators=(',',':')).encode()).hexdigest()
manifest={'format':1,'protocol':1,'experimental':True,'platform':'windows-x64','dimension':512,'contextLength':52,'spaceId':space_id,'space':space,'files':files}
data=json.dumps(manifest,sort_keys=True,separators=(',',':')).encode();(out/'encoder.manifest.json').write_bytes(data)
(source/'encoder.manifest.json').write_bytes(data)
dest=qa/'tagrove-clip-v01-windows-x64.sqclippack'
with zipfile.ZipFile(dest,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=3) as z:
    for p in sorted(out.rglob('*')):
        if p.is_file():
            info=zipfile.ZipInfo(p.relative_to(out).as_posix(),date_time=(2026,10,27,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED;z.writestr(info,p.read_bytes())
report={'archive':dest.relative_to(root).as_posix(),'bytes':dest.stat().st_size,'expandedBytes':sum(f['bytes'] for f in files)+len(data),'sha256':sha(dest),'manifestSha256':hashlib.sha256(data).hexdigest(),'spaceId':space_id,'fileCount':len(files)+1,'hasTorch':any('torch' in f['path'].lower() or 'transformers' in f['path'].lower() for f in files)}
assert not report['hasTorch']
(qa/'build.json').write_text(json.dumps(report,indent=2),encoding='utf-8');print(json.dumps(report,indent=2))
