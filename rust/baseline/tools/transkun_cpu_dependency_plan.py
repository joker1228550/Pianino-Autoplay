"""Metadata-only dependency plan. Never downloads wheels or installs code.

Run on the intended Linux x86_64 CPython 3.12 host. Output uses official
PyPI JSON and PyTorch CPU index/HEAD/.metadata. Fail on unresolved constraints,
absent compatible wheels or missing CPU provenance; no sdist fallback.
"""
import email
import hashlib
import html.parser
import importlib.metadata
import json
import platform
import re
from collections import defaultdict
from urllib.parse import unquote, urljoin, urlsplit, urldefrag
from urllib.request import Request, urlopen

from packaging.markers import default_environment
from packaging.requirements import Requirement
from packaging.tags import sys_tags
from packaging.utils import canonicalize_name, parse_wheel_filename
from packaging.version import Version

CPU = "https://download.pytorch.org/whl/cpu/"
PIN = {"torch":"2.6.0+cpu","torchaudio":"2.6.0+cpu","transkun":"2.0.1",
       "pretty-midi":"0.2.11.post0","moduleconf":"0.1.4","sox":"1.4.1",
       "numpy":"2.3.5","scipy":"1.17.0","mido":"1.3.3","sympy":"1.13.1"}
ALLOWED = {"pypi.org","files.pythonhosted.org","download.pytorch.org","download-r2.pytorch.org"}
LIMIT = 24*1024*1024
BUDGET = 1_000_000_000

def require(ok,msg):
    if not ok:
        raise RuntimeError(msg)

def open_checked(url,method="GET"):
    require(urlsplit(url).scheme=="https" and urlsplit(url).hostname in ALLOWED,
            "Nonapproved metadata origin")
    r=urlopen(Request(url,method=method,headers={"User-Agent":"Pianino-T18-metadata-only"}),timeout=30)
    require(urlsplit(r.geturl()).scheme=="https" and urlsplit(r.geturl()).hostname in ALLOWED,
            "Unexpected metadata redirect")
    return r

def get(url,limit=LIMIT):
    require(not urlsplit(url).path.endswith((".whl",".tar.gz",".zip")),"Refuse artifact GET")
    with open_checked(url) as r:
        raw=r.read(limit+1)
    require(len(raw)<=limit,"Metadata exceeds limit")
    return raw

