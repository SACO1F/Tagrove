# Tagrove optional offline vision worker — O01

This is an optional Windows x64 capability, not part of the ordinary application installer. The initial protocol supports an offline engine probe and bounded image diagnostic jobs. Search integration and original-image coordinate provenance are O02; PDF rendering / page OCR is O03.

Build from the repository root:

```powershell
python workers/tagrove-vision/build_capability.py
```

The developer build script downloads only the exact artifacts in `sources.lock.json`, verifies their hashes, assembles the embedded private runtime without installing packages into system Python, retains licenses, and creates `qa/ocr-worker/tagrove-ocr-windows-x64-v1.sqvisionpack`. It updates `capability.manifest.json` and `src-tauri/vision-pack.sha256`; rebuild the desktop app whenever either capability contents or worker source changes. An old desktop build intentionally refuses a new manifest fingerprint.

End users install the completed `.sqvisionpack` through Preferences → Offline OCR → Install offline capability pack. They do not run this build script or install Python. Run the offline self-test after installation. Task state and outputs are disposable cache; model assets and runtime are separate from originals and the main library.

The host spawns only the approved private executable, uses JSON Lines with request IDs / generation, bounds time, memory, output and image dimensions, and kills the process on cancellation or parent exit. The worker uses CPU ONNX Runtime and explicit local model paths. Network connections are disabled in Python, but this is not an OS security sandbox.

Licenses and model provenance are preserved in the pack. See [the O01 contract](../../docs/future-atlas-2026-10-23/O01离线worker与能力包契约.md) for the exact limits and validation boundaries.
