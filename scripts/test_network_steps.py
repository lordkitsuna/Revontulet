"""Small networks that use every step that files of ONNX can have here, for
`gen-test-networks.py`. It runs them in the plainest way, and writes such files."""

import math
import struct
from collections import OrderedDict

import numpy as np

FLOATS, WHOLES = 1, 7


def packed(number):
    made = b""
    number &= (1 << 64) - 1
    while number > 0x7F:
        made += bytes([number & 0x7F | 0x80])
        number >>= 7
    return made + bytes([number])


def field(number, content):
    """A field of a message of Protocol Buffers: a number, some bytes or a text."""
    if isinstance(content, int):
        return packed(number << 3) + packed(content)
    if isinstance(content, str):
        content = content.encode()
    return packed(number << 3 | 2) + packed(len(content)) + content


def setting(name, value):
    made = field(1, name)
    if isinstance(value, float):
        return made + packed(2 << 3 | 5) + struct.pack("<f", value) + field(20, 1)
    if isinstance(value, int):
        return made + field(3, value) + field(20, 2)
    if isinstance(value, str):
        return made + field(4, value) + field(20, 3)
    return made + b"".join(field(8, number) for number in value) + field(20, 7)


class Network:
    """A list of steps. Each method adds one, and returns the name of what it makes."""

    def __init__(self, planes, seed, version=16):
        self.planes, self.version = planes, version
        self.random = np.random.default_rng(seed)
        self.steps, self.tables = [], OrderedDict()

    def table(self, numbers):
        numbers = np.asarray(numbers)
        name = f"table_{len(self.tables)}"
        self.tables[name] = numbers.astype("f4" if numbers.dtype.kind == "f" else "i8")
        return name

    def step(self, kind, *inputs, count=1, **settings):
        made = [f"{kind}_{len(self.steps)}_{part}" for part in range(count)]
        inputs = [name if isinstance(name, str) else self.table(name) for name in inputs]
        self.steps.append((kind, inputs, made, settings))
        return made[0] if count == 1 else made

    def conv(self, source, read, made, sides=(3, 3), has_bias=True, kind="Conv", **settings):
        shape = (read, made) if kind == "ConvTranspose" else (made, read)
        weights = self.random.normal(0, 1 / np.sqrt(read * np.prod(sides)), (*shape, *sides))
        biases = [self.random.normal(0, 0.1, made)] if has_bias else []
        return self.step(kind, source, weights, *biases, kernel_shape=list(sides), **settings)

    def save(self, path):
        graph = b""
        for kind, inputs, made, settings in self.steps:
            step = b"".join(field(1, name) for name in inputs)
            step += b"".join(field(2, name) for name in made) + field(4, kind)
            graph += field(1, step + b"".join(field(5, setting(*one)) for one in settings.items()))
        graph += field(2, "test")
        for name, table in self.tables.items():
            sides = b"".join(field(1, side) for side in table.shape)
            kind = FLOATS if table.dtype == "f4" else WHOLES
            graph += field(5, sides + field(2, kind) + field(8, name) + field(9, table.tobytes()))

        def named(name, sides):
            sides = b"".join(field(1, field(1, s) if s else field(2, "any")) for s in sides)
            return field(1, name) + field(2, field(1, field(1, 1) + field(2, sides)))

        graph += field(11, named("input", [1, self.planes, 0, 0]))
        graph += field(12, named(self.steps[-1][2][0], [1, 0, 0, 0]))
        path.write_bytes(field(1, 8) + field(7, graph) + field(8, field(1, "") + field(2, self.version)))

    def run(self, picture):
        known = {
            name: table.astype("f8") if table.dtype == "f4" else table
            for name, table in self.tables.items()
        }
        known |= {"input": picture[None], "": None}
        for kind, inputs, names, settings in self.steps:
            made = STEPS[kind](*(known[name] for name in inputs), **settings)
            known |= zip(names, made if isinstance(made, list) else [made])
        return known[self.steps[-1][2][0]][0]


