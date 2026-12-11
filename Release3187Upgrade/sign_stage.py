#!/usr/bin/env python3
"""Owner-local signing of the exact 3.18.7 candidate.

No network, Drive API, publication, key generation, key transfer or stable-channel
modification. Run only in the existing protected release publisher environment.
"""
import argparse
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import re
import sys
import zipfile

VERSION="3.18.7.0"
UPDATE_SHA="acb1b46c45a3e36c56f8559e30b38d30c4552a739c7e1efc096995f40417f4e7"
UPDATE_BYTES=25058203
FULL_SHA="3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"
FULL_BYTES=28267933
APP="Tower Unite Instrument Autoplayer.exe"
APP_SHA="f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29"
UPDATER_SHA="add199f18ca8b37d940a10905c86d2af348b8a7ae482b1dc2f23757dc6bc2203"
OFFICIAL_CHANNEL_SHA="0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9"
NEON_CHANNEL_SHA="1f78e19811b3703bc75658e409e40c4056cda573229799fd94b34423b57dc41d"
PREVIOUS_FEED_SHA="ecce3d33a9944d7be33e6dc4dac20eb89bbbd022e1a157d4d6d9e8513b974bd4"
PREVIOUS_UPDATE_SHA="ee267cef2ea5e737add5daae5fabcef9127b200fcd749799e5ada724a7a7abea"
NEON_FEED_ID="17nH0L7jaLQwpOeMUFy121yC6oX8fObqR"
OFFICIAL_FEED_ID="10koSxg68qmzfcyArJFM3Q4iw6K9b8unb"
EXISTING_FILE_IDS={NEON_FEED_ID,OFFICIAL_FEED_ID,"188GwZU2NNwJ7HubU_L15AJTm33JHykQm",
    "1jR-jTCelUInvaJo9OUTS3duIxOvyGM68","1RX9zVbqa4fINDLrNKbgDuVB0X7o5LsJQ",
    "10UUomEYrltW6JBdLUeFb9wwRZOSsQkJI","1_J1-U740nQRAZ-cZjiU2DSMFUy8n0XVj"}
ROOT=Path(__file__).resolve().parents[1]

def require(ok, message):
    if not ok:
        raise ValueError(message)

def sha(data):
    return hashlib.sha256(data).hexdigest()

def read(data):
    return json.loads(data.decode("utf-8-sig"))

def exact(path, digest, length=None):
    require(path.is_file() and not path.is_symlink(),"Expected a regular exact input file")
    data=path.read_bytes()
    require(sha(data)==digest and (length is None or len(data)==length),"Pinned file bytes differ")
    return data

def write_new(path, value):
    with path.open("x", encoding="utf-8") as f:
        json.dump(value,f,ensure_ascii=False,indent=2,sort_keys=True)
        f.write("\n")

