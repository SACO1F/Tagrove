"""V02 retrieval core. Caller must supply its validated shared candidate scope.

This derived cache is not the main library and never reads it implicitly.
Production desktop dispatch and index scheduling are separate integration work.
"""
import hashlib,json,sqlite3,time
import numpy as np

def fingerprint(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
    return h.hexdigest()

def unit(vector):
    a=np.asarray(vector,dtype=np.float32)
    if a.shape!=(512,) or not np.isfinite(a).all():raise ValueError('INVALID_VECTOR')
    norm=float(np.linalg.norm(a))
    if abs(norm-1)>1e-4:raise ValueError('NON_UNIT_VECTOR')
    return a

class VisualIndex:
    def __init__(self,path,space):
        if len(space)!=64 or any(c not in '0123456789abcdef' for c in space):raise ValueError('INVALID_SPACE')
        self.space=space
        self.db=sqlite3.connect(path)
        self.db.execute('PRAGMA journal_mode=WAL')
        self.db.executescript('''CREATE TABLE IF NOT EXISTS vectors(space TEXT NOT NULL,file_id TEXT NOT NULL,revision TEXT NOT NULL,digest TEXT NOT NULL,vector BLOB NOT NULL CHECK(length(vector)=2048),updated INTEGER NOT NULL,PRIMARY KEY(space,file_id));''')

    def put(self,file_id,revision,digest,vector,space):
        if space!=self.space:raise ValueError('SPACE_MISMATCH')
        if not file_id or len(file_id)>128 or not revision or len(digest)!=64:raise ValueError('INVALID_SOURCE')
        data=unit(vector).astype('<f4').tobytes()
        with self.db:
            count=self.db.execute('SELECT count(*) FROM vectors').fetchone()[0]
            exists=self.db.execute('SELECT 1 FROM vectors WHERE space=? AND file_id=?',(space,file_id)).fetchone()
            if count>=10000 and not exists:raise ValueError('INDEX_FULL')
            self.db.execute('INSERT INTO vectors VALUES(?,?,?,?,?,?) ON CONFLICT(space,file_id) DO UPDATE SET revision=excluded.revision,digest=excluded.digest,vector=excluded.vector,updated=excluded.updated',(space,file_id,revision,digest,data,int(time.time()*1000)))

    def reusable(self,file_id,revision,digest):
        return self.db.execute('SELECT 1 FROM vectors WHERE space=? AND file_id=? AND revision=? AND digest=?',(self.space,file_id,revision,digest)).fetchone() is not None

    def rank(self,query,scope,limit=100):
        """scope is {id: {revision,digest}} after host filtering and source refresh.
        Empty scope means no candidates, never an implicit whole-library search.
        """
        if not isinstance(scope,dict) or len(scope)>10000 or not 1<=limit<=200:raise ValueError('QUERY_LIMIT')
        q=unit(query);hits=[]
        for fid,rev,digest,raw in self.db.execute('SELECT file_id,revision,digest,vector FROM vectors WHERE space=?',(self.space,)):
            expected=scope.get(fid)
            if not expected or expected.get('revision')!=rev or expected.get('digest')!=digest:continue
            try:a=unit(np.frombuffer(raw,dtype='<f4'))
            except ValueError:continue
            hits.append({'fileId':fid,'score':float(np.clip(a@q,-1,1)),'spaceId':self.space,'source':'visual','revision':rev,'digest':digest})
        hits.sort(key=lambda h:(-h['score'],h['fileId']))
        return hits[:limit]

    def clear(self):
        with self.db:self.db.execute('DELETE FROM vectors WHERE space=?',(self.space,))

def fuse(local,visual,scope,strong=(),limit=100):
    """Rank-only RRF; exact-name strong candidates remain first.
    Every branch is filtered again against the same explicit scope.
    """
    if not 1<=limit<=200 or len(local)>10000 or len(visual)>10000:raise ValueError('QUERY_LIMIT')
    score={};sources={}
    for name,items in [('local',local),('visual',visual)]:
        seen=set();rank=0
        for fid in items:
            if fid not in scope or fid in seen:continue
            seen.add(fid);rank+=1
            score[fid]=score.get(fid,0)+1/(60+rank)
            sources.setdefault(fid,[]).append(name)
    strong=set(strong)&set(local)&set(scope)
    ids=sorted(score,key=lambda fid:(fid not in strong,-score[fid],fid))[:limit]
    return [{'fileId':fid,'rrfScore':score[fid],'sources':sources[fid],'strong':fid in strong} for fid in ids]