def conv(source, weights, biases=None, strides=(1, 1), pads=(0, 0, 0, 0), auto_pad="NOTSET", **_):
    if auto_pad != "NOTSET":
        # For steps of one sample: the result is as large as the picture.
        missing = np.array(weights.shape[2:]) - 1
        less, more = missing // 2, missing - missing // 2
        pads = (*less, *more) if auto_pad == "SAME_UPPER" else (*more, *less)
    source = np.pad(source, ((0, 0), (0, 0), pads[0::2], pads[1::2]))
    made, _, rows, columns = weights.shape
    height = (source.shape[2] - rows) // strides[0] + 1
    width = (source.shape[3] - columns) // strides[1] + 1
    result = np.zeros((1, made, height, width))
    for y in range(height):
        for x in range(width):
            top, left = y * strides[0], x * strides[1]
            window = source[0, :, top : top + rows, left : left + columns]
            result[0, :, y, x] = np.tensordot(weights, window, 3)
    return result if biases is None else result + biases[:, None, None]


def conv_transpose(
    source, weights, biases=None, strides=(1, 1), pads=(0, 0, 0, 0), output_padding=(0, 0), **_
):
    _, _, height, width = source.shape
    _, made, rows, columns = weights.shape
    wide = np.zeros(
        (
            1,
            made,
            (height - 1) * strides[0] + rows + output_padding[0],
            (width - 1) * strides[1] + columns + output_padding[1],
        )
    )
    for y in range(height):
        for x in range(width):
            top, left = y * strides[0], x * strides[1]
            spread = np.tensordot(source[0, :, y, x], weights, 1)
            wide[0, :, top : top + rows, left : left + columns] += spread
    wide = wide[:, :, pads[0] : wide.shape[2] - pads[2], pads[1] : wide.shape[3] - pads[3]]
    return wide if biases is None else wide + biases[:, None, None]


def resize(source, _, scales, mode, coordinate_transformation_mode, nearest_mode="floor", **_rest):
    def along(source, axis, scale):
        count = source.shape[axis]
        made = np.arange(round(count * scale))
        place = {
            "half_pixel": (made + 0.5) / scale - 0.5,
            "asymmetric": made / scale,
            "align_corners": made * (count - 1) / max(len(made) - 1, 1),
        }[coordinate_transformation_mode]

        def taken(place):
            return np.take(source, np.clip(place, 0, count - 1).astype(int), axis)

        if mode == "nearest":
            return taken(np.floor(place) if nearest_mode == "floor" else np.ceil(place - 0.5))
        share = (place - np.floor(place)).reshape([-1 if at == axis else 1 for at in range(4)])
        return taken(np.floor(place)) * (1 - share) + taken(np.floor(place) + 1) * share

    return along(along(source, 2, scales[2]), 3, scales[3])


def grid_sample(source, grid, align_corners, padding_mode, **_):
    batches, planes, height, width = source.shape
    made = np.zeros((batches, planes, *grid.shape[1:3]))
    for batch, y, x in np.ndindex(grid.shape[:3]):
        place = []
        for given, side in zip(grid[batch, y, x], (width, height)):
            at = (given + 1) / 2 * (side - 1) if align_corners else ((given + 1) * side - 1) / 2
            place.append(np.clip(at, 0, side - 1) if padding_mode == "border" else at)
        left, top = np.floor(place).astype(int)
        for down in (0, 1):
            for across in (0, 1):
                share = 1 - abs(place[0] - left - across)
                share *= 1 - abs(place[1] - top - down)
                if 0 <= left + across < width and 0 <= top + down < height:
                    made[batch, :, y, x] += share * source[batch, :, top + down, left + across]
    return made


def depth_to_space(source, blocksize, mode):
    _, planes, height, width = source.shape
    planes //= blocksize**2
    if mode == "CRD":
        blocks = source.reshape(planes, blocksize, blocksize, height, width)
        blocks = blocks.transpose(0, 3, 1, 4, 2)
    else:
        blocks = source.reshape(blocksize, blocksize, planes, height, width)
        blocks = blocks.transpose(2, 3, 0, 4, 1)
    return blocks.reshape(1, planes, height * blocksize, width * blocksize)


def space_to_depth(source, blocksize):
    parts = [
        source[:, :, y::blocksize, x::blocksize] for y in range(blocksize) for x in range(blocksize)
    ]
    return np.concatenate(parts, 1)


def cut(source, starts, ends, axes, _steps=None):
    spans = [slice(None)] * source.ndim
    for start, end, axis in zip(starts, ends, axes):
        spans[int(axis)] = slice(int(start), int(end))
    return source[tuple(spans)]


