"""Experimental finite text worker. Never installed or invoked by production."""
import sys,json,time,queue,threading,hashlib
from pathlib import Path
CAP=Path(sys.argv[1]).resolve()
MAX_LINE=65536
def emit(value):
    value["executionId"]=sys.argv[2]
    data=json.dumps(value,allow_nan=False,separators=(',',':')).encode()+b'\n'
    if len(data)>MAX_LINE:raise ValueError('OUTPUT_LIMIT')
    sys.stdout.buffer.write(data);sys.stdout.buffer.flush()
def read():
    raw=sys.stdin.buffer.readline(MAX_LINE+1)
    if not raw or len(raw)>MAX_LINE or not raw.endswith(b'\n'):raise ValueError('INPUT_LIMIT')
    return json.loads(raw)
def main():
    hello=read()
    if set(hello)!={'protocol','generation','leaseMs','idleMs','maxRequests'} or type(hello['protocol']) is not int or hello['protocol']!=1:raise ValueError('BOOTSTRAP')
    for key,low,high in [('generation',0,2**53),('leaseMs',10000,60000),('idleMs',100,30000),('maxRequests',1,16)]:
        if type(hello[key]) is not int or not low<=hello[key]<=high:raise ValueError('BOOTSTRAP_LIMIT')
    generation=hello['generation'];deadline=time.monotonic()+hello['leaseMs']/1000
    assert hashlib.sha256((CAP/'encoder.manifest.json').read_bytes()).hexdigest()=='66c053a8b6b202a283e948385709595e3890c444a352db4ca782fd30b8be54df'
    sys.path.insert(0,str(CAP))
    from worker import load_contract
    contract=load_contract(CAP)
    import onnxruntime as ort
    import numpy as np
    import PIL,platform,unicodedata
    assert {"python":platform.python_version(),"unicode":unicodedata.unidata_version,"pillow":PIL.__version__,"numpy":np.__version__,"onnxruntime":ort.__version__}==contract["space"]["versions"]
    from preprocess import Tokenizer,normalized
    ort.disable_telemetry_events();options=ort.SessionOptions();options.intra_op_num_threads=2;options.inter_op_num_threads=1
    session=ort.InferenceSession(str(CAP/'text.onnx'),sess_options=options,providers=['CPUExecutionProvider']);tokenizer=Tokenizer(CAP/'vocab.txt')
    incoming=queue.Queue(maxsize=1)
    def reader():
        while True:
            try:value=read()
            except Exception as e:incoming.put(e);return
            incoming.put(value)
    threading.Thread(target=reader,daemon=True).start()
    emit({'protocol':1,'ready':True,'generation':generation,'spaceId':contract['spaceId']})
    seen=set()
    for _ in range(hello['maxRequests']):
        remaining=deadline-time.monotonic()
        if remaining<=0:return
        try:q=incoming.get(timeout=min(remaining,hello['idleMs']/1000))
        except queue.Empty:return
        if isinstance(q,Exception):raise q
        if time.monotonic()>=deadline:return
        if not isinstance(q,dict) or set(q)!={'protocol','id','generation','op','text'}:raise ValueError('REQUEST_FIELDS')
        if type(q['protocol']) is not int or q['protocol']!=1 or type(q['generation']) is not int or q['generation']!=generation:raise ValueError('REQUEST_GENERATION')
        if not isinstance(q['id'],str) or not 1<=len(q['id'])<=128 or q['id'] in seen:raise ValueError('REQUEST_ID')
        if q['op']!='encodeText' or not isinstance(q['text'],str) or len(q['text'])>8192:raise ValueError('REQUEST_PAYLOAD')
        seen.add(q['id']);inputs,truncated=tokenizer.encode(q['text']);vector=normalized(session.run(['embedding'],inputs)[0])[0]
        if time.monotonic()>=deadline:return
        emit({'protocol':1,'id':q['id'],'generation':generation,'ok':True,'spaceId':contract['spaceId'],'vector':vector.tolist(),'truncated':truncated})
if __name__=='__main__':
    try:main()
    except Exception as e:
        print(type(e).__name__+': '+str(e)[:300],file=sys.stderr);sys.exit(2)
