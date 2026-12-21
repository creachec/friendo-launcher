"""Validate decoded assets, including MP3 gapless metadata and actual loop seams."""
import hashlib
import numpy as np
import soundfile as sf
from cues import CHARACTERS, SURFACES
from score import SCORES
from studio import OUT, SR

def check():
    files = set()
    hashes = set()
    def read(path):
        x, sr = sf.read(path, dtype="float32")
        assert sr == SR and x.ndim == 2 and x.shape[1] == 2, path
        assert np.isfinite(x).all() and .025 < np.std(x) and abs(x).max() < .85, path
        assert abs(x.mean()) < .002, path
        digest = hashlib.sha256(x).digest()
        assert digest not in hashes, path
        hashes.add(digest)
        files.add(path)
        return x

    total = 0
    for stem,_,bpm,*_ in SCORES:
        x = read(OUT/"bgm"/(stem+".mp3"))
        total += len(x)
        assert len(x) == round(128*60/bpm*SR), stem
        assert .062 < np.std(x) < .09, stem
        jumps = abs(x[1:]-x[:-1])
        seam = abs(x[-1]-x[0]).max()
        assert seam < max(.009,np.quantile(jumps,.9999)), (stem,seam)
        seconds = x[:len(x)//SR*SR].reshape(-1,SR,2)
        assert np.min(np.std(seconds,axis=(1,2))) > .012, stem
        print(stem, "%.2fs  peak %.3f  seam %.5f" % (len(x)/SR,abs(x).max(),seam))
    limits = {}
    for *_,slots in SURFACES.values():
        limits.update(zip(slots.split(),[.065,.24,.19,.11,.33,.24],strict=True))
    for name,(count,*_) in CHARACTERS.items():
        for i in range(1,count+1):
            limits[f"{name}_{i}"] = .88
    for name in ("boot_3 boot_vita launch_chime bubble_launch enter profile_tab omo_welcome "
                 "notif_banner notif_chat chat_send nav_friend error_popup overlay_pause peel_fast nuke_launch").split():
        limits[name] = 2.62
    for name,limit in limits.items():
        x = read(OUT/(name+".ogg"))
        assert len(x)/SR <= limit, name
        assert np.max(abs(x[[-1,0]])) < .025, name
    assert files == set(OUT.rglob("*.ogg")) | set(OUT.rglob("*.mp3"))
    print(f"{len(SCORES)} tracks ({total/SR:.2f}s), {len(limits)} effects, {len(hashes)} unique decodes")

if __name__ == "__main__":
    check()
