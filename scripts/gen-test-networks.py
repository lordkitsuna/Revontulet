#!/usr/bin/env python3
"""Makes tiny networks for the tests of plugins/networks, and what they should give.

The weights are random. They are saved the way PyTorch does it, but without PyTorch, and those of
ArtCNN as a file of ONNX. The results come from a second implementation, which is as plain as it
can be. Needs NumPy.
"""

import io
import pickle
import struct
import sys
import types
import zipfile
from collections import OrderedDict
from pathlib import Path

import numpy as np

import test_network_steps
from test_network_steps import field

DATA = Path(__file__).resolve().parent.parent / "plugins/networks/tests/data"
WIDTH, HEIGHT = 35, 21


def stand_in(module, name):
    """Something that is saved as `module.name`."""
    made = type(name, (), {"__module__": module, "__qualname__": name})
    parts = module.split(".")
    for end in range(1, len(parts) + 1):
        sys.modules.setdefault(".".join(parts[:end]), types.ModuleType(parts[end - 1]))
    setattr(sys.modules[module], name, made)
    return made


FLOAT_STORAGE = stand_in("torch", "FloatStorage")
REBUILD = stand_in("torch._utils", "_rebuild_tensor_v2")


class Store:
    def __init__(self, name, size):
        self.name, self.size = name, size


class Table:
    def __init__(self, store, shape):
        self.store, self.shape = store, shape

    def __reduce__(self):
        steps = tuple(int(np.prod(self.shape[at + 1 :])) for at in range(len(self.shape)))
        return REBUILD, (self.store, 0, self.shape, steps, False, OrderedDict())


class Pickler(pickle._Pickler):
    def __init__(self, file, is_old):
        super().__init__(file, protocol=2)
        self.is_old = is_old

    def persistent_id(self, thing):
        if not isinstance(thing, Store):
            return None
        note = ("storage", FLOAT_STORAGE, thing.name, "cpu", thing.size)
        return note + (None,) if self.is_old else note

    def save_type(self, thing, *rest):
        # The stand-ins are classes, but in PyTorch one of them is a function.
        self.save_global(thing, *rest)

    dispatch = {**pickle._Pickler.dispatch, type: save_type}


