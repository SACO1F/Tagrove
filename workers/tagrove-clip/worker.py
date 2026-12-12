"""Experimental V01 CPU encoder, one bounded JSONL request per private child.
No Torch, Transformers, downloader, arbitrary model path or remote URL at runtime.
"""
import sys,json,base64,io,socket,hashlib,contextlib,time,platform,unicodedata
from pathlib import Path
def offline(*args,**kwargs):raise RuntimeError('OFFLINE_ONLY')
socket.create_connection=offline
socket.socket.connect=offline
socket.socket.connect_ex=offline
MAX_REQUEST=12*1024*1024
MAX_RESPONSE=64*1024

def digest(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
    return h.hexdigest()

def load_contract(root):
    manifest=json.loads((root/'encoder.manifest.json').read_text(encoding='utf-8'))
    if manifest['format']!=1 or manifest['dimension']!=512 or manifest['contextLength']!=52:raise ValueError('MODEL_CONTRACT')
    descriptor=manifest['space']
    if descriptor['dimension']!=512 or descriptor['contextLength']!=52 or descriptor['precision']!='fp32':raise ValueError('SPACE_CONTRACT')
    space=hashlib.sha256(json.dumps(descriptor,sort_keys=True,separators=(',',':')).encode()).hexdigest()
    if manifest['spaceId']!=space:raise ValueError('SPACE_MISMATCH')
    for f in manifest['files']:
        name=f['path'];path=root/name
        if Path(name).is_absolute() or any(x in name for x in ('..','\\',':')) or path.is_symlink() or not path.is_file():raise ValueError('ASSET_PATH')
        if path.stat().st_size!=f['bytes'] or digest(path)!=f['sha256']:raise ValueError('ASSET_HASH')
    for name in ('image.onnx','text.onnx','vocab.txt','preprocess.py','worker.py'):
        if not any(f['path']==name for f in manifest['files']):raise ValueError('MISSING_ASSET')
    for name,expected in descriptor['assetSha256'].items():
        if not any(f['path']==name and f['sha256']==expected for f in manifest['files']):raise ValueError('UNPAIRED_ASSET')
    return manifest

def process(q):
    if not isinstance(q,dict) or set(q)-{'protocol','id','generation','op','text','imagePng','spaceId'}:raise ValueError('INVALID_REQUEST')
    if type(q.get('protocol')) is not int or q.get('protocol')!=1 or q.get('op') not in ('probe','encodeText','encodeImage'):raise ValueError('INVALID_OPERATION')
    if not isinstance(q.get('id'),str) or not 1<=len(q['id'])<=128 or type(q.get('generation')) is not int or q['generation']<0:raise ValueError('INVALID_IDENTITY')
    if ('text' in q)!=(q['op']=='encodeText') or ('imagePng' in q)!=(q['op']=='encodeImage'):raise ValueError('INVALID_PAYLOAD')
    root=Path(__file__).resolve().parent
    with contextlib.redirect_stdout(sys.stderr):
        start=time.perf_counter();manifest=load_contract(root)
        if q.get('spaceId')!=manifest['spaceId']:raise ValueError('SPACE_MISMATCH')
        sys.path.insert(0,str(root))
        import onnxruntime as ort
        import numpy as np
        import PIL
        from PIL import Image
        from preprocess import Tokenizer,image_tensor,normalized
        actual={'python':platform.python_version(),'unicode':unicodedata.unidata_version,'pillow':PIL.__version__,'numpy':np.__version__,'onnxruntime':ort.__version__}
        if actual!=manifest['space']['versions']:raise ValueError('RUNTIME_VERSION')
        ort.disable_telemetry_events()
        if q['op']=='probe':return {'spaceId':manifest['spaceId'],'dimension':512,'contextLength':52,'provider':'CPUExecutionProvider','runtime':ort.__version__,'experimental':True}
        truncated=False
        if q['op']=='encodeText':
            inputs,truncated=Tokenizer(root/'vocab.txt').encode(q['text']);side='text'
        else:
            raw=base64.b64decode(q['imagePng'],validate=True)
            if len(raw)>8*1024*1024:raise ValueError('IMAGE_LIMIT')
            with Image.open(io.BytesIO(raw)) as img:
                if img.format!='PNG':raise ValueError('PNG_REQUIRED')
                inputs={'pixel_values':image_tensor(img)}
            side='image'
        options=ort.SessionOptions();options.intra_op_num_threads=2;options.inter_op_num_threads=1
        session=ort.InferenceSession(str(root/(side+'.onnx')),sess_options=options,providers=['CPUExecutionProvider'])
        vector=normalized(session.run(['embedding'],inputs)[0])
        return {'spaceId':manifest['spaceId'],'dimension':512,'side':side,'vector':vector[0].tolist(),'truncated':truncated,'elapsedMs':round((time.perf_counter()-start)*1000,3),'runtime':ort.__version__,'provider':session.get_providers()[0]}

def main():
    q={}
    try:
        raw=sys.stdin.buffer.readline(MAX_REQUEST+1)
        if len(raw)>MAX_REQUEST or not raw.endswith(b'\n'):raise ValueError('REQUEST_LIMIT')
        q=json.loads(raw);result=process(q)
        response={'protocol':1,'id':q['id'],'generation':q['generation'],'ok':True,'result':result,'error':None}
    except Exception as e:
        print(type(e).__name__+': '+str(e)[:500],file=sys.stderr)
        response={'protocol':1,'id':q.get('id','') if isinstance(q,dict) else '', 'generation':q.get('generation',0) if isinstance(q,dict) else 0,'ok':False,'result':None,'error':'CLIP_WORKER_FAILED'}
    line=json.dumps(response,ensure_ascii=False,allow_nan=False,separators=(',',':')).encode()
    if len(line)>MAX_RESPONSE:raise ValueError('RESPONSE_LIMIT')
    sys.stdout.buffer.write(line+b'\n');sys.stdout.buffer.flush()
if __name__=='__main__':main()
