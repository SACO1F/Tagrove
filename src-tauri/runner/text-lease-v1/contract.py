"""Draft execution descriptor. No production approval or cache migration authority."""
import hashlib,json,re
from pathlib import PurePosixPath
BASE_SHA='66c053a8b6b202a283e948385709595e3890c444a352db4ca782fd30b8be54df'
SPACE='a3db16e2f964b70b39dcef5b648500f2fafea845c6eeda05792b497867963d6e'
FIELDS={'format','state','baseManifestSha256','embeddingSpaceId','platform','protocol','entry','files','limits','executionId'}
def identity(descriptor):
    content={k:v for k,v in descriptor.items() if k!='executionId'}
    return hashlib.sha256(json.dumps(content,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()).hexdigest()
def path_ok(name):
    return isinstance(name,str) and name and '\\' not in name and ':' not in name and not PurePosixPath(name).is_absolute() and all(p not in ('','.','..') for p in name.split('/'))
def build(base_bytes,files,entry,limits=None):
    base=json.loads(base_bytes)
    if hashlib.sha256(base_bytes).hexdigest()!=BASE_SHA or base.get('spaceId')!=SPACE:raise ValueError('UNAPPROVED_BASE')
    value={'format':1,'state':'draft-not-executable','baseManifestSha256':BASE_SHA,'embeddingSpaceId':SPACE,'platform':'windows-x64','protocol':'visual-text-lease/1','entry':entry,'files':sorted(files,key=lambda f:f['path']),'limits':{'maxRequests':16,'leaseMs':60000,'idleMs':30000,'memoryBytes':1073741824} if limits is None else limits}
    value['executionId']=identity(value);validate(value,value['executionId']);return value
def validate(value,expected_id):
    if set(value)!=FIELDS or type(value['format']) is not int or value['format']!=1 or value['state']!='draft-not-executable':raise ValueError('DESCRIPTOR_SCHEMA')
    if value['baseManifestSha256']!=BASE_SHA or value['embeddingSpaceId']!=SPACE:raise ValueError('UNAPPROVED_BASE')
    if value['platform']!='windows-x64' or value['protocol']!='visual-text-lease/1':raise ValueError('PROTOCOL_PLATFORM')
    if not isinstance(expected_id,str) or identity(value)!=value['executionId'] or value['executionId']!=expected_id:raise ValueError('EXECUTION_NOT_PINNED')
    files=value['files']
    if not isinstance(files,list) or not 1<=len(files)<=16:raise ValueError('RUNNER_FILES')
    names=[]
    for f in files:
        if set(f)!={'path','bytes','sha256'} or not path_ok(f['path']) or type(f['bytes']) is not int or not 0<f['bytes']<=1048576 or not isinstance(f['sha256'],str) or not re.fullmatch('[0-9a-f]{64}',f['sha256']):raise ValueError('RUNNER_FILE')
        names.append(f['path'])
    if len(set(n.casefold() for n in names))!=len(names) or not path_ok(value['entry']) or value['entry'] not in names:raise ValueError('RUNNER_ENTRY_OR_DUPLICATE')
    limits=value['limits'];bounds={'maxRequests':(1,16),'leaseMs':(10000,60000),'idleMs':(100,30000),'memoryBytes':(67108864,1073741824)}
    if set(limits)!=set(bounds) or any(type(limits[k]) is not int or not low<=limits[k]<=high for k,(low,high) in bounds.items()):raise ValueError('LIMITS')
    return True
def verify_runner_files(value,root,expected_id):
    validate(value,expected_id)
    expected={f['path'] for f in value['files']};actual=set();pending=[root]
    while pending:
        directory=pending.pop()
        if directory.is_symlink() or (getattr(directory.lstat(),'st_file_attributes',0)&0x400):raise ValueError('RUNNER_LINK')
        for p in directory.iterdir():
            if p.is_symlink() or (getattr(p.lstat(),'st_file_attributes',0)&0x400):raise ValueError('RUNNER_LINK')
            if p.is_dir():pending.append(p)
            else:actual.add(p.relative_to(root).as_posix())
    if actual!=expected:raise ValueError('RUNNER_TREE')
    for f in value['files']:
        path=root/f['path']
        for p in [path,*path.parents]:
            if p.is_symlink() or (getattr(p.lstat(),'st_file_attributes',0)&0x400):raise ValueError('RUNNER_LINK')
            if p==root:break
        raw=path.read_bytes()
        if len(raw)!=f['bytes'] or hashlib.sha256(raw).hexdigest()!=f['sha256']:raise ValueError('RUNNER_HASH')
    return True