class Links(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.items=[]
    def handle_starttag(self,tag,attrs):
        if tag=="a":
            self.items.append(dict(attrs))

TAGS={tag:i for i,tag in enumerate(sys_tags())}
def rank(filename):
    try:
        _,_,_,tags=parse_wheel_filename(filename)
    except ValueError:
        return None
    matching=[TAGS[t] for t in tags if t in TAGS]
    return min(matching) if matching else None

def cpu(name):
    index=CPU+name+"/"
    parser=Links()
    parser.feed(get(index).decode())
    choices=[]
    for item in parser.items:
        href=item.get("href","")
        url,fragment=urldefrag(urljoin(index,href))
        filename=unquote(urlsplit(url).path.rsplit("/",1)[-1])
        if not filename.endswith(".whl") or rank(filename) is None:
            continue
        _,version,_,_=parse_wheel_filename(filename)
        if str(version)==PIN[name] and "cpu" in str(version):
            choices.append((rank(filename),filename,url,fragment,item))
    require(choices,"No matching CPU wheel")
    _,filename,url,fragment,item=min(choices,key=lambda x:x[0])
    require(re.fullmatch(r"sha256=[0-9a-f]{64}",fragment),"CPU index lacks exact SHA256")
    # HEAD reads only response headers; no package body.
    with open_checked(url,"HEAD") as r:
        length=r.headers.get("Content-Length")
    require(length and length.isdigit() and 0<int(length)<BUDGET,"CPU wheel size missing or exceeds budget")
    meta_hash=item.get("data-core-metadata") or item.get("data-dist-info-metadata")
    require(meta_hash and re.fullmatch(r"sha256=[0-9a-f]{64}",meta_hash),
            "CPU index lacks pinned dependency metadata; inspect source manually without wheel GET")
    metadata=get(url+".metadata",1024*1024)
    require(hashlib.sha256(metadata).hexdigest()==meta_hash.split("=")[1],"CPU wheel metadata hash mismatch")
    msg=email.message_from_bytes(metadata)
    require(canonicalize_name(msg["Name"])==name and msg["Version"]==PIN[name],"Wrong metadata identity")
    return dict(name=name,version=PIN[name],filename=filename,url=url,sha256=fragment.split("=")[1],
                bytes=int(length),requires=msg.get_all("Requires-Dist",[]))

def pypi(name,requirements):
    if name in PIN:
        versions=[PIN[name]]
    else:
        index=json.loads(get("https://pypi.org/pypi/"+name+"/json"))
        versions=sorted((v for v,files in index["releases"].items() if
                         not Version(v).is_prerelease and not Version(v).is_devrelease
                         and all(Version(v) in r.specifier for r in requirements)
                         and any(not f["yanked"] and rank(f["filename"]) is not None for f in files)),
                        key=Version,reverse=True)
    for version in versions[:12]:
        if not all(Version(version) in r.specifier for r in requirements):
            continue
        data=json.loads(get("https://pypi.org/pypi/"+name+"/"+version+"/json"))
        files=[f for f in data["urls"] if f["packagetype"]=="bdist_wheel" and not f["yanked"]
               and rank(f["filename"]) is not None]
        if not files:
            continue
        f=min(files,key=lambda x:rank(x["filename"]))
        require(f["url"].startswith("https://files.pythonhosted.org/"),"Unexpected wheel origin")
        return dict(name=name,version=version,filename=f["filename"],url=f["url"],
                    sha256=f["digests"]["sha256"],bytes=f["size"],requires=data["info"].get("requires_dist") or [])
    raise RuntimeError("No matching wheel: "+name+" "+str(requirements))

def main():
    require(platform.system()=="Linux" and platform.machine()=="x86_64"
            and platform.python_version_tuple()[:2]==("3","12"),"Wrong planning target")
    chosen={}
    requirements=defaultdict(list)
    for name,version in PIN.items():
        requirements[name].append(Requirement(name+"=="+version))
    # Fixed top-level pins, exact transitive versions from official metadata.
    # No backtracking or install on conflict; report and review a new fixed plan.
    while True:
        pending=[name for name in sorted(requirements) if name not in chosen]
        if not pending:
            break
        name=pending[0]
        row=cpu(name) if name in ("torch","torchaudio") else pypi(name,requirements[name])
        chosen[name]=row
        for raw in row["requires"]:
            dep=Requirement(raw)
            env=default_environment()
            env["extra"]=""
            if dep.marker is not None and not dep.marker.evaluate(env):
                continue
            require(dep.url is None,"Unexpected direct dependency")
            target=canonicalize_name(dep.name)
            require(not target.startswith("nvidia-") and target!="triton","Unexpected GPU stack")
            require(not dep.extras,"Dependency extras need explicit review: "+str(dep))
            requirements[target].append(dep)
        for target,value in chosen.items():
            require(all(Version(value["version"]) in req.specifier for req in requirements[target]),
                    "Conflicting resolution: "+target+" "+str(requirements[target]))
    total=sum(p["bytes"] for p in chosen.values())
    require(total<=BUDGET,"Download budget exceeded")
    require(chosen["transkun"]["sha256"]=="7d7f5bf88b0d21f7da0415b089cff3bcbcbdda04e1a3c9719964947942c859fe",
            "Transkun wheel changed")
    print(json.dumps({"schema":"pianino-transkun-cpu-wheel-plan-v1","download_bytes":total,
        "target":platform.platform(),"python":platform.python_version(),
        "packages":list(chosen.values()),"installation_performed":False,
        "warning":"Metadata-only; exact package compatibility and expanded disk size unverified."},indent=2))

if __name__=="__main__":
    main()
