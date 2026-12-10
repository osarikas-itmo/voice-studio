"""Generate and validate RVC's supported index and ZIP test fixtures offline."""
import argparse
import tempfile
import zipfile
from pathlib import Path

import faiss
import numpy as np

from studio.rvc import unpack
from studio.rvc_index import load_index


def exercise(directory, weights=None):
    rng = np.random.default_rng(42)
    vectors = rng.standard_normal((128,768), dtype=np.float32)
    for name, reference in (
        ("flat",faiss.IndexFlatL2(768)),
        ("ivf",faiss.IndexIVFFlat(faiss.IndexFlatL2(768),768,2)),
    ):
        if not reference.is_trained:
            reference.train(vectors)
        reference.add(vectors)
        path = directory / (name + ".index")
        faiss.write_index(reference,str(path))
        validated = load_index(path,"v2")
        np.testing.assert_array_equal(validated.reconstruct_n(0,len(vectors)),vectors)
        expected = reference.search(vectors[:2],8)
        measured = validated.search(vectors[:2],8)
        np.testing.assert_allclose(measured[0],expected[0])
        np.testing.assert_array_equal(measured[1],expected[1])
    invalid = directory / "invalid.index"
    invalid.write_bytes((directory / "flat.index").read_bytes()[:-32])
    try:
        load_index(invalid,"v2")
    except ValueError:
        pass
    else:
        raise AssertionError("Truncated index was accepted")
    unsafe = directory / "unsafe.zip"
    with zipfile.ZipFile(unsafe,"w") as archive:
        archive.writestr("../escaped.pth",b"never extract")
    try:
        unpack(unsafe,directory/"rejected.pth", directory/"rejected.index")
    except ValueError:
        assert not (directory/"rejected.pth").exists()
    else:
        raise AssertionError("ZIP traversal was accepted")
    if weights:
        with zipfile.ZipFile(directory / "valid.zip","w") as archive:
            archive.write(weights,"voice/model.pth")
            archive.write(directory/"ivf.index","voice/model.index")
    print("FAISS Flat / IVF, повреждённый индекс и защита ZIP проверены.")


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--target",type=Path)
    parser.add_argument("--weights",type=Path)
    options=parser.parse_args()
    if options.target:
        exercise(options.target, options.weights)
    else:
        with tempfile.TemporaryDirectory() as directory:
            exercise(Path(directory),options.weights)
