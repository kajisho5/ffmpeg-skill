"""How many pairs of products leave 16 bits, in every layer of the real encoder with real talk. For #977 only."""
import sys, math, numpy as np, onnx, onnxruntime as ort
from onnx import numpy_helper as nh
sr = 16000; x = np.fromfile("talk.f32", "<f4"); T = 12; x = np.r_[x, np.zeros(30 * sr - len(x))]
pad = np.pad(x, 200, mode="reflect"); win = np.hanning(401)[:400]
fr = np.lib.stride_tricks.sliding_window_view(pad, 400)[::160][:3000]
P = np.abs(np.fft.rfft(fr * win)) ** 2
mel = lambda h: h * 3 / 200 if h < 1000 else 15 + math.log(h / 1000) * 27 / math.log(6.4)
hz = lambda m: m * 200 / 3 if m < 15 else 1000 * math.exp((m - 15) * math.log(6.4) / 27)
H = [hz(mel(8000) * i / 81) for i in range(82)]; F = np.arange(201) * 40
fb = np.array([np.clip(np.minimum((F - H[m]) / (H[m + 1] - H[m]), (H[m + 2] - F) / (H[m + 2] - H[m + 1])), 0, None) * 2 / (H[m + 2] - H[m]) for m in range(80)])
L = np.log10(np.maximum(P @ fb.T, 1e-10)); L = np.maximum(L, L.max() - 8); L = ((L + 4) / 4).T.astype(np.float32)[None]
for path in sys.argv[1:]:
    m = onnx.load(path); g = m.graph; have = {t.name: t for t in g.initializer}
    todo = [n for n in g.node if n.op_type in ("ConvInteger", "MatMulInteger") and n.input[1] in have]
    known = {o.name for o in g.output}
    for name in dict.fromkeys(n.input[0] for n in todo):
        if name not in known: g.output.append(onnx.helper.make_tensor_value_info(name, onnx.TensorProto.UINT8, None))
    s = ort.InferenceSession(m.SerializeToString(), providers=["CPUExecutionProvider"])
    got = dict(zip([o.name for o in s.get_outputs()], s.run(None, {s.get_inputs()[0].name: L})))
    rng = np.random.default_rng(0); rest = []
    for n in todo:
        w = nh.to_array(have[n.input[1]]).astype(np.int64); q = got[n.input[0]].astype(np.int64)
        if n.op_type == "ConvInteger":  # weights stay bytes, the sound becomes signed
            i = np.stack([q[0][:, j: q.shape[2] - 2 + j] for j in range(3)], 1).reshape(-1, q.shape[2] - 2)[:, ::40] - 128; u = w.reshape(len(w), -1)
        else:  # the sound stays bytes, the weights become signed
            q = q.reshape(-1, q.shape[-1]); u = q[rng.choice(len(q), 60, False)]; i = w - 128
        u = u[:, : u.shape[1] // 2 * 2]; cut = pairs = 0; off = np.zeros((u.shape[0], i.shape[1])); right = u @ i[: u.shape[1]]
        for k in range(0, u.shape[1], 2):
            p = np.outer(u[:, k], i[k]) + np.outer(u[:, k + 1], i[k + 1]); c = np.clip(p, -32768, 32767); cut += (c != p).sum(); pairs += p.size; off += c - p
        if n.op_type == "ConvInteger": print(path, n.op_type, f"pairs cut off {cut / pairs:.1%}, sums that are wrong {(off != 0).mean():.1%}", flush=True)
        else: rest.append((cut / pairs, (off != 0).mean(), n.input[1]))
    print(path, len(rest), "MatMulInteger layers: pairs cut off, at most", f"{max(r[0] for r in rest):.5%}", "sums wrong, at most", f"{max(r[1] for r in rest):.3%}", "layers with any", sum(r[0] > 0 for r in rest), sorted(rest, reverse=True)[:4], flush=True)