def pad(source, pads, value=0.0, mode="constant"):
    sides = [(int(pads[axis]), int(pads[axis + 4])) for axis in range(4)]
    more = {"constant_values": value} if mode == "constant" else {}
    return np.pad(source, sides, mode, **more)


def reshape(source, shape):
    old = (*source.shape, *[0] * len(shape))
    return source.reshape([int(new) or old for new, old in zip(shape, old)])


def split(source, parts=None, axis=0, num_outputs=None):
    return np.split(source, num_outputs or np.cumsum(parts)[:-1], axis)


def scatter(source, places, updates):
    made = source.copy()
    made[tuple(places.T)] = updates
    return made


def softmax(x, axis):
    shares = np.exp(x - x.max(axis, keepdims=True))
    return shares / shares.sum(axis, keepdims=True)


def normalize(x, factors, biases, axis, epsilon):
    mean = x.mean(axis, keepdims=True)
    spread = np.sqrt(((x - mean) ** 2).mean(axis, keepdims=True) + epsilon)
    return (x - mean) / spread * factors + biases


def erf(x):
    return np.vectorize(math.erf)(x)


def divide(one, other):
    return one / other if one.dtype.kind == "f" else one // other


def batches(layer):
    """Runs a layer on one picture after the other."""
    return lambda source, *tables, **settings: np.concatenate(
        [layer(one[None], *tables, **settings) for one in source]
    )


STEPS = {
    "Conv": batches(conv),
    "ConvTranspose": batches(conv_transpose),
    "Relu": lambda x: np.maximum(x, 0),
    "LeakyRelu": lambda x, alpha: np.where(x < 0, x * alpha, x),
    "PRelu": lambda x, slopes: np.where(x < 0, x * slopes, x),
    "Sigmoid": lambda x: 1 / (1 + np.exp(-x)),
    "Clip": lambda x, least, most: np.clip(x, least, most),
    "Identity": lambda x: x,
    "Add": np.add,
    "Sub": np.subtract,
    "Mul": np.multiply,
    "Div": divide,
    "Mod": np.mod,
    "Neg": np.negative,
    "Equal": np.equal,
    "Not": np.logical_not,
    "Where": np.where,
    "Cast": lambda x, to: x.astype({FLOATS: "f8", WHOLES: "i8"}[to]),
    "Shape": lambda x: np.array(x.shape),
    "Gather": lambda x, places, axis: np.take(x, places, axis),
    "Unsqueeze": lambda x, axes: np.expand_dims(x, tuple(axes)),
    "Squeeze": lambda x, axes: np.squeeze(x, tuple(axes)),
    "ConstantOfShape": np.zeros,
    "Range": np.arange,
    "Expand": lambda x, shape: np.broadcast_to(x, np.broadcast_shapes(x.shape, tuple(shape))),
    "ScatterND": scatter,
    "MatMul": np.matmul,
    "Softmax": softmax,
    "LayerNormalization": normalize,
    "Erf": erf,
    "Gelu": lambda x: x * (1 + erf(x / math.sqrt(2))) / 2,
    "Min": np.minimum,
    "Max": np.maximum,
    "Concat": lambda *parts, axis: np.concatenate(parts, axis),
    "Split": split,
    "Slice": cut,
    "Pad": pad,
    "GlobalAveragePool": lambda x: x.mean((2, 3), keepdims=True),
    "ReduceMean": lambda x, axes, keepdims: x.mean(tuple(axes), keepdims=True),
    "Resize": resize,
    "GridSample": grid_sample,
    "DepthToSpace": depth_to_space,
    "SpaceToDepth": space_to_depth,
    "Reshape": reshape,
    "Transpose": lambda x, perm: x.transpose(perm),
}


def margins(side):
    return [0, 0, side, side, 0, 0, side, side]


