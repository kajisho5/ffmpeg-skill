"""What the encoder's ConvInteger layers look like, and how many pairs of products leave 16 bits. For #977 only."""
import sys, numpy as np, onnx
from onnx import numpy_helper as nh
for path in sys.argv[1:]:
    m = onnx.load(path); g = m.graph
    kinds = {}
    for n in g.node: kinds[n.op_type] = kinds.get(n.op_type, 0) + 1
    print(path, {k: v for k, v in kinds.items() if "Integer" in k or "Quant" in k or k in ("Conv", "If")})
    have = {t.name: t for t in g.initializer}
    for n in g.node:
        if n.op_type in ("ConvInteger", "MatMulInteger"):
            w = nh.to_array(have[n.input[1]]); z = nh.to_array(have[n.input[3]]) if len(n.input) > 3 else None
            if n.op_type == "ConvInteger" or n.output[0].endswith(("fc1/MatMul_output_0_output_quantized", "q_proj/MatMul_output_0_output_quantized")):
                print(n.op_type, w.dtype, w.shape, "range", w.min(), w.max(), "zero", z, "std", round(float(w.std()), 1), [a.name for a in n.attribute])
        if n.op_type == "ConvInteger": print("  then", [x.op_type for x in g.node if n.output[0] in x.input])
