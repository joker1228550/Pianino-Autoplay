"""Independent reader for the native manual-check process counter sidecar.
Only synthetic CI journal inputs; does not execute PE or inspect user data.
"""
import hashlib
import struct

from accessibility_receipt import require

HEADER = 76
PAYLOAD = struct.Struct("<QQQQBQQQIII")
RECORD = PAYLOAD.size + 32
LIMIT = HEADER + 8192 * RECORD

def sha(data):
    return hashlib.sha256(data).digest()

def verify_resources(raw, journal):
    require(len(raw) <= LIMIT and len(raw) >= HEADER + 3 * RECORD
            and (len(raw)-HEADER) % RECORD == 0, "resource complete size")
    require(raw[:8] == b"PNRSTAT1" and raw[8:40] == sha(journal[:73])
            and struct.unpack_from("<I", raw, 40)[0] == 5000
            and sha(raw[:44]) == raw[44:76], "resource journal binding")
    events = [journal[i:i+96] for i in range(73,len(journal),96)]
    start = [i for i,e in enumerate(events,1) if e[16] == 8]
    stop = [i for i,e in enumerate(events,1) if e[16] == 9]
    require(len(start) == len(stop) == 1 and start[0] < stop[0], "manual resource boundaries")
    rows = []
    for sequence, at in enumerate(range(HEADER, len(raw), RECORD), 1):
        row = raw[at:at+RECORD]
        require(sha(row[:69]) == row[69:], "resource sample digest")
        values = PAYLOAD.unpack(row[:69])
        seq, session, elapsed, link, kind, cpu, private, working, handles, gdi, user = values
        require(seq == sequence and session == start[0] and start[0] <= link <= stop[0]
                and private > 0 and working > 0 and handles > 0,
                "resource record identity/domain")
        if rows:
            require(elapsed >= rows[-1][2] and link >= rows[-1][3] and cpu >= rows[-1][5],
                    "resource counter went backwards")
        else:
            require(kind == 1 and link == start[0], "resource initial sample")
        if kind == 2:
            require(start[0] <= link < stop[0], "periodic sample outside active journal")
        elif kind == 3:
            require(link == stop[0] and at+RECORD == len(raw), "resource final sample")
        else:
            require(kind == 1 and sequence == 1, "unexpected resource kind")
        require(elapsed >= struct.unpack_from("<Q", events[link-1], 38)[0],
                "resource sample predates its synced journal link")
        rows.append(values)
    require(rows[-1][4] == 3 and any(r[4] == 2 for r in rows)
            and rows[-1][2]-rows[0][2] >= 5000, "no real periodic resource coverage")
    lines = ["resource.origin=owned-process-win32-v1", "resource.status=complete",
             f"resource.samples={len(rows)}", "resource.interval-ms=5000",
             "resource.manual-sessions=1",
             f"resource.closed-session-cpu-100ns={rows[-1][5]-rows[0][5]}",
             f"resource.peak-private-bytes={max(r[6] for r in rows)}",
             f"resource.peak-working-set-bytes={max(r[7] for r in rows)}",
             f"resource.peak-handles={max(r[8] for r in rows)}",
             "resource.scope=process-counters-not-physical-latency"]
    for row in rows:
        lines.append(("resource.sample={};manual-start={};elapsed-ms={};journal-event={};kind={};"
                      "cpu-100ns={};private-bytes={};working-set-bytes={};handles={};gdi={};user={}").format(*row))
    return lines, len(rows)

def self_test():
    h = b"PNDIAG02" + bytes(33)
    journal = h + sha(h)
    for seq, kind in enumerate((1,8,2,9,3),1):
        data = struct.pack("<QQB",seq,0,kind) + bytes(21) + struct.pack("<Q",(seq-1)*5000) + bytes(18)
        require(len(data)==64,"synthetic journal geometry")
        journal += data + sha(data)
    head = b"PNRSTAT1"+sha(journal[:73])+struct.pack("<I",5000)
    raw = head+sha(head)
    for seq, link, elapsed, kind in ((1,2,5100,1),(2,3,10100,2),(3,4,15100,3)):
        data = PAYLOAD.pack(seq,2,elapsed,link,kind,seq*100,1000,900,12,4,3)
        raw += data+sha(data)
    require(verify_resources(raw,journal)[1]==3,"positive resource fixture")
    for bad in (raw[:-1],raw[:8]+bytes(32)+raw[40:],raw[:HEADER+10]+b"X"+raw[HEADER+11:]):
        try:
            verify_resources(bad,journal)
        except ValueError:
            pass
        else:
            raise ValueError("resource reader accepted corrupt input")
    return 4
