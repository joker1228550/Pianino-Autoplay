"""The queue's posted Back and its on-disk close baseline stay in order."""
import time

from accessibility_receipt import require
from playlist_accessibility_receipt import queue_file


def retain_hidden_close_baseline(proof):
    proof.invoke("hide-before-close", "playlist.back")
    hidden_at = time.monotonic()
    # Invoke only posts to the owner. Run 52035672710 copied the old zero
    # cursor before Back reached Deck::leave; WM_CLOSE itself saved correctly.
    # Observe the hidden playing owner before retaining Back's publication.
    proof.observe("closing-hidden", check=lambda nodes:
        "library.action.queue" in nodes and proof.metric(210) == 0 and proof.metric(215) == 2)
    proof.retain(proof.music / "queue.pnq", "queue-before-close.pnq")
    saved_position = queue_file((proof.output / "queue-before-close.pnq").read_bytes())["position"]
    require(saved_position > 0, "observed queue Back did not save its live cursor")
    proof.wait(lambda: proof.metric(223) > saved_position, "live cursor beyond the last Back save", 2)
    return hidden_at
