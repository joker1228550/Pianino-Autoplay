from pathlib import Path
import base64, hashlib, json
import xml.etree.ElementTree as ET
from upgrade_contract3182 import require, read, sha, decode_json, public_drive_url, BASELINE, BASELINE_APP_SHA, BASELINE_UPDATER_SHA, KEY_SHA, CHANNEL_SHA, VERSION, BASELINE_VERSION, HARNESS_FILES, valid_sha, write_new, verify_feed_shape
HERE=Path(__file__).resolve().parent
APP_SHA="61a07d3b051d349b198951234fc131a4905adbc9dd51e5f3c2d6139d1e69ad75"
PACKAGE={"url":"https://drive.google.com/uc?export=download&id=1o1DQqoW_A02RBTSTSFUv0i8Td2ppG2zS","sha256":"e1f6d8104c37bbb5cefa5a667aff30cbce9a649d2516a5f88d2839eafe47a143","bytes":24932607}
PREVIOUS_FEED={"url":"https://drive.google.com/uc?export=download&id=16rl293Q85NpEOWP8FP6TXFq8Y0xyxkkk","sha256":"92d49d5946793ef66f8f77b1ee0d91058d8e23f06cc81720536f53c48a51c830","bytes":2118}
PREVIOUS_PACKAGE={"url":"https://drive.google.com/uc?export=download&id=1wP57jP-vCspgemSy3QzfRpgtpFxk7h64","sha256":"4b99dd0d7b067f94d8620106fa2779dbb5fb14fd7aeebdafaf6f7512d5284cb1","bytes":24930856}
STABLE_URL="https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb"
PINS={"schema":"pianino-upgrade-inputs3182-v1","version":VERSION,"baseline_version":BASELINE_VERSION,
      "candidate_source_tree_sha256":"b1dc14ff83489a4636581bcf369d2bc0576650f91e4fe4ef1c27ce37f5c7aed6",
      "candidate_native_report_sha256":"a5a2172d52eb51bff1d9d89aa2ac6f9b9a4142769c3c24ce45b916ca671bf9bc",
      "candidate_build_identity_sha256":"f9a15605bd295966e6db77b853ce4b45af0deec8f5f5e8ac4feae55b3bae21ce",
      "application_sha256":APP_SHA,"package":PACKAGE,"private_key_included":False,"publication_performed":False}

def digest(data):
    return hashlib.sha256(data).hexdigest()

def verify_signature(channel_bytes,feed_path,expected_version,package):
    require(digest(channel_bytes)==CHANNEL_SHA,"Trust configuration differs")
    channel=decode_json(channel_bytes)
    xml=channel["PublicKeyXml"]
    require(digest(xml.encode("utf-8"))==KEY_SHA,"Public trust key differs")
    require(channel["FeedUrl"]==STABLE_URL,"Permanent channel differs")
    public=ET.fromstring(xml)
    n=int.from_bytes(base64.b64decode(public.findtext("Modulus"),validate=True),"big")
    e=int.from_bytes(base64.b64decode(public.findtext("Exponent"),validate=True),"big")
    envelope=read(feed_path,200000)
    require(set(envelope)=={"Algorithm","Payload","Signature","SchemaVersion"} and envelope["SchemaVersion"]==1 and envelope["Algorithm"]=="RSA-SHA256","Envelope differs")
    raw=base64.b64decode(envelope["Payload"],validate=True)
    signature=base64.b64decode(envelope["Signature"],validate=True)
    k=(n.bit_length()+7)//8
    require(len(signature)==k and int.from_bytes(signature,"big")<n,"Signature length differs")
    info=bytes.fromhex("3031300d060960864801650304020105000420")+hashlib.sha256(raw).digest()
    encoded=b"\x00\x01"+b"\xff"*(k-len(info)-3)+b"\x00"+info
    require(pow(int.from_bytes(signature,"big"),e,n).to_bytes(k,"big")==encoded,"Signature does not match old trust")
    payload=decode_json(raw)
    require(payload["Version"]==expected_version and payload["Product"]=="PianinoStudio" and payload["SchemaVersion"]==1
            and payload["Sha256"]==package["sha256"] and payload["Length"]==package["bytes"] and payload["PackageUrl"]==package["url"],
            "Signed candidate identity differs")
    return payload

def make_inputs(feed_path,feed_url,channel):
    public_drive_url(feed_url)
    require(feed_url not in (STABLE_URL,PACKAGE["url"],PREVIOUS_FEED["url"],PREVIOUS_PACKAGE["url"]),"Need distinct staged feed")
    require(0<feed_path.stat().st_size<=200000,"Invalid staged feed size")
    verify_signature(channel,feed_path,VERSION,PACKAGE)
    return dict(PINS,feed={"url":feed_url,"sha256":sha(feed_path),"bytes":feed_path.stat().st_size},
                harness_files_sha256={name:sha(HERE/name) for name in sorted(HARNESS_FILES)})
