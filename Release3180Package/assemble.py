"""Assemble the exact validated Neon candidate without changing the stable channel."""
import argparse, base64, hashlib, json, os, sys, zipfile
from pathlib import Path
import xml.etree.ElementTree as ET

ROOT=Path(__file__).resolve().parents[1]
UPGRADE=ROOT/"Release3180Upgrade"
sys.path.insert(0,str(UPGRADE))
from upgrade_contract3180 import BASELINE, APP, VERSION, baseline_files, inspect_update, sha, validate_inputs, verify_feed_shape, require
from download_public3180 import download

def h(data): return hashlib.sha256(data).hexdigest()
def gitblob(data): return hashlib.sha1(("blob "+str(len(data))+"\0").encode()+data).hexdigest()
def read_pinned(path,expected):
    data=path.read_bytes()
    require(gitblob(data)==expected,"Document bytes differ")
    return data
def verify_signature(channel, feed):
    document=json.loads(channel.decode("utf-8-sig"))
    key=ET.fromstring(document["PublicKeyXml"])
    n=int.from_bytes(base64.b64decode(key.findtext("Modulus"),validate=True),"big")
    e=int.from_bytes(base64.b64decode(key.findtext("Exponent"),validate=True),"big")
    envelope=json.loads(feed.decode("utf-8-sig"))
    require(envelope["Algorithm"]=="RSA-SHA256","Wrong algorithm")
    payload=base64.b64decode(envelope["Payload"],validate=True)
    signature=base64.b64decode(envelope["Signature"],validate=True)
    k=(n.bit_length()+7)//8
    require(len(signature)==k,"Wrong signature length")
    digest_info=bytes.fromhex("3031300d060960864801650304020105000420")+hashlib.sha256(payload).digest()
    encoded=b"\x00\x01"+b"\xff"*(k-len(digest_info)-3)+b"\x00"+digest_info
    require(pow(int.from_bytes(signature,"big"),e,n).to_bytes(k,"big")==encoded,"Signature differs")

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--root",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    args.root.mkdir(parents=True,exist_ok=False)
    args.output.mkdir(parents=True,exist_ok=False)
    pins=validate_inputs(UPGRADE/"upgrade-inputs3180.json",UPGRADE)
    expected_app="b7b3616075a9a22ec8895550189c16eee05436acf550201eadeb596a8073e6ca"
    require(pins["application_sha256"]==expected_app,"Unexpected release application")
    paths={}
    for role,pin in {"baseline":BASELINE,"feed":pins["feed"],"package":pins["package"]}.items():
        target=args.root/(role+(".json" if role=="feed" else ".zip"))
        download(pin["url"],pin["sha256"],pin["bytes"],target,args.root/(role+"-receipt.json"),"json" if role=="feed" else "zip",200000 if role=="feed" else 64*1024*1024)
        paths[role]=target
    verify_feed_shape(paths["feed"],pins)
    manifest=inspect_update(paths["package"],VERSION,expected_app)
    previous=baseline_files(paths["baseline"])
    verify_signature(previous["update-channel.json"],paths["feed"].read_bytes())
    files={}
    with zipfile.ZipFile(paths["package"]) as archive:
        for name,digest in manifest.items():
            data=archive.read("App/"+name)
            require(h(data)==digest,"Runtime file mismatch")
            files["App/"+name]=data
    for name,data in previous.items():
        if name.startswith("playlist/") or name=="portable.mode":
            files["App/"+name]=data
    require(sum(n.startswith("App/playlist/") for n in files)==128,"Playlist differs")
    root="Pianino_Studio_3.17.10/"
    with zipfile.ZipFile(paths["baseline"]) as archive:
        for name in archive.namelist():
            if name.startswith(root+"Licenses/") or name==root+"Start_Portable.cmd":
                require(not name.endswith("/"),"Unexpected directory entry")
                files[name[len(root):]]=archive.read(name)
    source=ROOT/"Release3180/Overlay/files"
    for name,blob in {"README_3.18.0_RU.md":"dc17c6a9fe60bfb4b033714d0500bf98e26f2215","CHANGELOG_3.18.0.md":"871bd78b0ed298893151110cdb7c89b2f8d5aaab"}.items():
        files[name]=read_pinned(source/name,blob)
    fonts=source/"Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180"
    for name,blob in {"Manrope-OFL.txt":"e271172a9ed0cddc895aabb6509f1c7d880b492d","Unbounded-OFL.txt":"b16da824f269a4a241bd6d271436943782613f0e","font-provenance.json":"d5a395478b2d2cb57fa90a487e3c251ddb309954"}.items():
        files["Licenses/Fonts3180/"+name]=read_pinned(fonts/name,blob)
    files["README_RU.txt"]=("Pianino Studio 3.18.0 Neon Edition\r\n"
        "Release candidate: not yet promoted to the stable update channel.\r\n"
        "Extract to a new writable directory and run Start_Portable.cmd.\r\n"
        "Read README_3.18.0_RU.md and CHANGELOG_3.18.0.md.\r\n"
        "The original application and signed update remain byte-identical.\r\n"
        "Physical multi-monitor/DPI and audible live-game tests are not claimed.\r\n").encode("utf-8-sig")
    info={"schema":"pianino-release-package3180-v1","version":VERSION,
          "edition":"Neon R2","status":"RELEASE_CANDIDATE_NOT_PROMOTED",
          "stable_feed_written":False,"application_sha256":expected_app,
          "update_sha256":pins["package"]["sha256"],"signed_feed_sha256":pins["feed"]["sha256"],
          "source_tree_sha256":pins["candidate_source_tree_sha256"],
          "signed_feed_verified":True,"playlist_count":128,
          "native_run_id":47976865936,"upgrade_run_id":47998433029,"supplemental_run_id":48002646721,
          "files_sha256":{name:h(data) for name,data in sorted(files.items())}}
    files["package-info.json"]=(json.dumps(info,ensure_ascii=False,indent=2)+"\n").encode()
    output=args.output/"Pianino_Studio_3.18.0_Neon_Full_RC.zip"
    prefix="Pianino_Studio_3.18.0_Neon/"
    with zipfile.ZipFile(output,"x",compression=zipfile.ZIP_DEFLATED,compresslevel=6) as archive:
        for name,data in sorted(files.items()):
            entry=zipfile.ZipInfo(prefix+name,(2026,12,8,0,0,0))
            entry.compress_type=zipfile.ZIP_DEFLATED
            entry.external_attr=0o100644<<16
            archive.writestr(entry,data)
    with zipfile.ZipFile(output) as archive:
        require(archive.testzip() is None and len(archive.namelist())==len(files),"ZIP validation failed")
        require(all(archive.read(prefix+name)==data for name,data in files.items()),"ZIP bytes differ")
    receipt={"schema":"pianino-release-package-receipt3180-v1","passed":True,
             "version":VERSION,"full_bytes":output.stat().st_size,"full_sha256":sha(output),
             "file_count":len(files),"application_sha256":expected_app,
             "signed_update_sha256":pins["package"]["sha256"],"playlist_count":128,
             "original_documents_verified":True,"stable_feed_written":False}
    (args.output/"package-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n",encoding="utf-8")
    print("PACKAGE_PREPARED_NOT_PUBLISHED")
if __name__=="__main__":
    main()