def unet():
    """Like those of waifu2x and Real-CUGAN: margins, and planes that count by their mean."""
    net = Network(3, 20)
    wide = net.step("Pad", "input", margins(4), mode="reflect")
    first = net.step("LeakyRelu", net.conv(wide, 3, 6), alpha=0.1)
    half = net.step("Relu", net.conv(first, 6, 9, (2, 2), strides=[2, 2]))
    mean = net.step("ReduceMean", half, axes=[2, 3], keepdims=1)
    counts = net.step("Relu", net.conv(mean, 9, 3, (1, 1)))
    counts = net.step("Sigmoid", net.conv(counts, 3, 9, (1, 1)))
    half = net.step("Mul", half, counts)
    whole = net.conv(half, 9, 6, (2, 2), False, "ConvTranspose", strides=[2, 2])
    # The layer before is read twice, so it cannot take over what comes after it.
    cut_first = net.step("Slice", first, [1, 1], [-1, -1], [2, 3])
    whole = net.step("Add", net.conv(whole, 6, 6), cut_first)
    large = net.conv(
        whole, 6, 3, (4, 4), True, "ConvTranspose", strides=[2, 2], pads=[3, 3, 3, 3]
    )
    large = net.step("Slice", large, [2, 2], [-2, -2], [2, 3])
    net.step("Add", net.step("Mul", large, 0.2), 0.5)
    return net


def compact():
    """Like the small ones of Real-ESRGAN. With strides and windows that are less usual."""
    net = Network(1, 21)
    made = net.step("PRelu", net.conv("input", 1, 6, pads=[1] * 4), np.full((6, 1, 1), 0.2))
    slopes = net.random.uniform(-0.3, 0.4, (1, 6, 1, 1))
    made = net.step("PRelu", net.conv(made, 6, 6, (3, 5), pads=[0, 3, 2, 1]), slopes)
    less = net.conv(made, 6, 7, strides=[2, 2], pads=[1] * 4)
    less = net.step("Clip", less, -0.5, 0.75)
    more = net.conv(
        less, 7, 6, (3, 3), True, "ConvTranspose",
        strides=[2, 2], pads=[1] * 4, output_padding=[1, 1],
    )  # fmt: skip
    kept = net.conv(net.step("Add", made, more), 6, 6, pads=[1] * 4)
    kept = net.step("Add", kept, made)
    # The layer can add this by itself.
    kept = net.step("Add", net.conv(kept, 6, 6, pads=[1] * 4), kept)
    made = net.step("DepthToSpace", net.conv(kept, 6, 4, pads=[1] * 4), blocksize=2, mode="CRD")
    near = net.step(
        "Resize", "input", "", np.array([1.0, 1, 2, 2]), mode="nearest",
        coordinate_transformation_mode="asymmetric", nearest_mode="floor",
    )  # fmt: skip
    net.step("Add", net.step("Mul", made, 0.2), near)
    return net


def flow():
    """Like RIFE, and all else."""
    net = Network(3, 22)

    def resized(source, scale, places, mode="linear", **settings):
        scales = np.array([1.0, 1, *scale])
        settings["coordinate_transformation_mode"] = places
        return net.step("Resize", source, "", scales, mode=mode, **settings)

    one, two = net.step("Split", "input", [1, 2], count=2, axis=1)
    five = net.step("Concat", two, one, two, axis=1)
    half = resized(five, (0.5, 0.5), "half_pixel")
    places = net.conv(half, 5, 4, pads=[1] * 4)
    places = resized(places, (2, 2), "half_pixel")
    pairs = net.step("Reshape", places, [2, 2, 0, 0])
    pairs = net.step("Mul", pairs, np.array([1.5, 0.8]).reshape(1, 2, 1, 1))
    pairs = net.step("Transpose", pairs, perm=[0, 2, 3, 1])
    both = net.step("Concat", "input", "input", axis=0)
    warped = net.step(
        "GridSample", both, pairs, mode="bilinear", padding_mode="border", align_corners=1
    )
    other = net.step(
        "GridSample", both, pairs, mode="bilinear", padding_mode="zeros", align_corners=0
    )
    warped = net.step("Max", warped, net.step("Mul", other, 1.25))
    before, after = net.step("Split", warped, [1, 1], count=2, axis=0)
    share = net.step("Sigmoid", net.step("Slice", places, [2], [3], [1]))
    made = net.step("Mul", before, share)
    made = net.step("Add", made, net.step("Mul", after, net.step("Sub", 1.0, share)))

    blocks = net.step("SpaceToDepth", made, blocksize=2)
    blocks = net.step("Div", blocks, net.random.uniform(0.8, 1.5, (12, 1, 1)))
    blocks = net.step("Min", blocks, net.step("Identity", 0.9))
    made = net.step("DepthToSpace", blocks, blocksize=2, mode="DCR")
    made = net.step("Sub", made, net.step("GlobalAveragePool", made))

    edge = net.step("Pad", "input", margins(2), mode="edge")
    edge = net.step("Pad", edge, [0, 0, 1, 0, 0, 0, 0, 1], 0.25, mode="constant")
    edge = net.step("Slice", edge, [0, 3], [-5, 2**63 - 1], [2, 3])
    edge = net.step("Slice", edge, [0], [-2], [3])
    less = resized(edge, (0.5, 0.5), "align_corners")
    near = resized(
        edge, (0.5, 0.5), "half_pixel", "nearest", nearest_mode="round_prefer_floor"
    )
    less = net.step("Add", less, near)
    edge = resized(less, (2, 2), "asymmetric", "nearest", nearest_mode="floor")
    made = net.step("Add", net.step("Mul", made, 0.6), net.step("Mul", edge, 0.45))
    net.step("Concat", *net.step("Split", made, [1, 1, 1], count=3, axis=1), axis=1)
    return net


