"""Build the pinned, offline Windows x64 pack; never install into system Python."""
from pathlib import Path
import json,zipfile,hashlib,urllib.request,sys,tempfile,shutil
root=Path(__file__).resolve().parents[2]
source=Path(__file__).parent
qa=root/'qa/ocr-worker';downloads=qa/'downloads';downloads.mkdir(parents=True,exist_ok=True)
lock=json.loads((source/'sources.lock.json').read_text())
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory(prefix='pack-',dir=qa) as temp:
 out=Path(temp)
 for asset in lock['assets']:
  p=downloads/asset['filename']
  if not p.exists():
   with urllib.request.urlopen(asset['url'],timeout=120) as response,p.open('wb') as f:shutil.copyfileobj(response,f)
  assert sha(p)==asset['sha256'],asset['filename']
  target=out/('runtime' if asset['name']=='cpython' else 'site-packages');target.mkdir(exist_ok=True)
  with zipfile.ZipFile(p) as z:
   for n in z.namelist():
    assert not n.startswith(('/','\\')) and '..' not in Path(n).parts
   z.extractall(target)
 (out/'runtime/python313._pth').write_text('python313.zip\n.\n../site-packages\nimport site\n',encoding='ascii')
 shutil.copyfile(source/'worker.py',out/'worker.py')
 shutil.copyfile(source/'sources.lock.json',out/'sources.lock.json')
 (out/'THIRD_PARTY_NOTICES.txt').write_text('Tagrove optional offline OCR capability.\nCPython: Python Software Foundation License; runtime/LICENSE.txt.\nRapidOCR and PaddleOCR-derived model artifacts: Apache-2.0; site-packages/rapidocr-3.10.0.dist-info/licenses/LICENSE and MODEL_LICENSES.md.\nONNX Runtime: MIT; package license retained. All wheel dist-info metadata and license files are preserved for runtime dependencies. No model weights have been modified.\n',encoding='utf-8')
 files=[]
 for p in sorted(out.rglob('*')):
  if p.is_file():files.append({'path':p.relative_to(out).as_posix(),'bytes':p.stat().st_size,'sha256':sha(p)})
 manifest={'format':1,'protocol':1,'id':'tagrove-ocr-windows-x64-v1','platform':'windows-x64','engine':'rapidocr-3.10.0-ppocrv6-small-ort1.31.0','python':'runtime/python.exe','worker':'worker.py','files':files}
 data=json.dumps(manifest,sort_keys=True,separators=(',',':')).encode('utf-8');digest=hashlib.sha256(data).hexdigest()
 (source/'capability.manifest.json').write_bytes(data)
 (root/'src-tauri/vision-pack.sha256').write_text(digest+'\n',encoding='ascii')
 dest=qa/'tagrove-ocr-windows-x64-v1.sqvisionpack'
 with zipfile.ZipFile(dest,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
  for p in sorted(out.rglob('*')):
   if p.is_file():
    info=zipfile.ZipInfo(p.relative_to(out).as_posix(),date_time=(2026,10,25,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED;z.writestr(info,p.read_bytes())
  info=zipfile.ZipInfo('manifest.json',date_time=(2026,10,25,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED;z.writestr(info,data)
 (qa/'build.json').write_text(json.dumps({'path':str(dest),'bytes':dest.stat().st_size,'expandedBytes':sum(f['bytes'] for f in files),'fileCount':len(files),'sha256':sha(dest),'manifestSha256':digest},indent=2)+'\n')
 print((qa/'build.json').read_text())
