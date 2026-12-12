import sys,json,importlib.util
from pathlib import Path
HERE=Path(__file__).resolve().parent
def load(name,file):
 s=importlib.util.spec_from_file_location(name,HERE/file);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
if len(sys.argv)!=3:raise ValueError('HOST_BINDING')
contract=load('contract','contract.py');base=Path(sys.argv[1]).resolve();descriptor=json.loads((HERE.parent/'manifest.draft.json').read_text(encoding='utf-8'))
contract.verify_runner_files(descriptor,HERE,sys.argv[2])
assert contract.hashlib.sha256((base/'encoder.manifest.json').read_bytes()).hexdigest()==contract.BASE_SHA
child=load('child','core.py');guard=load('guard','read_guard.py')
manifest=json.loads((base/'encoder.manifest.json').read_text(encoding='utf-8'))
guard.install([base/'encoder.manifest.json',*[base/e['path'] for e in manifest['files']],*[HERE/e['path'] for e in descriptor['files']]])
try:child.main()
except Exception:sys.exit(2)
