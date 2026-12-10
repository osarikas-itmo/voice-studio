"""Read the bounded, in-memory FAISS index layouts used by RVC on x86-64."""
import os
import struct

MAX_INDEX = 128 * 1024 ** 2
FLAT = (b"IxF2", b"IxFl")


class Reader:
    def __init__(self, path):
        with path.open("rb") as source:
            size = os.fstat(source.fileno()).st_size
            if not 4 <= size <= MAX_INDEX:
                raise ValueError("Размер .index должен быть до 128 МиБ.")
            self.data = memoryview(source.read(MAX_INDEX + 1))
        if len(self.data) != size:
            raise ValueError("Индекс изменился во время чтения.")
        self.offset = 0

    def bytes(self, count):
        end = self.offset + count
        if not 0 <= count or end > len(self.data):
            raise ValueError("Данные индекса обрезаны.")
        result = self.data[self.offset:end]
        self.offset = end
        return result

    def unpack(self, layout):
        return struct.unpack(layout,self.bytes(struct.calcsize(layout)))

    def tag(self):
        return self.bytes(4).tobytes()

    def header(self, expected):
        dimension, count, _, _, trained, metric = self.unpack("<iqqqBi")
        if (dimension != expected or not 1 <= count <= MAX_INDEX // (expected * 4)
                or trained != 1 or metric != 1):
            raise ValueError(f"Ожидается обученный FAISS L2 с размерностью {expected}.")
        return count

    def flat_vectors(self, np, count, dimension):
        (floats,) = self.unpack("<Q")
        if floats != count * dimension:
            raise ValueError("Длина массива Flat не совпадает с заголовком.")
        return self.vectors(np,count,dimension)

    def vectors(self, np, count, dimension):
        vectors = np.frombuffer(self.bytes(count * dimension * 4), dtype="<f4").reshape(count, dimension)
        if not np.isfinite(vectors).all() or np.max(np.abs(vectors), initial=0) > 1e5:
            raise ValueError("Индекс содержит некорректные значения эмбеддингов.")
        return vectors

    def array_sizes(self, nlist, count, code_size):
        marker = self.tag()
        if marker != b"ilar" or self.unpack("<QQ") != (nlist,code_size):
            raise ValueError("Требуются встроенные массивы IVF Flat.")
        mode = self.tag()
        (nfields,) = self.unpack("<Q")
        if mode == b"full" and nfields == nlist:
            sizes = list(self.unpack(f"<{nfields}Q"))
        elif mode == b"sprs" and nfields <= 2 * nlist and nfields % 2 == 0:
            sizes = [0] * nlist
            fields = iter(self.unpack(f"<{nfields}Q"))
            for slot, length in zip(fields, fields):
                if slot >= nlist or sizes[slot] or not length:
                    raise ValueError("Повреждён список IVF.")
                sizes[slot] = length
        else:
            raise ValueError("Неизвестный формат списка IVF.")
        if sum(sizes) != count:
            raise ValueError("Число векторов IVF не совпадает с заголовком.")
        return sizes


def load_index(path, version):
    import faiss
    import numpy as np

    dimension = 768 if version == "v2" else 256
    reader = Reader(path)
    magic = reader.tag()
    count = reader.header(dimension)
    if count < 8:
        raise ValueError("Для RVC нужно минимум восемь векторов в индексе.")
    if magic in FLAT:
        index = faiss.IndexFlatL2(dimension)
        index.add(reader.flat_vectors(np,count,dimension))
    elif magic == b"IwFl":
        nlist, nprobe = reader.unpack("<QQ")
        if not 1 <= nprobe <= nlist <= 8192 or reader.tag() not in FLAT or reader.header(dimension) != nlist:
            raise ValueError("Нужен IVF Flat с квантователем Flat L2.")
        quantizer = faiss.IndexFlatL2(dimension)
        quantizer.add(reader.flat_vectors(np,nlist,dimension))
        mode, length = reader.unpack("<BQ")
        if mode not in (0,1,2) or length > count:
            raise ValueError("Повреждена карта ID индекса.")
        reader.bytes(length * 8)
        if mode == 2:
            (pairs,) = reader.unpack("<Q")
            if pairs > count:
                raise ValueError("Повреждена хеш-карта ID индекса.")
            reader.bytes(pairs * 16)
        sizes = reader.array_sizes(nlist,count,4*dimension)
        index = faiss.IndexIVFFlat(quantizer,dimension,nlist)
        # Keep the quantizer alive independently of the SWIG constructor defaults.
        index.quantizer_ref = quantizer
        index.nprobe = nprobe
        seen = np.zeros(count,dtype=np.bool_)
        for slot,size in enumerate(sizes):
            if not size:
                continue
            vectors = reader.vectors(np,size,dimension)
            ids = np.frombuffer(reader.bytes(size*8),dtype="<i8")
            if ids.min() < 0 or ids.max() >= count or seen[ids].any() or np.unique(ids).size != size:
                raise ValueError("ID векторов индекса должны быть уникальными и последовательными.")
            seen[ids] = True
            index.invlists.add_entries(slot,size,faiss.swig_ptr(ids),faiss.swig_ptr(vectors.view(np.uint8)))
        index.ntotal = count
        index.make_direct_map()
    else:
        raise ValueError("Поддерживаются только индексы FAISS Flat L2 и IVF Flat.")
    if reader.offset != len(reader.data):
        raise ValueError("После индекса обнаружены лишние данные.")
    return index
