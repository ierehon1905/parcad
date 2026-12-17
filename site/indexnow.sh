#!/usr/bin/env bash
# Tell the engines that take IndexNow (Bing, and what reads Bing's index) that
# every page in the live sitemap may have changed. Run after a deploy:
#
#     ./indexnow.sh
#
# The key is public by design: the file under its own name at the site's root
# proves that whoever sends it also runs the site.
set -euo pipefail

KEY=5518558743456498e21223c1eff712d0
SITE=https://parcad.dev

[[ $(curl -sf "$SITE/$KEY.txt") == "$KEY" ]] || { echo "$SITE/$KEY.txt does not answer with the key: deploy the site first" >&2; exit 1; }

curl -sf "$SITE/sitemap.xml" | python3 -c '
import json, re, sys
key, site = sys.argv[1:]
urls = re.findall(r"<loc>(.*?)</loc>", sys.stdin.read())
print(json.dumps({"host": site.split("//")[1], "key": key, "urlList": urls}))
' "$KEY" "$SITE" |
  curl -sS -o /dev/null -w 'IndexNow answered %{http_code} (200 and 202 are yes)\n' \
    -H 'Content-Type: application/json; charset=utf-8' --data @- https://api.indexnow.org/indexnow
