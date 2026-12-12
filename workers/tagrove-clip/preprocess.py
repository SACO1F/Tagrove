"""CN-CLIP input contract v1. Runtime dependencies: NumPy and Pillow only.

WordPiece rules follow OFA-Sys/Chinese-CLIP's Apache-2.0 BERT tokenizer.
Image conversion follows its Resize((224,224), BICUBIC), RGB, normalize order.
EXIF transpose and RGB conversion are explicit Tagrove ingress adapters.
"""
import unicodedata as ud
import numpy as np
from PIL import Image, ImageOps

MEAN = np.array([.48145466, .4578275, .40821073], dtype=np.float32)
STD = np.array([.26862954, .26130258, .27577711], dtype=np.float32)
CONTEXT = 52

def cjk(cp):
    return any(a <= cp <= b for a,b in ((0x4e00,0x9fff),(0x3400,0x4dbf),
        (0x20000,0x2a6df),(0x2a700,0x2b73f),(0x2b740,0x2b81f),
        (0x2b820,0x2ceaf),(0xf900,0xfaff),(0x2f800,0x2fa1f)))

def whitespace(c):
    return c in ' \t\n\r' or ud.category(c) == 'Zs'

def basic(text):
    cleaned = []
    for c in text:
        cp = ord(c)
        if cp in (0,0xfffd) or (c not in '\t\n\r' and ud.category(c) in ('Cc','Cf')):
            continue
        cleaned.append(' ' if whitespace(c) else (' '+c+' ' if cjk(cp) else c))
    result=[]
    for token in ''.join(cleaned).strip().split():
        token=''.join(c for c in ud.normalize('NFD',token.lower()) if ud.category(c)!='Mn')
        current=''
        for c in token:
            cp=ord(c)
            punctuation=(33<=cp<=47 or 58<=cp<=64 or 91<=cp<=96 or 123<=cp<=126 or ud.category(c).startswith('P'))
            if punctuation:
                if current:result.append(current);current=''
                result.append(c)
            else:current+=c
        if current:result.append(current)
    return result

class Tokenizer:
    def __init__(self, path):
        self.vocab={token.strip():i for i,token in enumerate(path.read_text(encoding='utf-8').split('\n')[:-1])}
        if len(self.vocab)!=21128 or [self.vocab[t] for t in ('[PAD]','[UNK]','[CLS]','[SEP]')]!=[0,100,101,102]:
            raise ValueError('VOCAB_MISMATCH')

    def encode(self,text):
        if not isinstance(text,str) or len(text)>8192:raise ValueError('TEXT_LIMIT')
        pieces=[]
        for word in basic(text):
            if len(word)>200:pieces.append(100);continue
            ids=[];start=0
            while start<len(word):
                match=None
                for end in range(len(word),start,-1):
                    piece=('##' if start else '')+word[start:end]
                    if piece in self.vocab:match=(self.vocab[piece],end);break
                if match is None:ids=[100];break
                ids.append(match[0]);start=match[1]
            pieces.extend(ids)
        ids=[101]+pieces[:CONTEXT-2]+[102]
        return {'input_ids':np.array([ids+[0]*(CONTEXT-len(ids))],dtype=np.int64),
                'attention_mask':np.array([[1]*len(ids)+[0]*(CONTEXT-len(ids))],dtype=np.int64)},len(pieces)>CONTEXT-2

def image_tensor(image):
    if image.width*image.height>40_000_000:raise ValueError('IMAGE_LIMIT')
    oriented=ImageOps.exif_transpose(image).convert("RGB")
    rgb=oriented.resize((224,224),resample=Image.Resampling.BICUBIC).convert('RGB')
    pixels=np.asarray(rgb,dtype=np.float32)/np.float32(255)
    tensor=((pixels-MEAN)/STD).transpose(2,0,1)[None]
    if not np.isfinite(tensor).all():raise ValueError('INVALID_PIXELS')
    return np.ascontiguousarray(tensor,dtype=np.float32)

def normalized(vector):
    vector=np.asarray(vector,dtype=np.float32)
    norm=np.linalg.norm(vector,axis=-1,keepdims=True)
    if vector.shape!=(1,512) or not np.isfinite(vector).all() or not np.isfinite(norm).all() or np.any(norm<1e-12):
        raise ValueError('INVALID_VECTOR')
    return vector/norm
