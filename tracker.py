"""Face tracker: reads 320x240 RGB frames on stdin, prints one line of face geometry per frame."""
import math, sys, time
import mediapipe as mp
import numpy as np
from mediapipe.tasks import python
from mediapipe.tasks.python import vision

W = 320
H = int(sys.argv[3]) if len(sys.argv) > 3 else 240  # follows the chosen aspect ratio
MAX_FACES = 100  # MediaPipe needs a number; this is beyond what a webcam frame can resolve


def create(delegate):
    options = vision.FaceLandmarkerOptions(
        base_options=python.BaseOptions(model_asset_path=sys.argv[1], delegate=delegate),
        running_mode=vision.RunningMode.VIDEO, num_faces=MAX_FACES)
    return vision.FaceLandmarker.create_from_options(options)


gpu = len(sys.argv) > 2 and sys.argv[2] == "gpu"
try:
    landmarker = create(python.BaseOptions.Delegate.GPU if gpu else python.BaseOptions.Delegate.CPU)
except Exception as error:
    print("GPU tracking unavailable:", error, file=sys.stderr)
    gpu, landmarker = False, create(python.BaseOptions.Delegate.CPU)


def geometry(p):
    mid = lambda a, b: [(p[a].x + p[b].x) / 2, (p[a].y + p[b].y) / 2]
    # distances are measured in units of frame height
    span = lambda a, b: math.hypot((p[a].x - p[b].x) * W / H, p[a].y - p[b].y)
    one, two = sorted([mid(33, 133), mid(362, 263)])
    roll = math.atan2(two[1] - one[1], (two[0] - one[0]) * W / H)
    return one + two + [p[1].x, p[1].y] + mid(13, 14) + mid(10, 152) + [span(234, 454) / 2, span(10, 152) / 2, roll]


tracks, next_id, last = [], 0, 0  # one entry per person: [id, geometry, frames since seen]
with landmarker:
    while True:
        data = sys.stdin.buffer.read(W * H * 3)
        if len(data) < W * H * 3:
            break
        last = max(last + 1, int(time.monotonic() * 1000))
        frame = np.frombuffer(data, np.uint8).reshape(H, W, 3).copy()
        kind = mp.ImageFormat.SRGB
        if gpu:  # the GPU path only takes four channels
            kind, frame = mp.ImageFormat.SRGBA, np.dstack([frame, np.full((H, W), 255, np.uint8)])
        result = landmarker.detect_for_video(mp.Image(image_format=kind, data=np.ascontiguousarray(frame)), last)
        faces = [geometry(p) for p in result.face_landmarks]
        for track in tracks:
            track[2] += 1
        free = list(tracks)
        for new in sorted(faces, key=lambda g: -g[10]):  # nearest people claim their track first
            apart = lambda t: math.hypot((new[8] - t[1][8]) * W / H, new[9] - t[1][9])
            best = min(free, key=apart, default=None)
            if best is not None and apart(best) < 2.0 * new[10]:
                free.remove(best)
                # steady when still, responsive when moving
                a = min(1.0, 0.35 + 14 * max(abs(n - o) for n, o in zip(new[:10], best[1][:10])))
                best[1], best[2] = [o + a * (n - o) for n, o in zip(new, best[1])], 0
            else:
                tracks.append([next_id, new, 0])
                next_id += 1
        tracks = [t for t in tracks if t[2] < 8]
        print(len(tracks), *(v for t in tracks for v in [t[0], *t[1]]), "gpu" if gpu else "cpu", flush=True)