def save(path, tables, is_old):
    program = io.BytesIO()

    def dump(thing):
        Pickler(program, is_old).dump(thing)

    if is_old:
        dump(0x1950A86A20F9469CFC6C)
        dump(1001)
        sizes = {"short": 2, "int": 4, "long": 4}
        dump({"protocol_version": 1001, "little_endian": True, "type_sizes": sizes})
    named = OrderedDict()
    for number, (name, table) in enumerate(tables.items()):
        named[name] = Table(Store(str(number), table.size), table.shape)
    dump(named)
    stores = [table.astype("<f4").tobytes() for table in tables.values()]
    if is_old:
        dump([str(number) for number in range(len(stores))])
        for store in stores:
            program.write(struct.pack("<q", len(store) // 4) + store)
        path.write_bytes(program.getvalue())
        return
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as archive:

        def add(name, content):
            archive.writestr(zipfile.ZipInfo(f"{path.stem}/{name}"), content)

        add("data.pkl", program.getvalue())
        for number, store in enumerate(stores):
            add(f"data/{number}", store)
        add("version", "3\n")


def save_onnx(path, tables, steps):
    graph = b"".join(field(1, field(4, step.encode())) for step in steps)
    for name, table in tables.items():
        sides = b"".join(field(1, side) for side in table.shape)
        numbers = field(9, table.astype("<f4").tobytes())
        graph += field(5, sides + field(2, 1) + field(8, name.encode()) + numbers)
    path.write_bytes(field(1, 10) + field(2, b"test") + field(7, graph))


def unheld(planes, frame=0):
    plane, y, x = np.mgrid[0:planes, 0:HEIGHT, 0:WIDTH]
    return (x * 7 + y * 13 + x * y + plane * 29 + frame * 20) % 64 / 63 * 1.2 - 0.1


def picture(planes, frame=0):
    return np.clip(unheld(planes, frame), 0, 1)


def padded(made, step):
    _, height, width = made.shape
    return np.pad(made, ((0, 0), (0, -height % step), (0, -width % step)), "edge")


def around(picture, weights, biases=None):
    """Each sample comes from 3x3."""
    _, height, width = picture.shape
    wide = np.pad(picture, ((0, 0), (1, 1), (1, 1)))
    made = np.zeros((weights.shape[0], height, width))
    for y in range(3):
        for x in range(3):
            moved = wide[:, y : y + height, x : x + width]
            made += np.einsum("tf,fyx->tyx", weights[:, :, y, x], moved)
    return made if biases is None else made + biases[:, None, None]


def halved(picture, weights):
    made = 0
    for y in range(2):
        for x in range(2):
            made = made + np.einsum("tf,fyx->tyx", weights[:, :, y, x], picture[:, y::2, x::2])
    return made


def doubled(picture, weights):
    _, height, width = picture.shape
    made = np.zeros((weights.shape[1], 2 * height, 2 * width))
    for y in range(2):
        for x in range(2):
            made[:, y::2, x::2] = np.einsum("ft,fyx->tyx", weights[:, :, y, x], picture)
    return made


def ffdnet(tables, planes, strength):
    whole = padded(picture(planes), 2)
    quarters = [whole[plane, y::2, x::2] for plane in range(planes) for y in (0, 1) for x in (0, 1)]
    made = np.stack([*quarters, np.full_like(quarters[0], strength)])
    count = len(tables) // 2
    for layer in range(count):
        name = f"model.{2 * layer}"
        made = around(made, tables[name + ".weight"], tables[name + ".bias"])
        if layer + 1 < count:
            made = np.maximum(made, 0)
    for number, quarter in enumerate(made):
        whole[number // 4, number % 4 // 2 :: 2, number % 2 :: 2] = quarter
    return whole


def dpir(tables, planes, strength):
    whole = padded(picture(planes), 8)
    made = np.concatenate([whole, np.full_like(whole[:1], strength)])

    def pairs(made, part, first):
        number = first
        while f"{part}.{number}.res.0.weight" in tables:
            between = around(made, tables[f"{part}.{number}.res.0.weight"])
            between = np.maximum(between, 0)
            made = made + around(between, tables[f"{part}.{number}.res.2.weight"])
            number += 1
        return made, number

    made = around(made, tables["m_head.weight"])
    kept = []
    for size in (1, 2, 3):
        kept.append(made)
        made, count = pairs(made, f"m_down{size}", 0)
        made = halved(made, tables[f"m_down{size}.{count}.weight"])
    kept.append(made)
    made, _ = pairs(made, "m_body", 0)
    for size in (3, 2, 1):
        made = doubled(made + kept[size], tables[f"m_up{size}.0.weight"])
        made, _ = pairs(made, f"m_up{size}", 1)
    return around(made + kept[0], tables["m_tail.weight"])


def artcnn(tables, is_large):
    """Returns the picture, and the steps that a file of ONNX would name."""
    count = sum(name.startswith("kernel") for name in tables)
    steps = []

    def layer(made, number):
        steps.append("Conv")
        return around(made, tables[f"kernel_oih_{number}"], tables[f"const_{2 * number + 1}"])

    first = made = layer(picture(1), 0)
    if is_large:
        for number in range(1, count - 2, 3):
            before = made
            for inner in (number, number + 1):
                made = layer(made, inner)
                made = made * (1 / (1 + np.exp(-made)))
                steps += ["Sigmoid", "Mul"]
            made = layer(made, number + 2) + before
            steps.append("Add")
    else:
        for number in range(1, count - 2):
            made = np.maximum(layer(made, number), 0)
            steps.append("Relu")
    made = layer(made, count - 2) + first
    steps.append("Add")
    made = layer(made, count - 1)
    steps += ["DepthToSpace", "Clip"]
    whole = np.zeros((1, 2 * HEIGHT, 2 * WIDTH))
    for number, quarter in enumerate(made):
        whole[0, number // 2 :: 2, number % 2 :: 2] = quarter
    return np.clip(whole, 0, 1), steps


def artcnn_shapes(layers, side):
    for layer in range(layers):
        read = 1 if layer == 0 else side
        made = 4 if layer + 1 == layers else side
        yield f"kernel_oih_{layer}", (made, read, 3, 3)
        yield f"const_{2 * layer + 1}", (made,)


def random_tables(shapes, seed):
    source = np.random.default_rng(seed)
    tables = OrderedDict()
    for name, shape in shapes:
        if len(shape) == 1:
            table = source.normal(0, 0.1, shape)
        else:
            table = source.normal(0, 1 / np.sqrt(np.prod(shape[1:])), shape)
        tables[name] = table.astype("f4")
    return tables


def ffdnet_shapes(sides):
    for layer, (read, made) in enumerate(zip(sides, sides[1:])):
        yield f"model.{2 * layer}.weight", (made, read, 3, 3)
        yield f"model.{2 * layer}.bias", (made,)


def dpir_shapes(planes, sides, planes_made=None):
    def pair(part, number, side):
        for layer in (0, 2):
            yield f"{part}.{number}.res.{layer}.weight", (side, side, 3, 3)

    yield "m_head.weight", (sides[0], planes + 1, 3, 3)
    for size in (1, 2, 3):
        yield from pair(f"m_down{size}", 0, sides[size - 1])
        yield f"m_down{size}.1.weight", (sides[size], sides[size - 1], 2, 2)
    for number in range(2):
        yield from pair("m_body", number, sides[3])
    for size in (3, 2, 1):
        yield f"m_up{size}.0.weight", (sides[size], sides[size - 1], 2, 2)
        yield from pair(f"m_up{size}", 1, sides[size - 1])
    yield "m_tail.weight", (planes_made or planes, sides[0], 3, 3)


def halfway(frames):
    """What RIFE gets: two frames, the time between them, and where each sample is."""
    _, height, width = frames[0].shape
    down, across = np.mgrid[-1 : 1 : height * 1j, -1 : 1 : width * 1j]
    steps = [np.full_like(across, 2 / (side - 1)) for side in (width, height)]
    others = np.stack([np.full_like(across, 0.5), across, down, *steps])
    return np.concatenate([*frames, others])


def main():
    DATA.mkdir(parents=True, exist_ok=True)
    cases = [
        ("ffdnet_color", ffdnet, 3, ffdnet_shapes([13, 6, 9, 12]), 20 / 255, True),
        ("ffdnet_gray", ffdnet, 1, ffdnet_shapes([5, 7, 4]), 20 / 255, False),
        ("drunet_color", dpir, 3, dpir_shapes(3, [5, 6, 9, 7]), 20 / 255, False),
        ("drunet_gray", dpir, 1, dpir_shapes(1, [3, 4, 5, 6]), 20 / 100, True),
    ]
    for seed, (name, run, planes, shapes, strength, is_old) in enumerate(cases):
        tables = random_tables(shapes, seed)
        save(DATA / f"{name}.pth", tables, is_old)
        made = run(tables, planes, strength)[:, :HEIGHT, :WIDTH]
        (DATA / f"{name}.f32").write_bytes(made.astype("<f4").tobytes())
    for seed, (name, layers, side) in enumerate([("small", 7, 5), ("large", 9, 6)], 6):
        tables = random_tables(artcnn_shapes(layers, side), seed)
        # So that most of the picture is between black and white.
        tables[f"const_{2 * layers - 1}"] += 0.5
        made, steps = artcnn(tables, name == "large")
        (DATA / f"artcnn_{name}.f32").write_bytes(made.astype("<f4").tobytes())
        # Black and white.
        tables["const_98"] = np.zeros((), "f4")
        tables["const_99"] = np.ones((), "f4")
        save_onnx(DATA / f"artcnn_{name}.onnx", tables, steps)
        if name == "small":
            # The same tables, but other steps between them.
            steps[2] = "Tanh"
            save_onnx(DATA / "artcnn_other.onnx", tables, steps)
            # Two that do not fit: one with a table too many, and one that makes too many planes.
            steps[2] = "Relu"
            save_onnx(DATA / "artcnn_more.onnx", tables | {"other": np.ones(2, "f4")}, steps)
            for last in (f"kernel_oih_{layers - 1}", f"const_{2 * layers - 1}"):
                tables[last] = np.concatenate([tables[last]] * 2)
            save_onnx(DATA / "artcnn_wide.onnx", tables, steps)
    for name, (make, step, extra) in test_network_steps.NETWORKS.items():
        network = make()
        network.save(DATA / f"steps_{name}.onnx")
        if extra is None:
            whole = padded(picture(network.planes), step)
        elif extra == "halfway":
            whole = halfway([padded(picture(3, frame), step) for frame in (0, 1)])
        else:
            whole = padded(picture(network.planes - 1), step)
            whole = np.concatenate([whole, np.full_like(whole[:1], extra)])
        made = network.run(whole)
        times = round(made.shape[1] / HEIGHT)
        made = np.clip(made[:, : times * HEIGHT, : times * WIDTH], 0, 1)
        print(name, times, f"{np.mean((made > 0) & (made < 1)):.0%} between black and white")
        if name == "colours":
            # Y stays as it was, and U and V are around 0.
            made = np.concatenate([unheld(1), made - 0.5])
        (DATA / f"steps_{name}.f32").write_bytes(made.astype("<f4").tobytes())
    # Two that do not fit: one with a table too many, and one that makes too many planes.
    more = [*ffdnet_shapes([5, 7, 4]), ("other", (2,))]
    save(DATA / "ffdnet_more.pth", random_tables(more, 4), True)
    wide = dpir_shapes(1, [1, 1, 1, 1], planes_made=3)
    save(DATA / "drunet_wide.pth", random_tables(wide, 5), True)


if __name__ == "__main__":
    main()