def filled():
    """Takes a plane with the strength, as DPIR does."""
    net = Network(4, 23)
    # Two means, and nothing before or between them.
    means = [net.step("GlobalAveragePool", "input") for _ in range(2)]
    made = net.step("Relu", net.conv("input", 4, 5, pads=[1] * 4))
    made = net.conv(made, 5, 3, pads=[1] * 4)
    for mean in means:
        made = net.step("Add", made, net.conv(mean, 4, 3, (1, 1)))
    net.step("Add", net.step("Mul", made, 0.2), 0.5)
    return net


def colours():
    """Makes U and V from all planes of YUV, as the networks of ArtCNN for colour do."""
    net = Network(3, 27)
    made = net.step("Relu", net.conv("input", 3, 6, (4, 3), auto_pad="SAME_UPPER"))
    made = net.conv(made, 6, 2, (2, 3), auto_pad="SAME_LOWER")
    net.step("Add", net.step("Mul", made, 0.4), 0.5)
    return net


def between():
    """Like RIFE: takes two frames, how far the result is between them, and places. Runs layers on
    both frames at once."""
    net = Network(11, 24)
    frames, time, places, steps = net.step("Split", "input", [6, 1, 2, 2], count=4, axis=1)
    pair = net.step("Reshape", frames, [2, 3, 0, 0])
    seen = net.step("LeakyRelu", net.conv(pair, 3, 5, strides=[2, 2], pads=[1] * 4), alpha=0.2)
    seen = net.conv(
        seen, 5, 6, (4, 4), True, "ConvTranspose", strides=[2, 2], pads=[1] * 4
    )
    some, _ = net.step("Split", seen, [2, 4], count=2, axis=1)
    both = net.step("Concat", pair, some, axis=1)
    both = net.step("Concat", net.step("Reshape", both, [1, 10, 0, 0]), time, axis=1)
    moves = net.step("Mul", net.conv(both, 11, 4, pads=[1] * 4), 2.0)
    moves = net.step("Mul", net.step("Reshape", moves, [2, 2, 0, 0]), steps)
    moves = net.step("Transpose", net.step("Add", places, moves), perm=[0, 2, 3, 1])
    moved = net.step(
        "GridSample", pair, moves, mode="bilinear", padding_mode="border", align_corners=1
    )
    before, after = net.step("Split", moved, [1, 1], count=2, axis=0)
    before = net.step("Mul", before, net.step("Sub", 1.0, time))
    net.step("Add", before, net.step("Mul", after, time))
    return net


