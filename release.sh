#!/bin/bash
# Publishes out/RubyStore.ipa. usage: ./release.sh <version> "<what changed>"
# The update file names the download by its commit, never by "main": GitHub caches each address for minutes on its own,
# so a phone could otherwise get the new checksum with the old file.
set -e; cd "$(dirname "$0")"; V=$1; M=$2; [ -n "$V" ] && [ -n "$M" ]; B=https://raw.githubusercontent.com/benjaminsoble91-eng/rubystore; T=$'\n\nCo-Authored-By: Claude <noreply@anthropic.com>'
unzip -p out/RubyStore.ipa Payload/RubyStore.app/Info.plist | python3 -c "import plistlib,sys; v=plistlib.loads(sys.stdin.buffer.read())['CFBundleShortVersionString']; sys.exit(v!='$V' and f'the build is {v}')"
cp out/RubyStore.ipa RubyStore.ipa; git add -A; git commit -qm "RubyStore $V"$'\n\n'"$M$T"; git push -q origin main; C=$(git rev-parse HEAD); H=$(sha256sum RubyStore.ipa | cut -d' ' -f1)
[ "$(curl -sSf --retry 5 "$B/$C/RubyStore.ipa" | sha256sum | cut -d' ' -f1)" = "$H" ]
echo "{ \"version\": \"$V\", \"url\": \"$B/$C/RubyStore.ipa\", \"sha256\": \"$H\" }" > update.json; git add update.json; git commit -qm "Offer $V$T"; git push -q origin main; cat update.json
