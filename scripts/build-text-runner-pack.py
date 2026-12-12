"""Build a deterministic pinned runner pack from repository assets; never install it."""
from pathlib import Path
import hashlib, json, re, sys, zipfile
root=Path(__file__).resolve().parent.parent
manifest=(root/'src-tauri/manifests/text-runner-v1.json').read_bytes()
contract=(root/'src-tauri/src/visual_runner_contract.rs').read_text(encoding='utf-8')
pin=re.search(r'const PIN: &str = "([0-9a-f]{64})";',contract).group(1)
assert hashlib.sha256(manifest).hexdigest()==pin
value=json.loads(manifest)
runtime=(root/'src-tauri/manifests/text-runner-runtime-v1.json').read_bytes()
assert hashlib.sha256(runtime).hexdigest()==value['runtimeDescriptorSha256']
source=root/'src-tauri/runner/text-lease-v1'
assert {p.name for p in source.iterdir()}=={f['path'] for f in value['files']}
entries={'runner.manifest.json':manifest,'manifest.draft.json':runtime}
for item in value['files']:
    data=(source/item['path']).read_bytes()
    assert len(data)==item['bytes'] and hashlib.sha256(data).hexdigest()==item['sha256']
    entries['runner/'+item['path']]=data
output=Path(sys.argv[1]) if len(sys.argv)>1 else root/'qa/visual-retrieval/artifacts/text-lease-v1.sqrunnerpack'
output.parent.mkdir(parents=True,exist_ok=True)
with zipfile.ZipFile(output,'w') as archive:
    for name,data in sorted(entries.items()):
        info=zipfile.ZipInfo(name,(1980,1,1,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED
        archive.writestr(info,data)
print(str(output))
print(hashlib.sha256(output.read_bytes()).hexdigest())
