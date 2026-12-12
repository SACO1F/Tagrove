"""Private offline worker. One bounded JSONL request per child; stdout is protocol only."""
import sys,json,base64,io,contextlib,math,socket
from pathlib import Path
PROTOCOL=1
MAX_REQUEST=12*1024*1024
MAX_RESPONSE=512*1024
# No downloader, telemetry, remote URL or user Python environment is part of this protocol.
def offline(*args,**kwargs):raise RuntimeError('OFFLINE_ONLY')
socket.create_connection=offline
socket.socket.connect=offline
socket.socket.connect_ex=offline

def process(q):
    if set(q)-{'protocol','id','generation','op','imagePng'} or q.get('protocol')!=1 or q.get('op') not in ('probe','recognize'):
        raise ValueError('unsupported request')
    if not isinstance(q.get('id'),str) or len(q['id'])>128 or not isinstance(q.get('generation'),int):raise ValueError('invalid identity')
    with contextlib.redirect_stdout(sys.stderr):
        import numpy as np
        import cv2,onnxruntime as ort
        from rapidocr import RapidOCR
        ort.disable_telemetry_events()
        models=Path(__file__).parent/'site-packages/rapidocr/models'
        engine=RapidOCR(params={'Global.log_level':'error','Global.max_side_len':1600,'EngineConfig.onnxruntime.intra_op_num_threads':2,'EngineConfig.onnxruntime.inter_op_num_threads':1,'Det.model_path':str(models/'PP-OCRv6_det_small.onnx'),'Cls.model_path':str(models/'ch_ppocr_mobile_v2.0_cls_mobile.onnx'),'Rec.model_path':str(models/'PP-OCRv6_rec_small.onnx')})
        # Force all three model sessions even if the diagnostic image is blank.
        engine._load_det_model();engine._load_cls_model();engine._load_rec_model()
        if q['op']=='probe':
            engine(np.full((64,64,3),255,dtype=np.uint8))
            return {'kind':'ready','engine':'RapidOCR','engineVersion':'3.10.0','runtimeVersion':ort.__version__,'lines':[],'width':64,'height':64}
        raw=base64.b64decode(q['imagePng'],validate=True)
        if len(raw)>8*1024*1024:raise ValueError('image too large')
        img=cv2.imdecode(np.frombuffer(raw,dtype=np.uint8),cv2.IMREAD_COLOR)
        if img is None or img.shape[0]*img.shape[1]>1600*1600:raise ValueError('invalid approved image')
        result=engine(img)
        lines=[]
        if result.txts is not None:
            for box,text,score in zip(result.boxes,result.txts,result.scores):
                if len(lines)>=2000 or len(text)>4096:raise ValueError('result too large')
                lines.append({'text':str(text),'score':float(score),'points':box.tolist()})
        return {'kind':'recognized','engine':'RapidOCR','engineVersion':'3.10.0','runtimeVersion':ort.__version__,'lines':lines,'width':img.shape[1],'height':img.shape[0]}

def main():
    q={}
    try:
        raw=sys.stdin.buffer.readline(MAX_REQUEST+1)
        if len(raw)>MAX_REQUEST or not raw.endswith(b'\n'):raise ValueError('request limit')
        q=json.loads(raw)
        if not isinstance(q,dict):raise ValueError('request must be object')
        payload=process(q)
        response={'protocol':1,'id':q['id'],'generation':q['generation'],'ok':True,'result':payload,'error':None}
    except Exception as e:
        print(type(e).__name__+': '+str(e)[:1000],file=sys.stderr)
        response={'protocol':1,'id':q.get('id',''),'generation':q.get('generation',0),'ok':False,'result':None,'error':'OCR_WORKER_FAILED'}
    line=json.dumps(response,ensure_ascii=False,allow_nan=False,separators=(',',':')).encode('utf-8')
    if len(line)>MAX_RESPONSE:raise ValueError('response limit')
    sys.stdout.buffer.write(line+b'\n');sys.stdout.buffer.flush()
if __name__=='__main__':main()
