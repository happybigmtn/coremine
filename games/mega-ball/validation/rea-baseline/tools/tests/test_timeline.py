"""MB-31 (codex-c7492549 B1): which video frame shows each source frame, for grab.py and camera.py.
Run: python3 -m unittest discover -s tools/tests   (from rea-baseline/)"""
import json, os, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from grab import video_starts

FRAMES = [{'ts': 5000.0 + t} for t in (0, 16.7, 100, 2000, 2083.3)]


def capture(video=None):
    d = tempfile.mkdtemp()
    json.dump(FRAMES, open(os.path.join(d, 'frames.json'), 'w'))
    if video is not None:
        json.dump(video, open(os.path.join(d, 'video.json'), 'w'))
    return d


class VideoStarts(unittest.TestCase):
    def test_a_capture_without_video_json_has_one_video_frame_per_source_frame(self):
        self.assertEqual(video_starts(capture(), FRAMES), [0, 1, 2, 3, 4])

    def test_an_mb26_capture_without_starts_maps_timestamps_onto_its_fps(self):
        # written by MB-26 before the encoder recorded starts: firstTs and fps only
        self.assertEqual(video_starts(capture({'fps': 60, 'firstTs': 5000.0}), FRAMES), [0, 1, 6, 120, 125])

    def test_recorded_starts_are_used_as_written(self):
        self.assertEqual(video_starts(capture({'fps': 60, 'firstTs': 5000.0, 'starts': [0, 1, 6, 120, 125]}), FRAMES), [0, 1, 6, 120, 125])


if __name__ == '__main__':
    unittest.main()
