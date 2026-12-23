#!/bin/sh
# Two copies of GeoClue's own demo client, two places at once. / Две копии демо-клиента GeoClue, два места одновременно.
#   sh tests/geoclue.sh target/debug/geoshift
set -eu
app=$1 demo=/usr/libexec/geoclue-2.0/demos/where-am-i url=http://127.0.0.1:47800 out=$(mktemp -d)
export XDG_DATA_HOME="$out/data"
"$app" ui --no-open > /dev/null & panel=$!
trap 'kill $panel 2>/dev/null || true' EXIT
sleep 2
post() { curl -sf --noproxy '*' -H "Origin: $url" -H 'Content-Type: application/json' -d "$2" "$url$1"; }
field() { python3 -c "import json,sys; s=json.load(sys.stdin); print($1)"; }
post /api/start '{"place":{"lat":10,"lon":10,"lang":"en"}}' > /dev/null
post /api/places '{"name":"Berlin","request":{"place":{"lat":52.5,"lon":13.4,"lang":"de"}}}' > /dev/null
post /api/places '{"name":"Tokyo","request":{"place":{"lat":35.65,"lon":139.7,"lang":"ja"}}}' > "$out/state"
for name in Berlin Tokyo; do
  printf '#!/bin/sh\ndate +%%Z > %s.tz\nexec stdbuf -oL %s -t 30 > %s\n' "$out/$name" "$demo" "$out/$name" > "$out/$name.sh"
  chmod +x "$out/$name.sh"
  place=$(field "[i for i,p in s['places'].items() if p['name']=='$name'][0]" < "$out/state")
  id=$(post /api/capsules "{\"name\":\"$name\",\"kind\":\"program\",\"target\":\"$out/$name.sh\",\"place\":\"$place\"}" | field "s['capsules'][-1]['id']")
  post /api/capsules/start "{\"id\":\"$id\"}" > /dev/null
done
sleep 5
curl -sf --noproxy '*' $url/api/state | field "'\n'.join(c['name']+': '+c['status'] for c in s['capsules'])"
post /api/capsules/place "{\"id\":\"$id\",\"place\":\"main\"}" > /dev/null   # Tokyo's program moves while it runs / место меняется на ходу
sleep 4
cat "$out/Berlin" "$out/Tokyo" "$out/Berlin.tz" "$out/Tokyo.tz"
grep -q '52[.,][45]' "$out/Berlin" && grep -q '13[.,][34]' "$out/Berlin"
! grep -q '35[.,]6' "$out/Berlin"
grep -q '35[.,]6' "$out/Tokyo" && grep -qE '(10[.,]0|9[.,]99)' "$out/Tokyo"
grep -q CET "$out/Berlin.tz" && grep -q JST "$out/Tokyo.tz"
post /api/quit '{}' > /dev/null; sleep 5
! pgrep -f "$demo" > /dev/null   # programs close with Geoshift / программы закрываются вместе с Geoshift
! ls /tmp/dbus-* 2> /dev/null
echo "two places at once: ok"
