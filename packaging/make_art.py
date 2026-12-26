#!/usr/bin/env python3
"""Draws every interface image, heart and bird. All artwork here is original to this project."""
import math, sys
from PIL import Image, ImageDraw

K = 8  # supersampling

def save(path, w, h, paint):
    im = Image.new("RGBA", (w * K, h * K), (0, 0, 0, 0))
    paint(ImageDraw.Draw(im), lambda *v: [x * K for x in v])
    im.resize((w, h), Image.LANCZOS).save(path)

def camera(d, s, x, y, u, ink, hole):
    d.rounded_rectangle(s(x, y + 2 * u, x + 14 * u, y + 11 * u), 2 * u * K, ink)
    d.polygon(s(x + 4 * u, y + 2 * u, x + 5 * u, y, x + 9 * u, y, x + 10 * u, y + 2 * u), ink)
    d.ellipse(s(x + 4 * u, y + 3.5 * u, x + 10 * u, y + 9.5 * u), hole)

def film(d, s, x, y, u, ink):
    d.rounded_rectangle(s(x, y, x + 9 * u, y + 9 * u), 2.5 * u * K, ink)
    d.polygon(s(x + 9.5 * u, y + 4.5 * u, x + 14 * u, y + 1 * u, x + 14 * u, y + 8 * u), ink)

RED, WHITE, DIM = (232, 66, 52, 255), (255, 255, 255, 255), (255, 255, 255, 110)

def button(kind):
    def paint(d, s):
        d.ellipse(s(1, 1, 101, 101), (150, 40, 32, 255))
        d.ellipse(s(4, 4, 98, 98), RED)
        camera(d, s, 30, 34, 3, WHITE, RED) if kind == "photo" else film(d, s, 30, 37, 3, WHITE)
    return paint

def badge(kind, ink=WHITE):
    def paint(d, s):
        d.ellipse(s(19, 19, 103, 103), (255, 255, 255, 60 if ink == WHITE else 30))
        if kind == "photo":
            camera(d, s, 40, 45, 3, ink, (232, 72, 63, 255))
        elif kind == "video":
            film(d, s, 40, 47, 3, ink)
        else:  # shots still to come in a 4-up, as filled tiles of a 2x2
            for i, (x, y) in enumerate([(41, 41), (63, 41), (41, 63), (63, 63)]):
                d.rounded_rectangle(s(x, y, x + 18, y + 18), 4 * K, ink if i >= 4 - kind else (255, 255, 255, 60))
    return paint

def stop(d, s):
    d.rounded_rectangle(s(12, 12, 34, 34), 5 * K, (0, 0, 0, 255))

def share(d, s):
    d.line(s(6, 12, 3, 12, 3, 27, 19, 27, 19, 12, 16, 12), (0, 0, 0, 255), 2 * K, "curve")
    d.line(s(11, 4, 11, 19), (0, 0, 0, 255), 2 * K)
    d.line(s(6, 8, 11, 3, 16, 8), (0, 0, 0, 255), 2 * K, "curve")

def close(d, s):
    d.ellipse(s(3, 4, 39, 40), (60, 60, 62, 235))
    for line in [(15, 16, 27, 28), (27, 16, 15, 28)]:
        d.line(s(*line), WHITE, 3 * K)

def pill(width, side):
    def paint(d, s):
        box = {"left": s(0, 1, 16, 26), "fill": s(-8, 1, 9, 26), "right": s(-12, 1, 4, 26)}[side]
        d.rounded_rectangle(box, 6 * K, (110, 110, 114, 255))
    return paint

def heart_points(cx, cy, r):
    for i in range(200):
        t = i / 200 * math.tau
        x = 16 * math.sin(t) ** 3
        y = 13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t)
        yield ((cx + x * r / 17) * K, (cy - y * r / 17) * K)

def heart(size):
    def paint(d, s):
        c = size / 2
        d.polygon(list(heart_points(c, c * 0.94, c * 0.96)), WHITE)
        d.polygon(list(heart_points(c, c * 0.94, c * 0.80)), (255, 106, 92, 255))
        d.ellipse(s(c * 0.45, c * 0.45, c * 0.75, c * 0.68), (255, 205, 196, 255))
    return paint

def bird(w, h, wing):
    def paint(d, s):
        u = w / 100
        d.polygon(s(72 * u, 34 * u, 98 * u, 20 * u, 92 * u, 46 * u), (222, 84, 66, 255))       # tail
        d.ellipse(s(16 * u, 22 * u, 82 * u, 68 * u), (250, 114, 89, 255))                       # body
        d.ellipse(s(28 * u, 46 * u, 68 * u, 68 * u), (255, 190, 150, 255))                      # belly
        d.polygon(s(2 * u, 44 * u, 20 * u, 36 * u, 20 * u, 52 * u), (255, 190, 25, 255))        # beak, facing left
        d.ellipse(s(26 * u, 32 * u, 40 * u, 46 * u), WHITE)
        d.ellipse(s(28 * u, 36 * u, 35 * u, 43 * u), (30, 30, 36, 255))
        tip = [60, 36, 16, 3][wing]
        d.polygon(s(44 * u, 42 * u, 70 * u, 44 * u, 76 * u, tip * u, 58 * u, (tip + 42) / 2 * u), (22, 160, 148, 255))
    return paint

out = sys.argv[1]
for name, kind in [("shutter", "photo"), ("record", "video")]:
    save(f"{out}/ui/{name}.png", 102, 102, button(kind))
for name, args in [("badge-photo", ("photo",)), ("badge-photo-dim", ("photo", DIM)), ("badge-video-dim", ("video", DIM)),
                   ("badge-left-1", (1,)), ("badge-left-2", (2,)), ("badge-left-3", (3,))]:
    save(f"{out}/ui/{name}.png", 122, 122, badge(*args))
save(f"{out}/ui/stop.png", 46, 46, stop)
save(f"{out}/ui/share.png", 22, 30, share)
save(f"{out}/ui/video-glyph.png", 28, 20, lambda d, s: film(d, s, 0, 1, 2, (0, 0, 0, 255)))
save(f"{out}/ui/close.png", 42, 44, close)
for side, width in [("left", 4), ("fill", 1), ("right", 4)]:
    save(f"{out}/ui/pill-{side}.png", width, 27, pill(width, side))
for name, size in [("small", 82), ("medium", 102), ("large", 144)]:
    save(f"{out}/hearts/{name}Heart.png", size, size, heart(size))
for name, w in [("Small", 110), ("Medium", 130), ("Large", 200)]:
    for wing in range(4):
        save(f"{out}/birds/bird{name}{wing}.png", w, int(w * 0.72), bird(w, int(w * 0.72), wing))
