# Script recipes

The `script` module shows what a command prints. Each recipe here goes into `~/.config/mantel.toml`. Add its name to
`enabled` as well, and set `x`, `y`, `size` and `anchor` to taste:

```toml
[modules]
enabled = ["clock", "script.temperature"]
```

`mantel config export` hides commands, and a key in one stays private as long as the command doesn't print it. If a command
fails, the last line of its errors is on the screen and in the log. [Settings](settings.md#script) has the module's others.

Text between `'''` can hold quotes and more than one line. If a command gets long, put it in a file such as
`~/bin/trains.sh` and use `command = "sh ~/bin/trains.sh"`.

Everything here only needs what Raspberry Pi OS comes with.

## The Pi

How warm it is. A Pi 4 slows down at 80 °C.

```toml
[script.temperature]
x = "2%"
y = "98%"
size = "2.4%"
anchor = "bottom-left"
command = '''awk '{ printf "%.0f °C\n", $1 / 1000 }' /sys/class/thermal/thermal_zone0/temp'''
```

`vcgencmd measure_temp` says the same as `temp=48.3'C`.

How much room is left on the card:

```toml
[script.disk]
x = "2%"
y = "94%"
size = "2.4%"
anchor = "bottom-left"
command = '''df -h --output=avail / | awk 'END { print $1 " free" }' '''
every = "10m"
```

## The network

Whether a website answers:

```toml
[script.website]
x = "98%"
y = "98%"
size = "2.4%"
anchor = "bottom-right"
command = '''curl -fsSL --max-time 8 -o /dev/null https://example.com 2>/dev/null && echo "Website up" || echo "Website down"'''
every = "5m"
```

The public IP address, from [ipify](https://www.ipify.org). It needs no key.

```toml
[script.address]
x = "98%"
y = "94%"
size = "2.4%"
anchor = "bottom-right"
command = "curl -fsS https://api.ipify.org"
every = "1h"
```

What Pi-hole blocked today, with version 6 or later. Its [API](https://docs.pi-hole.net/api/) needs a password. Make an
app password in Pi-hole's settings, under Web interface / API.

```toml
[script.pi-hole]
x = "50%"
y = "98%"
size = "2.4%"
anchor = "bottom"
command = '''
api=http://pi.hole/api
field() { python3 -c "import json, sys; print(json.load(sys.stdin)$1)"; }
sid=$(curl -fsS -d '{"password": "YOUR-APP-PASSWORD"}' $api/auth | field '["session"]["sid"]')
stats=$(curl -fsS -H "X-FTL-SID: $sid" $api/stats/summary)
curl -fsS -X DELETE -H "X-FTL-SID: $sid" $api/auth
echo "$stats" | python3 -c '
import json, sys
queries = json.load(sys.stdin)["queries"]
print("{blocked:,} ads blocked ({percent_blocked:.0f}%)".format(**queries))'
'''
every = "10m"
```

## Money

The price of a coin, from [Coinbase](https://docs.cdp.coinbase.com/coinbase-app/track-apis/prices). It needs no key.

```toml
[script.bitcoin]
x = "2%"
y = "2%"
size = "2.4%"
anchor = "top-left"
command = '''
curl -fsS https://api.coinbase.com/v2/prices/BTC-USD/spot | python3 -c '
import json, sys
price = json.load(sys.stdin)["data"]["amount"]
print(f"Bitcoin ${float(price):,.0f}")'
'''
every = "5m"
```

The price of a stock and how it changed today, from [Finnhub](https://finnhub.io/docs/api/quote). It needs a key, which
is free for personal use.

```toml
[script.stock]
x = "2%"
y = "6%"
size = "2.4%"
anchor = "top-left"
command = '''
curl -fsS "https://finnhub.io/api/v1/quote?symbol=AAPL&token=YOUR-KEY" | python3 -c '
import json, sys
quote = json.load(sys.stdin)
print("AAPL ${c:,.2f} ({dp:+.1f}%)".format(**quote))'
'''
every = "5m"
```

## Trains and buses

Most cities have an API of their own. These two show the next three, and `lines` has to say so.

Switzerland, from [transport.opendata.ch](https://transport.opendata.ch/docs.html). It needs no key.

```toml
[script.trains]
x = "98%"
y = "2%"
size = "2.4%"
anchor = "top-right"
lines = 3
command = '''
curl -fsS "https://transport.opendata.ch/v1/stationboard?station=Aarau&limit=3" | python3 -c '
import json, sys
for train in json.load(sys.stdin)["stationboard"]:
    print(train["stop"]["departure"][11:16], train["category"] + (train["number"] or ""), train["to"])'
'''
every = "2m"
```

Boston, from the [MBTA](https://www.mbta.com/developers/v3-api). It needs no key for up to 20 requests a minute.

```toml
[script.subway]
x = "98%"
y = "14%"
size = "2.4%"
anchor = "top-right"
lines = 3
command = '''
api="https://api-v3.mbta.com/predictions?filter[stop]=place-sstat&filter[route]=Red&filter[direction_id]=0"
curl -fsSg "$api&sort=departure_time" | python3 -c '
import json, sys
from datetime import datetime, timezone
now = datetime.now(timezone.utc)
times = [train["attributes"]["departure_time"] for train in json.load(sys.stdin)["data"]]
minutes = [(datetime.fromisoformat(time) - now).total_seconds() // 60 for time in times if time]
for left in [left for left in minutes if left >= 0][:3]:
    print(f"Red Line in {left:.0f} min")'
'''
every = "1m"
```
