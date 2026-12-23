#!/bin/sh
# Starts the panel and checks the main commands. / Запускает панель и проверяет основные команды.
set -eu
geoshift=$1
"$geoshift" --version
"$geoshift" gpx --lat 52.5 --lon 13.4 --lang de --seconds 5 --out "${TMPDIR:-/tmp}/track.gpx"
"$geoshift" ui --no-open &
pid=$!
u=http://127.0.0.1:47800
n=0
until curl -sf "$u/api/info"; do n=$((n + 1)); [ $n -lt 20 ]; sleep 1; done
curl -sf -H "Origin: $u" -d '{"place":{"lat":52.5,"lon":13.4,"lang":"de"}}' "$u/api/start" | grep -q Europe/Berlin
curl -sf "$u/firefox/geo" | grep -q '"lat":52.'
[ -n "${KEEP:-}" ] && exit 0
curl -sf -H "Origin: $u" -d '{}' "$u/api/quit"
wait $pid
echo " smoke ok"
