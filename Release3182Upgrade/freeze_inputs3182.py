"""Create immutable public acceptance inputs from an already signed feed.
This helper uses only the public key in the exact staged update ZIP, never a private key.
"""
import argparse,zipfile
from pathlib import Path
from upgrade_contract3182 import require,inspect_update,write_new,validate_inputs,VERSION
from release_pins3182 import HERE,PACKAGE,APP_SHA,make_inputs

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--package",type=Path,required=True)
    parser.add_argument("--signed-feed",type=Path,required=True)
    parser.add_argument("--feed-url",required=True)
    args=parser.parse_args()
    from upgrade_contract3182 import sha
    require(sha(args.package)==PACKAGE["sha256"] and args.package.stat().st_size==PACKAGE["bytes"],"Package identity differs")
    inspect_update(args.package,VERSION,APP_SHA)
    with zipfile.ZipFile(args.package) as z:
        channel=z.read("App/update-channel.json")
    pins=make_inputs(args.signed_feed,args.feed_url,channel)
    output=HERE/"upgrade-inputs3182.json"
    write_new(output,pins)
    require(validate_inputs(output,HERE)==pins,"Input closure differs")
    print("SIGNED_PUBLIC_INPUTS_FROZEN_NOT_PUBLISHED")
if __name__=="__main__":
    main()
