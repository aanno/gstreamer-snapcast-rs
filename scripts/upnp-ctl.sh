#!/usr/bin/env bash
# Sends one UPnP AVTransport request to a renderer (gmrender), like a control point,
# and waits at most TIMEOUT seconds (default 5) for the answer. No answer in time
# means the renderer hangs (or is gone): exit code 2.
#
# Usage: scripts/upnp-ctl.sh HOST:PORT ACTION [ARG]
#   HOST:PORT  the renderer's address, e.g. 192.168.1.2:49500. gmrender logs it at
#              startup ("Registered IPv4 192.168.1.2:49500").
#   ACTION     uri URL    SetAVTransportURI (URL: an item's http:// URL, e.g. from dms)
#              next URL   SetNextAVTransportURI: the item after this one (gapless)
#              play       Play
#              pause      Pause
#              stop       Stop
#              seek TIME  Seek to TIME (H:MM:SS, e.g. 0:03:25)
#              state      GetTransportInfo: prints the transport state (PLAYING, ...)
#              pos        GetPositionInfo: prints position / duration
#
# Example (host test 27):
#   ROOM1=$(grep -o 'Registered IPv4 [0-9.:]*' target/dlna-logs/room1.log | tail -1 | cut -d' ' -f3)
#   scripts/upnp-ctl.sh "$ROOM1" pause && scripts/upnp-ctl.sh "$ROOM1" state
set -euo pipefail

usage() { sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
[ $# -ge 2 ] || usage
addr=$1 action=$2 arg=${3:-}
timeout=${TIMEOUT:-5}

xml_escape() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }

case $action in
  uri)   [ -n "$arg" ] || usage
         name=SetAVTransportURI
         args="<CurrentURI>$(printf '%s' "$arg" | xml_escape)</CurrentURI><CurrentURIMetaData></CurrentURIMetaData>" ;;
  next)  [ -n "$arg" ] || usage
         name=SetNextAVTransportURI
         args="<NextURI>$(printf '%s' "$arg" | xml_escape)</NextURI><NextURIMetaData></NextURIMetaData>" ;;
  play)  name=Play;  args="<Speed>1</Speed>" ;;
  pause) name=Pause; args="" ;;
  stop)  name=Stop;  args="" ;;
  seek)  [ -n "$arg" ] || usage
         name=Seek;  args="<Unit>REL_TIME</Unit><Target>$arg</Target>" ;;
  state) name=GetTransportInfo; args="" ;;
  pos)   name=GetPositionInfo;  args="" ;;
  *)     usage ;;
esac

service=urn:schemas-upnp-org:service:AVTransport:1
body="<?xml version=\"1.0\"?>
<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">
<s:Body><u:$name xmlns:u=\"$service\"><InstanceID>0</InstanceID>$args</u:$name></s:Body>
</s:Envelope>"

start=$(date +%s%3N)
set +e
answer=$(curl -sS --max-time "$timeout" \
  -H 'Content-Type: text/xml; charset="utf-8"' \
  -H "SOAPACTION: \"$service#$name\"" \
  --data-binary "$body" "http://$addr/upnp/control/rendertransport1" 2>&1)
rc=$?
set -e
took="$(( $(date +%s%3N) - start )) ms"

if [ $rc -eq 28 ]; then
  echo "$(date +%T) $name: NO ANSWER within ${timeout} s: the renderer hangs" >&2
  exit 2
elif [ $rc -ne 0 ]; then
  echo "$(date +%T) $name: failed: $answer" >&2
  exit 1
fi

tag() { printf '%s' "$answer" | sed -n "s:.*<$1>\([^<]*\)</$1>.*:\1:p"; }
if printf '%s' "$answer" | grep -q '<s:Fault\|<SOAP-ENV:Fault\|Fault>'; then
  echo "$(date +%T) $name: error $(tag errorCode) $(tag errorDescription)" >&2
  exit 1
fi
case $action in
  state) echo "$(date +%T) $name: $(tag CurrentTransportState) ($took)" ;;
  pos)   echo "$(date +%T) $name: $(tag RelTime) / $(tag TrackDuration) ($took)" ;;
  *)     echo "$(date +%T) $name: OK ($took)" ;;
esac
