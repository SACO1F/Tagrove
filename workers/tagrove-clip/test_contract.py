import unittest,sys,json,tempfile,shutil,hashlib
from pathlib import Path
import numpy as np
source=Path(__file__).resolve().parent;sys.path.insert(0,str(source))
from preprocess import Tokenizer,image_tensor,normalized
from verify_capability import verify

class Contract(unittest.TestCase):
    def test_frozen_original_tokenizer_vectors(self):
        golden=json.loads((source/'golden-inputs.json').read_text(encoding='utf-8'));t=Tokenizer(source/'vocab.txt')
        for case in golden['texts']:
            with self.subTest(case=case['id']):
                output,truncated=t.encode(case['text']);self.assertEqual(output['input_ids'].tolist(),[case['inputIds']]);self.assertEqual(truncated,case['truncated']);self.assertEqual(output['attention_mask'].sum(),sum(x!=0 for x in case['inputIds']))
    def test_exact_wordpiece_vocab_rows_not_unicode_splitlines(self):
        t=Tokenizer(source/'vocab.txt');self.assertEqual(t.vocab['白'],4635)
        self.assertEqual(t.encode('白色混凝土建筑外墙')[0]['input_ids'][0,1],4635)
    def test_text_bounds_and_shapes(self):
        t=Tokenizer(source/'vocab.txt')
        self.assertEqual(t.encode('')[0]['input_ids'][0,:3].tolist(),[101,102,0])
        self.assertTrue(t.encode('建筑'*100)[1]);self.assertFalse(t.encode('a'*201)[1])
        for bad in [None,12,'x'*8193]:
            with self.assertRaises(ValueError):t.encode(bad)
    def test_unit_vector_and_invalid_outputs(self):
        v=normalized(np.ones((1,512),dtype=np.float32));self.assertAlmostEqual(float(np.linalg.norm(v)),1,places=6)
        for bad in [np.zeros((1,512)),np.ones((1,511)),np.full((1,512),np.nan),np.full((1,512),np.inf)]:
            with self.assertRaises(ValueError):normalized(bad)
    def test_image_shape_modes_and_pixel_limit(self):
        from PIL import Image
        for mode in ['RGB','RGBA','L','P']:
            x=image_tensor(Image.new(mode,(12,15)));self.assertEqual(x.shape,(1,3,224,224));self.assertEqual(x.dtype,np.float32);self.assertTrue(np.isfinite(x).all())
        class Huge:width=40000001;height=1
        with self.assertRaises(ValueError):image_tensor(Huge())
    def test_host_pin_tamper_extra_and_path_guards(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d);(p/'asset').write_bytes(b'approved')
            data={'format':1,'platform':'windows-x64','files':[{'path':'asset','bytes':8,'sha256':hashlib.sha256(b'approved').hexdigest()}]}
            (p/'encoder.manifest.json').write_text(json.dumps(data));fingerprint=hashlib.sha256((p/'encoder.manifest.json').read_bytes()).hexdigest()
            self.assertEqual(verify(p,fingerprint)['format'],1)
            with self.assertRaisesRegex(ValueError,'UNAPPROVED'):verify(p,'0'*64)
            (p/'extra').write_text('extra')
            with self.assertRaisesRegex(ValueError,'EXTRA'):verify(p,fingerprint)
            (p/'extra').unlink();(p/'asset').write_bytes(b'changed!')
            with self.assertRaisesRegex(ValueError,'ASSET_HASH'):verify(p,fingerprint)
    def test_encoder_pair_hashes_cannot_reuse_another_space(self):
        from worker import load_contract
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);files=[]
            for name in ('image.onnx','text.onnx','vocab.txt','preprocess.py','worker.py'):
                data=name.encode();(root/name).write_bytes(data);files.append({'path':name,'bytes':len(data),'sha256':hashlib.sha256(data).hexdigest()})
            space={'dimension':512,'contextLength':52,'precision':'fp32','assetSha256':{f['path']:f['sha256'] for f in files}}
            space_id=hashlib.sha256(json.dumps(space,sort_keys=True,separators=(',',':')).encode()).hexdigest()
            m={'format':1,'dimension':512,'contextLength':52,'spaceId':space_id,'space':space,'files':files};path=root/'encoder.manifest.json';path.write_text(json.dumps(m));self.assertEqual(load_contract(root)['spaceId'],space_id)
            (root/'image.onnx').write_bytes(b'another encoder');files[0]['bytes']=15;files[0]['sha256']=hashlib.sha256(b'another encoder').hexdigest();path.write_text(json.dumps(m))
            with self.assertRaisesRegex(ValueError,'UNPAIRED_ASSET'):load_contract(root)
if __name__=='__main__':unittest.main(verbosity=2)