class Attention(Network):
    """With what networks have that look at windows. Sizes are worked out from the picture."""

    def sides(self, source):
        """The rows and columns of a picture whose planes are last."""
        shape = self.step("Shape", source)
        return [self.step("Gather", shape, [side], axis=0) for side in (1, 2)]

    def linear(self, source, read, made, is_flipped=False):
        weights = self.random.normal(0, 1 / np.sqrt(read), (read, made))
        product = self.step("MatMul", source, weights)
        biases = self.random.normal(0, 0.1, made)
        return self.step("Add", *([biases, product] if is_flipped else [product, biases]))

    def rolled(self, source, rows, columns):
        """Moves a picture to the left and up. What leaves it comes in on the other side."""
        for axis, far in ((1, rows), (2, columns)):
            end = 2**63 - 1
            parts = [([far], [end]), ([0], [far])]
            parts = [self.step("Slice", source, *part, [axis], [1]) for part in parts]
            source = self.step("Concat", *parts, axis=axis)
        return source

    def windows(self, source, planes, window):
        """Returns windows of samples, and the sides with which they become a picture again."""
        rows, columns = self.sides(source)
        down, across = [
            self.step("Div", side, [inner]) for side, inner in zip((rows, columns), window)
        ]
        blocks = [[1], down, [window[0]], across, [window[1]], [planes]]
        blocks = self.step("Reshape", source, self.step("Concat", *blocks, axis=0))
        blocks = self.step("Transpose", blocks, perm=[0, 1, 3, 2, 4, 5])
        made = self.step("Reshape", blocks, [-1, window[0] * window[1], planes])
        before = [[1], down, across, [window[0]], [window[1]], [planes]]
        before = self.step("Concat", *before, axis=0)
        return made, before, self.step("Concat", [1], rows, columns, [planes], axis=0)

    def whole(self, windows, before, after):
        blocks = self.step("Reshape", windows, before)
        return self.step("Reshape", self.step("Transpose", blocks, perm=[0, 1, 3, 2, 4, 5]), after)

    def strangers(self, source, window, shift):
        """Which samples of each window came from different sides of the picture."""
        marks = []
        for side, far in zip(self.sides(source), shift):
            zeros = self.step("Cast", self.step("ConstantOfShape", side), to=WHOLES)
            last = self.step("Range", self.step("Sub", self.scalar(side), far), self.scalar(side), 1)
            last = self.step("Unsqueeze", last, [1])
            ones = self.step("Expand", [1], [far])
            marks.append(self.step("ScatterND", zeros, last, ones))
        rows, columns = marks
        marks = self.step("Add", self.step("Mul", self.step("Unsqueeze", rows, [1]), 2), columns)
        marks = self.step("Unsqueeze", marks, [0, 3])
        marks, _, _ = self.windows(marks, 1, window)
        marks = self.step("Squeeze", marks, [2])
        others = self.step("Sub", self.step("Unsqueeze", marks, [1]), self.step("Unsqueeze", marks, [2]))
        return self.step("Not", self.step("Equal", others, 0))

    def scalar(self, side):
        return self.step("Squeeze", side, [0])


def windows():
    """Like the newer ones of waifu2x. Says nothing of what sizes it takes."""
    net = Attention(3, 25)
    wide = net.step("Pad", "input", margins(1), mode="edge")
    first = net.step("LeakyRelu", net.conv(wide, 3, 16), alpha=0.1)
    made = net.step("Transpose", first, perm=[0, 2, 3, 1])

    def attention(source, window, shift):
        moved = net.rolled(source, *shift) if shift else source
        blocks, before, after = net.windows(moved, 16, window)
        samples = window[0] * window[1]
        all_three = net.linear(blocks, 16, 48, True)
        all_three = net.step("Reshape", all_three, [-1, samples, 3, 2, 8])
        all_three = net.step("Transpose", all_three, perm=[0, 2, 3, 1, 4])
        queries, keys, values = net.step("Split", all_three, [1, 1, 1], count=3, axis=1)
        queries = net.step("Mul", queries, 1.5)
        scores = net.step("MatMul", queries, net.step("Transpose", keys, perm=[0, 1, 2, 4, 3]))
        scores = net.step("Add", scores, net.random.normal(0, 1, (1, 1, 2, samples, samples)))
        if shift:
            hidden = net.step("Where", net.strangers(source, window, shift), -100.0, 0.0)
            hidden = net.step("Unsqueeze", net.step("Unsqueeze", hidden, [1]), [0])
            scores = net.step("Reshape", scores, [1, -1, 2, samples, samples])
            scores = net.step("Reshape", net.step("Add", scores, hidden), [-1, 2, samples, samples])
        else:
            scores = net.step("Squeeze", scores, [1])
        shares = net.step("Softmax", scores, axis=-1)
        seen = net.step("MatMul", shares, net.step("Squeeze", values, [1]))
        seen = net.step("Transpose", seen, perm=[0, 2, 1, 3])
        seen = net.linear(net.step("Reshape", seen, [-1, samples, 16]), 16, 16, True)
        seen = net.whole(seen, before, after)
        if shift:
            seen = net.rolled(seen, -shift[0], -shift[1])
        made = net.step("Add", source, seen)
        more = net.linear(made, 16, 20)
        curve = net.step("Erf", net.step("Div", more, math.sqrt(2)))
        more = net.step("Mul", more, net.step("Add", curve, 1.0))
        return net.step("Add", made, net.linear(net.step("Mul", more, 0.5), 20, 16))

    made = attention(made, (4, 4), None)
    made = attention(made, (2, 4), (1, 3))
    made = net.step("Transpose", net.linear(made, 16, 12), perm=[0, 3, 1, 2])
    made = net.step("DepthToSpace", made, blocksize=2, mode="CRD")
    net.step("Add", net.step("Mul", made, 0.1), 0.5)
    return net


