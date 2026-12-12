# Tagrove paired visual encoder — V01 experiment

This directory implements the V01 feasibility and reference comparison step. It does not add visual search to the desktop app; candidate retrieval and ranking remain V02. The ordinary desktop executable and approved OCR capability remain the O03 artifacts.

The separate `.sqclippack` is a reproducible experimental Windows x64 runtime artifact. It is **not** an OCR `.sqvisionpack` and cannot be installed through Preferences → Offline OCR. Do not rename one archive type into the other.

## Pinned model and reference

- OFA-Sys `chinese-clip-vit-base-patch16`, revision `36e679e65c2a2fead755ae21162091293ad37834`.
- Official published PyTorch weights SHA-256 `7b7b583c210c867410bc6bdb8a55fe14eec62999e0a9ea31ff222dc501f9cfbe`.
- Original CN-CLIP BERT tokenizer / preprocessing source revision `31863c707501bf1605d36842f43deb78793dbc5d`; reference copies retain copyright headers.
- Transformers 4.57.1 full paired `ChineseCLIPModel.forward`, CPU FP32, original CLS selection and projection. Its `get_text_features` helper returns a missing pooler in this pinned version, so the export wrapper follows the full forward implementation and golden vectors come independently from full paired forward. No installed library is patched.
- Separate ONNX image/text encoders, opset 17, fixed batch one, text length 52, 512-dimensional normalized outputs. No quantization.

Ingress explicitly applies EXIF transpose and RGB conversion. The encoder resizes directly to 224×224 with bicubic interpolation, without center crop, and uses the official mean/std. This makes RGB ingress consistent across original CN-CLIP and Hugging Face preprocessing; alpha is dropped rather than composited against white. Mode conversion and orientation adapters are part of the model space version.

`preprocess.py` reimplements the original lowercased BERT/WordPiece rules, including the original 200-character word limit and truncation to 50 payload tokens plus CLS/SEP. Vocabulary rows must be split on actual LF characters, not Python Unicode `splitlines()`; otherwise IDs after a Unicode line separator can shift. `golden-inputs.json` freezes 20 text cases and 8 image inputs before model export.

## Developer reproduction

All outputs are confined to `qa/visual-encoder`. Use a developer-only Python 3.12 environment with the exact CPU Torch version recorded in `sources.lock.json` / the reference report. The current reference run uses a local venv with read-only access to the existing CPU Torch; installing export dependencies into system Python is unnecessary.

```powershell
python workers/tagrove-clip/download_sources.py
# In the isolated export environment with the pinned reference dependencies:
& qa/visual-encoder/export-env/Scripts/python.exe scripts/search-eval/clip-reference.py
python workers/tagrove-clip/build_capability.py
python scripts/search-eval/clip-worker-smoke.py
& qa/visual-encoder/private-capability/runtime/python.exe -I -B scripts/search-eval/clip-benchmark.py qa/visual-encoder/private-capability
```

The builder intentionally refuses to overwrite an existing private capability directory. Preserve historical evidence and use a new reviewed output directory for a new build. It reuses only CPython, ONNX Runtime, NumPy, Pillow and required runtime assets from the exact approved O01 archive. Torch, Transformers, ONNX export tools, OCR models and optional ORT exporter helpers do not ship.

`encoder.manifest.json` binds both encoders, weight provenance, vocabulary, configuration, preprocessing source, runtime versions and protocol implementation to one `spaceId`. `verify_capability.py` pins the whole manifest out of band and checks every file, reparse points and extra assets **before executing** the private runtime. The worker also checks paired asset hashes and runtime versions. A self-declared manifest alone is not a trust anchor; V02 must embed the reviewed manifest fingerprint in the host.

## Experimental protocol

One UTF-8 JSONL request per process, protocol 1, nonempty request ID, integer generation and explicit exact `spaceId`. Operations: `probe`, `encodeText` with one `text`, or `encodeImage` with one base64 `imagePng`. No URL, filesystem path, command or alternate model is accepted. Text is limited to 8192 characters; truncation is reported. PNG ≤8 MiB and ≤40 million decoded pixels. Output is one 512-dimensional finite unit vector, source side and model space; result JSONL ≤64 KiB. The 12 MiB input envelope is bounded.

CPUExecutionProvider uses two intra-op threads and one inter-op thread. Each child loads only the requested side; model integrity verification reads both encoders. Python socket connections and ORT telemetry are disabled. This is not an OS security sandbox. The developer host uses a 90-second timeout and records child peak working set; production Windows Job Object limits and app lifecycle integration remain V02 work.

The experiment validates numerical/reference consistency. Its generated geometric images do not establish architectural relevance, aesthetic understanding or real-world recall. The plan's approved 100–300-image evaluation and query holdout remain separate M4b/V02 acceptance.

See [V01 execution report](../../docs/future-atlas-2026-10-23/V01执行报告.md) and [contract](../../docs/future-atlas-2026-10-23/V01图文编码与模型空间契约.md) for measured results and boundaries.
