import unittest,tempfile
from pathlib import Path
import numpy as np
from retrieval import VisualIndex,fuse

class Retrieval(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.path=Path(self.tmp.name)/'visual.sqlite';self.space='a'*64;self.index=VisualIndex(self.path,self.space)
        self.a=np.zeros(512,dtype=np.float32);self.a[0]=1
        self.b=np.zeros(512,dtype=np.float32);self.b[1]=1
        self.scope={'a':{'revision':'1','digest':'1'*64},'b':{'revision':'2','digest':'2'*64}}
        self.index.put('a','1','1'*64,self.a,self.space);self.index.put('b','2','2'*64,self.b,self.space)
    def tearDown(self):self.index.db.close();self.tmp.cleanup()
    def test_shared_scope_and_order(self):
        self.assertEqual([h['fileId'] for h in self.index.rank(self.a,self.scope)],['a','b'])
        self.assertEqual(self.index.rank(self.a,{}),[])
        self.assertEqual([h['fileId'] for h in self.index.rank(self.a,{'b':self.scope['b']})],['b'])
    def test_source_change_and_cache_reuse(self):
        self.assertTrue(self.index.reusable('a','1','1'*64))
        changed={'a':{'revision':'new','digest':'1'*64}}
        self.assertEqual(self.index.rank(self.a,changed),[])
        self.assertFalse(self.index.reusable('a','1','3'*64))
    def test_model_spaces_are_independent(self):
        other=VisualIndex(self.path,'b'*64)
        self.assertEqual(other.rank(self.a,self.scope),[])
        with self.assertRaises(ValueError):other.put('a','1','1'*64,self.a,self.space)
        other.db.close()
    def test_invalid_and_corrupt_vectors(self):
        for v in [np.zeros(512),np.ones(511),np.full(512,np.nan)]:
            with self.assertRaises(ValueError):self.index.rank(v,self.scope)
        self.index.db.execute('UPDATE vectors SET vector=? WHERE file_id=?',(bytes(2048),'a'));self.index.db.commit()
        self.assertEqual([h['fileId'] for h in self.index.rank(self.a,self.scope)],['b'])
    def test_rank_fusion_filters_deduplicates_and_keeps_strong(self):
        result=fuse(['a','a','outside'],['b','a','outside'],self.scope,strong=['a'])
        self.assertEqual([h['fileId'] for h in result],['a','b']);self.assertEqual(result[0]['sources'],['local','visual'])
        self.assertEqual(fuse(['a'],['b'],{}),[])
    def test_restart_clear_and_fallback(self):
        self.index.db.close();self.index=VisualIndex(self.path,self.space)
        self.assertTrue(self.index.reusable('a','1','1'*64));self.index.clear()
        self.assertEqual(self.index.rank(self.a,self.scope),[])
        self.assertEqual(fuse(['a'],[],self.scope)[0]['fileId'],'a')
if __name__=='__main__':unittest.main(verbosity=2)
