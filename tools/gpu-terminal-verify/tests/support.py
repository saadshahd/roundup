import importlib.util
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, ROOT / f'{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def solid(image_diff, width, height, color):
    return image_diff.Image(width, height, bytes(color) * (width * height))


def painted(image_diff, image, rect, color):
    data = bytearray(image.rgba)
    x0, y0, w, h = rect
    for y in range(y0, y0 + h):
        for x in range(x0, x0 + w):
            data[(y * image.width + x) * 4:(y * image.width + x) * 4 + 4] = bytes(color)
    return image_diff.Image(image.width, image.height, bytes(data))