def blocks():
    """Like SCUNet and SwinIR: fills frames up to a multiple of 8, and cuts that off again. The
    planes of a head are no multiple of four."""
    net = Attention(1, 26, version=20)
    sides = net.step("Shape", "input")
    missing = [
        net.step("Mod", net.step("Sub", 8, net.step("Gather", sides, [side], axis=0)), 8)
        for side in (2, 3)
    ]
    edges = net.step("Concat", [0] * 6, *missing, axis=0)
    wide = net.step("Pad", "input", edges, mode="edge")
    first = net.conv(wide, 1, 20, pads=[1] * 4)
    less = net.conv(first, 20, 20, (2, 2), False, strides=[2, 2])

    def attention(source, shift):
        """`source` has its planes first."""
        source = net.step("Transpose", source, perm=[0, 2, 3, 1])
        tables = [net.random.normal(mean, 0.2, 10) for mean in (1, 0)]
        made = net.step("LayerNormalization", source, *tables, axis=-1, epsilon=1e-5)
        made = net.rolled(made, shift, shift) if shift else made
        made, before, after = net.windows(made, 10, (4, 4))
        made = net.step("Reshape", net.linear(made, 10, 30), [-1, 16, 3, 2, 5])
        made = net.step("Transpose", made, perm=[2, 0, 3, 1, 4])
        queries, keys, values = net.step("Split", made, count=3, axis=0, num_outputs=3)
        scores = net.step("MatMul", queries, net.step("Transpose", keys, perm=[0, 1, 2, 4, 3]))
        scores = net.step("Div", scores, 2.0)
        scores = net.step("Add", scores, net.random.normal(0, 1, (2, 16, 16)))
        if shift:
            hidden = net.step("Unsqueeze", net.strangers(source, (4, 4), (shift, shift)), [1])
            scores = net.step("Where", hidden, -100.0, scores)
        seen = net.step("MatMul", net.step("Softmax", scores, axis=4), values)
        seen = net.step("Transpose", seen, perm=[1, 3, 0, 2, 4])
        seen = net.linear(net.step("Reshape", seen, [-1, 16, 10]), 10, 10)
        seen = net.whole(seen, before, after)
        made = net.rolled(seen, -shift, -shift) if shift else seen
        made = net.step("Gelu", net.step("Add", source, made))
        return net.step("Transpose", made, perm=[0, 3, 1, 2])

    parts = net.step("Split", less, [10, 10], count=2, axis=1)
    made = [attention(part, shift) for part, shift in zip(parts, (0, 2))]
    made = net.step("Add", net.step("Concat", *made, axis=1), less)
    more = net.conv(made, 20, 20, (2, 2), False, "ConvTranspose", strides=[2, 2])
    made = net.conv(net.step("Add", more, first), 20, 1, pads=[1] * 4)
    made = net.step("Add", net.step("Mul", made, 0.1), 0.5)
    net.step("Pad", made, net.step("Neg", edges), mode="constant")
    return net


# How each is made, what the sides of a picture have to be a multiple of, and what fills one more
# plane. Or `halfway`, for one that makes a picture halfway between two.
NETWORKS = {
    "unet": (unet, 2, None),
    "compact": (compact, 2, None),
    "flow": (flow, 2, None),
    "filled": (filled, 1, 0.25),
    "colours": (colours, 1, None),
    "between": (between, 2, "halfway"),
    "windows": (windows, 4, None),
    "blocks": (blocks, 8, None),
}