def verify_packages(update, full, receipt):
    update_data=exact(update,UPDATE_SHA,UPDATE_BYTES)
    full_data=exact(full,FULL_SHA,FULL_BYTES)
    report=read(exact(receipt,"8a222882edea2597f745f667e120cde2e8ef74ebe05ac143d748902036bca3ea"))
    require(report["schema"]=="pianino-package3187-unsigned-v1" and report["version"]==VERSION and
        report["passed"] is True and report["signed"] is False and report["published"] is False and
        report["publication_ready"] is False and report["update_sha256"]==UPDATE_SHA and
        report["full_sha256"]==FULL_SHA and report["native_run_id"]==48888743154 and
        report["native_artifact_id"]==16579116123,"Unsigned package acceptance receipt differs")
    with zipfile.ZipFile(io.BytesIO(update_data)) as z, zipfile.ZipFile(io.BytesIO(full_data)) as f:
        require(len(z.namelist())==25 and len(f.namelist())==197 and z.testzip() is None and f.testzip() is None,
                "Archive membership or CRC differs")
        manifest=read(z.read("update-manifest.json"))
        prefix="Pianino_Studio_3.18.7_Neon/"
        require(manifest["Version"]==VERSION and manifest["Product"]=="PianinoStudio" and
            manifest["EntryPoint"]==APP and manifest["SchemaVersion"]==1 and len(manifest["Files"])==24,
            "Update manifest differs")
        rows={row["Path"]:row for row in manifest["Files"]}
        require(len(rows)==24 and set(z.namelist())=={"update-manifest.json"}|{"App/"+n for n in rows},
                "Production membership differs")
        require(report["runtime_sha256"]=={n:r["Sha256"] for n,r in rows.items()},"Runtime receipt differs")
        for n,r in rows.items():
            b=z.read("App/"+n)
            require(len(b)==r["Length"] and sha(b)==r["Sha256"] and
                f.read(prefix+"App/"+n)==b,"Full/Update payload differs")
        require(rows[APP]["Sha256"]==APP_SHA and rows["Pianino.Updater.exe"]["Sha256"]==UPDATER_SHA and
            rows["update-channel.json"]["Sha256"]==OFFICIAL_CHANNEL_SHA,"Application or official trust anchor differs")
        info=read(f.read(prefix+"package-info.json"))
        require(set(f.namelist())=={prefix+"package-info.json"}|{prefix+n for n in info["files_sha256"]} and
            len(info["files_sha256"])==196 and sum(n.startswith(prefix+"App/playlist/") for n in f.namelist())==128,
            "Full archive membership differs")
        require(all(sha(f.read(prefix+n))==h for n,h in info["files_sha256"].items()),"Full member hashes differ")
        return f.read(prefix+"README_3.18.7_RU.md").decode("utf-8-sig")

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("update","full","receipt"):
        parser.add_argument("--"+name,type=Path,required=True)
    parser.add_argument("--verify-only",action="store_true")
    for name in ("channel","previous-feed","private-key","publisher-source","output"):
        parser.add_argument("--"+name,type=Path)
    parser.add_argument("--package-url")
    a=parser.parse_args()
    notes=verify_packages(a.update,a.full,a.receipt)
    if a.verify_only:
        require(all(getattr(a,n) is None for n in ("channel","previous_feed","private_key","publisher_source","output","package_url")),
            "Verify-only must not receive signing material")
        print("PASS_EXACT_UNSIGNED_FULL_AND_UPDATE")
        return
    require(all(getattr(a,n) is not None for n in ("channel","previous_feed","private_key","publisher_source","output","package_url")),
        "Signing requires existing local publisher, owner key, prior feed, channel, output and new package URL")
    package_id=re.fullmatch(r"https://drive\.google\.com/uc\?export=download&id=([A-Za-z0-9_-]{10,256})",a.package_url)
    require(package_id is not None and package_id.group(1) not in EXISTING_FILE_IDS,"Use a separate new staging Update ID")
    channel=read(exact(a.channel,NEON_CHANNEL_SHA))
    require(channel["FeedUrl"]=="https://drive.google.com/uc?export=download&id="+NEON_FEED_ID,
        "Expected the unchanged Neon v2 channel")
    previous=read(exact(a.previous_feed,PREVIOUS_FEED_SHA))
    publisher=a.publisher_source.resolve(strict=True)
    exact(publisher/"publish_signed_release.py","463cc3f0effff4bbaff9d819d96f656bc7415219a68b17dcece01346e14d6f13")
    exact(publisher/"publish_drive_release.py","57b15f549972c4d0bc4711bcb0ae8c31bea026ca1577538b3cc5d321adc653dc")
    require(a.private_key.is_file() and not a.private_key.is_symlink(),"Use the existing owner key, never create a new key")
    key_path=a.private_key.resolve(strict=True)
    output=a.output.resolve()
    require(not key_path.is_relative_to(ROOT) and not key_path.is_relative_to(publisher) and
        not output.is_relative_to(ROOT) and not output.is_relative_to(publisher) and not output.exists(),
        "Private key and fresh staging output must remain outside source directories")
    if os.name!="nt":
        require(key_path.stat().st_mode & 0o077==0,"Owner key permissions must be 0600 or stricter")
    sys.path.insert(0,str(publisher))
    from publish_signed_release import create_envelope,load_author_key,public_key_xml
    from cryptography.hazmat.primitives import hashes
    from cryptography.hazmat.primitives.asymmetric import padding
    key=load_author_key(key_path,output)
    require(key.key_size==3072 and public_key_xml(key)==channel["PublicKeyXml"],"Existing owner key does not match Neon v2")
    old_payload=base64.b64decode(previous["Payload"],validate=True)
    key.public_key().verify(base64.b64decode(previous["Signature"],validate=True),old_payload,padding.PKCS1v15(),hashes.SHA256())
    old=read(old_payload)
    require(old["Version"]=="3.18.6.0" and old["Product"]=="PianinoStudio" and old["Sha256"]==PREVIOUS_UPDATE_SHA,
        "Previous signed production feed differs")
    envelope,feed=create_envelope(a.update.resolve(strict=True),a.package_url,key,notes)
    require(set(envelope)=={"Algorithm","Payload","Signature","SchemaVersion"} and envelope["Algorithm"]=="RSA-SHA256" and
        envelope["SchemaVersion"]==1,"Unexpected signed envelope")
    payload=base64.b64decode(envelope["Payload"],validate=True)
    key.public_key().verify(base64.b64decode(envelope["Signature"],validate=True),payload,padding.PKCS1v15(),hashes.SHA256())
    require(read(payload)==feed and feed["SchemaVersion"]==1 and feed["Product"]=="PianinoStudio" and
        feed["Version"]==VERSION and feed["Length"]==UPDATE_BYTES and feed["Sha256"]==UPDATE_SHA and
        feed["PackageUrl"]==a.package_url and feed.get("GoogleDriveFileId") in (None,"") and
        feed.get("GoogleDriveResourceKey") in (None,""),"Signed descriptor does not bind the exact candidate")
    output.mkdir()
    dest=output/"staged-3187.json"
    write_new(dest,envelope)
    data=dest.read_bytes()
    require(len(data)<=200000,"Signed staged feed exceeds client limit")
    report={"schema":"pianino3187-local-signing-v1","version":VERSION,"feed_sha256":sha(data),"feed_bytes":len(data),
        "update_sha256":UPDATE_SHA,"full_sha256":FULL_SHA,"signature_verified":True,
        "previous_feed_sha256":PREVIOUS_FEED_SHA,"private_key_exported":False,"published":False,"publication_ready":False}
    write_new(output/"signing-receipt3187.json",report)
    print("PASS_LOCAL_SIGNED_STAGE_NOT_PUBLISHED",json.dumps(report,ensure_ascii=False))

if __name__=="__main__":
    main()
