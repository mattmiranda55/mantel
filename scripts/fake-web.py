#!/usr/bin/env python3
"""Answers for every service that mantel reads, with made-up data, for pictures and tests.

    scripts/fake-web.py 8099 &
    MANTEL_WEB=http://127.0.0.1:8099 cargo run -- run --windowed --config FILE

Only a debug build reads MANTEL_WEB. It then asks this server for every link, at a path that starts
with the link's host. GET /mode/errors, /mode/broken or /mode/ok changes what it answers.
"""

import colorsys
import json
import math
import struct
import sys
import zlib
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit
from zoneinfo import ZoneInfo

HOUR = 3600
mode = "ok"


def zone(query):
    """Paris for a place in the east, or else New York."""
    east = float(query.get("longitude", ["-77"])[0]) > 0
    return ZoneInfo("Europe/Paris" if east else "America/New_York")


def iso(at):
    return at.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%MZ")


def temperature(at):
    """In Fahrenheit: coldest at 5 in the morning, warmest at 5 in the afternoon."""
    day = at.timetuple().tm_yday
    return 40 + 9 * math.sin(day * 2.1) - 8 * math.cos((at.hour - 5) * math.pi / 12)


# One for each day: Open-Meteo's code, weather.gov's icon and words, and the chance of rain.
SKIES = [
    (2, "sct", "Partly Sunny", 5),
    (61, "rain,60", "Chance Light Rain", 60),
    (3, "bkn", "Mostly Cloudy", 20),
    (73, "snow,80", "Snow Likely", 80),
    (0, "skc", "Sunny", 0),
    (95, "tsra,40", "Chance Showers And Thunderstorms", 40),
    (45, "fog", "Patchy Fog", None),
]


def sky(at, today):
    return SKIES[(at.date() - today).days % len(SKIES)]


def open_meteo(query):
    place = zone(query)
    metric = query.get("temperature_unit", [""])[0] == "celsius"
    now = datetime.now(place)
    start = now.replace(hour=0, minute=0, second=0, microsecond=0)

    def moment(at):
        t = temperature(at)
        convert = (lambda f: (f - 32) / 1.8) if metric else (lambda f: f)
        code, _, _, rain = sky(at, now.date())
        return {
            "time": int(at.timestamp()),
            "temperature_2m": round(convert(t), 1),
            "apparent_temperature": round(convert(t - 5), 1),
            "weather_code": code,
            "is_day": int(7 <= at.hour < 17),
            "precipitation_probability": max(0, (rain or 0) - abs(at.hour - 14) * 5),
        }

    details = {
        "interval": 900,
        "wind_speed_10m": 19.4 if metric else 12.1,
        "wind_direction_10m": 230,
        "relative_humidity_2m": 60,
        "uv_index": 3.35,
    }
    count = int(query.get("forecast_days", ["7"])[0]) * 24
    hours = [
        moment(datetime.fromtimestamp(start.timestamp() + i * HOUR, place))
        for i in range(count)
    ]
    return {
        "timezone": str(place),
        "current": moment(now) | details,
        "hourly": {key: [hour[key] for hour in hours] for key in hours[0]},
    }


def air_quality(query):
    values = {"us_aqi": 53, "european_aqi": 34}
    asked = {name: values[name] for name in query["current"][0].split(",")}
    now = int(datetime.now().timestamp()) // HOUR * HOUR
    return {"timezone": "GMT", "current": {"time": now, "interval": HOUR} | asked}


def weather_gov(path, query):
    if path.startswith("/points/"):
        link = "https://api.weather.gov/gridpoints/XXX/1,1/forecast"
        return {
            "properties": {
                "forecast": link,
                "forecastHourly": link + "/hourly",
                "timeZone": "America/New_York",
            }
        }
    place = ZoneInfo("America/New_York")
    now = datetime.now(place)
    if path.startswith("/alerts"):
        return {"features": [alert(*each) for each in alerts(now)]}
    start = now.replace(minute=0, second=0, microsecond=0)
    if path.endswith("/hourly"):
        spans = [
            (start + timedelta(hours=i), start + timedelta(hours=i + 1))
            for i in range(156)
        ]
    else:
        turn = start.replace(hour=18 if 6 <= now.hour < 18 else 6)
        if turn <= now:
            turn += timedelta(days=1)
        spans = [(start, turn)]
        for i in range(13):
            spans.append(
                (turn + timedelta(hours=12 * i), turn + timedelta(hours=12 * (i + 1)))
            )
    metric = query.get("units", ["us"])[0] == "si"

    def period(span):
        start, end = span
        day = 6 <= start.hour < 18
        high = temperature(start.replace(hour=17)) if day else temperature(end)
        t = temperature(start) if path.endswith("/hourly") else high
        _, icon, words, rain = sky(start, now.date())
        side = "day" if day else "night"
        return {
            "startTime": start.isoformat(),
            "endTime": end.isoformat(),
            "isDaytime": day,
            "temperature": round((t - 32) / 1.8 if metric else t),
            "temperatureUnit": "C" if metric else "F",
            "relativeHumidity": {"value": 60},
            "probabilityOfPrecipitation": {"value": rain},
            "windSpeed": "10 to 20 km/h" if metric else "5 to 10 mph",
            "windDirection": "NNW",
            "icon": f"https://api.weather.gov/icons/land/{side}/{icon}?size=medium",
            "shortForecast": words,
        }

    return {"properties": {"periods": [period(span) for span in spans]}}


def alerts(now):
    return [
        ("Wind Advisory", "Moderate", now, None, now + timedelta(hours=7)),
        (
            "Winter Storm Warning",
            "Severe",
            now + timedelta(hours=3),
            now + timedelta(hours=30),
            now + timedelta(hours=12),
        ),
        ("Special Weather Statement", "Minor", now, None, now + timedelta(hours=2)),
    ]


def alert(event, severity, onset, ends, expires):
    return {
        "properties": {
            "event": event,
            "severity": severity,
            "status": "Actual",
            "onset": onset.isoformat(),
            "ends": ends and ends.isoformat(),
            "expires": expires.isoformat(),
        }
    }


TEAMS = ["Owls", "Foxes", "Herons", "Badgers", "Otters", "Ravens Hill", "Lynxes", "Moles"]


def png(wide, high, lines):
    """A PNG of lines of red, green, blue and alpha."""

    def chunk(kind, data):
        check = struct.pack(">I", zlib.crc32(kind + data))
        return struct.pack(">I", len(data)) + kind + data + check

    head = struct.pack(">IIBBBBB", wide, high, 8, 6, 0, 0, 0)
    data = zlib.compress(b"".join(b"\0" + line for line in lines))
    parts = chunk(b"IHDR", head) + chunk(b"IDAT", data) + chunk(b"IEND", b"")
    return b"\x89PNG\r\n\x1a\n" + parts


RAIN = [(0.35, "4a62a8"), (0.5, "50b4a0"), (0.68, "14be28"), (0.86, "0a7814"), (0.97, "ffd200")]


def radar(query):
    """A band of rain that moves to the east, for the radar of weather.gov."""
    if query["request"][0] == "GetCapabilities":
        now = datetime.now(timezone.utc).replace(second=0, microsecond=0)
        times = [now - timedelta(minutes=2 * i) for i in range(60, 0, -1)]
        times = ",".join(f"{time:%Y-%m-%dT%H:%M:%S}.000Z" for time in times)
        return f'<Dimension name="time" default="">{times}</Dimension>'
    wide, high = int(query["width"][0]), int(query["height"][0])
    time = datetime.fromisoformat(query["time"][0])
    moved = (time.timestamp() / 60) % 60 / 300
    lines = []
    for y in range(high):
        line = b""
        for x in range(wide):
            left, top = x / wide - moved, y / high
            wave = math.sin(9 * left + 5 * top) + math.sin(17 * top - 6 * left) / 2
            wave += math.sin(31 * left + 3) * math.sin(27 * top) / 2
            rain = 1.1 - 3 * abs(left + top / 2 - 0.55) + wave / 8
            color = next((c for least, c in reversed(RAIN) if rain >= least), None)
            line += bytes.fromhex(color) + b"\xff" if color else bytes(4)
        lines.append(line)
    return png(wide, high, lines)


def logo(index):
    """A colored disc with a hole, as a PNG."""
    size = 128
    color = colorsys.hls_to_rgb(index / len(TEAMS), 0.6, 0.6)
    color = bytes(int(part * 255) for part in color)
    lines = []
    for y in range(size):
        line = b""
        for x in range(size):
            far = math.hypot(x - size / 2 + 0.5, y - size / 2 + 0.5)
            shown = size * (0.12 + index * 0.03) < far < size / 2
            line += color + (b"\xff" if shown else b"\0")
        lines.append(line)
    return png(size, size, lines)


def games(path):
    """Each team has one game: one that is on, one that is over, and one to come."""
    now = datetime.now(timezone.utc).replace(second=0, microsecond=0)
    leagues = [
        ("football/", timedelta(hours=-3), "post", "Final", (24, 17)),
        ("basketball/", timedelta(hours=-1), "in", "4:12 - 3rd", (71, 68)),
        ("", timedelta(hours=26), "pre", "", (0, 0)),
    ]
    index = next(i for i, league in enumerate(leagues) if league[0] in path)
    _, since, state, detail, scores = leagues[index]
    sides = []
    for side in (0, 1):
        sides.append(
            {
                "id": str(index * 2 + side),
                "homeAway": ["away", "home"][side],
                "score": str(scores[side]),
                "winner": state == "post" and scores[side] == max(scores),
                "team": {
                    "displayName": TEAMS[index * 2 + side],
                    "logos": [{"href": f"https://logos.test/{index * 2 + side}.png"}],
                },
            }
        )
    status = {"state": state, "completed": state == "post", "shortDetail": detail}
    event = {
        "id": str(index),
        "date": iso(now + since),
        "timeValid": True,
        "competitions": [{"status": {"type": status}, "competitors": sides}],
    }
    return {"events": [event]}


HEADLINES = [
    "City library lends out garden tools, and the waiting list is already long",
    "Night train to the coast returns after eleven years",
    "Volunteers count 312 species in a single park",
    "A small bakery wins the bread prize for the third time",
    "New bridge opens to cyclists first, and to everybody else in the spring",
]


ABOUT = (
    "It took three years and a good deal of patience. &lt;b&gt;Neighbors&lt;/b&gt; say that they are "
    "pleased with how it went, and that they would do all of it again if anyone asked them to."
)


def feed():
    now = datetime.now(timezone.utc)
    items = "".join(
        f"<item><title>{title}</title><description>&lt;p&gt;{ABOUT}&lt;/p&gt;</description><pubDate>"
        f"{(now - timedelta(minutes=17 * i + 4)).strftime('%a, %d %b %Y %H:%M:%S +0000')}"
        "</pubDate></item>"
        for i, title in enumerate(HEADLINES)
    )
    return f"<rss version='2.0'><channel><title>The Daily Example</title>{items}</channel></rss>"


# Days from today, hours, length in hours, and what it is. Without an hour it lasts all day.
EVENTS = [
    (0, 17, 1, "Piano lesson"),
    (0, 19, 2, "Dinner with the neighbors"),
    (1, None, 1, "Recycling"),
    (1, 9, 1, "Dentist"),
    (2, 18, 2, "Book club"),
    (3, None, 3, "Trip to the lake"),
    (6, 16, 1, "Parents' evening"),
    (9, None, 1, "Library books are due"),
    (13, 8, 1, "Car inspection"),
    (-4, None, 2, "Visitors"),
    (-9, 12, 1, "Lunch"),
    (17, 20, 3, "Concert"),
]


def calendar(path):
    today = datetime.now().replace(minute=0, second=0, microsecond=0)
    parts = []
    # Two calendars share the events.
    for index, (days, hour, length, title) in enumerate(EVENTS):
        if "work" in path and index % 2 == 0 or "family" in path and index % 2 == 1:
            continue
        day = today + timedelta(days=days)
        if hour is None:
            start = f"DTSTART;VALUE=DATE:{day:%Y%m%d}"
            end = f"DTEND;VALUE=DATE:{day + timedelta(days=length):%Y%m%d}"
        else:
            start = f"DTSTART:{day.replace(hour=hour):%Y%m%dT%H%M%S}"
            end = f"DTEND:{day.replace(hour=hour) + timedelta(hours=length):%Y%m%dT%H%M%S}"
        parts.append(
            f"BEGIN:VEVENT\r\nUID:{index}\r\nSUMMARY:{title}\r\n{start}\r\n{end}\r\nEND:VEVENT"
        )
    return "\r\n".join(["BEGIN:VCALENDAR", "VERSION:2.0", *parts, "END:VCALENDAR", ""])


THINGS = {
    "sensor.living_room_temperature": ("21.44", "Living room", "°C", "temperature"),
    "sensor.humidity": ("48", "Humidity", "%", "humidity"),
    "binary_sensor.front_door": ("off", "Front door", None, "door"),
    "binary_sensor.hall_motion": ("on", "Hall", None, "motion"),
    "light.kitchen": ("on", "Kitchen light", None, None),
    "lock.back_door": ("locked", "Back door", None, None),
    "person.alex": ("not_home", "Alex", None, None),
    "sensor.garden": ("unavailable", "Garden", "°C", "temperature"),
    "switch.fan": ("off", "Fan", None, None),
    "media_player.living_room": ("playing", "Living room", None, None),
    "media_player.kitchen": ("off", "Kitchen", None, None),
}
SONG = {
    "media_title": "A Song That Nobody Wrote",
    "media_artist": "The Examples",
    "media_album_name": "Made Up",
    "entity_picture": "/api/media_player_proxy/cover?token=1",
}
OTHERS = {"on": "off", "off": "on", "playing": "paused", "paused": "playing"}


def switch(entity):
    """Turns it on or off, as a tap does."""
    state, *about = THINGS[entity]
    THINGS[entity] = (OTHERS[state], *about)


def home_assistant(entity):
    if entity not in THINGS:
        return None
    state, name, unit, kind = THINGS[entity]
    about = {
        "friendly_name": name,
        "unit_of_measurement": unit,
        "device_class": kind,
    }
    about = {key: value for key, value in about.items() if value}
    if state in ("playing", "paused"):
        about |= SONG
    return {"entity_id": entity, "state": state, "attributes": about}


def assistant(body, claude):
    """Answers as Claude or ChatGPT would. The number is how many questions came before."""
    asked = body["messages" if claude else "input"]
    question = asked[-1]["content"]
    links = []
    if "far" in question:
        links = ["https://science.nasa.gov/moon/facts"]
        text = "The moon is about 239,000 miles away. A flight there took the Apollo crews three days."
    elif "morning" in question:
        text = "Good morning! On this day in 1967, the first Super Bowl was played in Los Angeles."
    else:
        text = f"Nothing is made up for this one. It follows {len(asked) // 2} others."
    if claude:
        sources = [{"type": "web_search_result_location", "url": link} for link in links]
        content = [{"type": "text", "text": text, "citations": sources}]
        return {"stop_reason": "end_turn", "content": content}
    sources = [{"type": "url_citation", "url": link} for link in links]
    part = {"type": "output_text", "text": text, "annotations": sources}
    return {"status": "completed", "output": [{"type": "message", "content": [part]}]}


PRICES = {"AAPL": (273.81, 0.5321), "BRK.B": (498.2, -0.2137), "SPY": (690.38, 1.0744)}


def stocks(symbol):
    """A price as Finnhub sends it, which is zero for a symbol that it doesn't know."""
    price, change = PRICES.get(symbol, (0, None))
    return {"c": price, "dp": change}


def traffic(path):
    """A drive that takes longer if it is further, with traffic on the long ones."""
    places = path.split("/")[4].split(":")
    (ax, ay), (bx, by) = [map(float, places[i].split(",")) for i in (0, -1)]
    time = int(math.hypot(ax - bx, ay - by) * 5000 + 420)
    late = 540 if time > 1800 else 0
    summary = {"travelTimeInSeconds": time + late, "trafficDelayInSeconds": late}
    return {"routes": [{"summary": summary}]}


def answer(host, path, query):
    if host == "finnhub.io":
        return stocks(query["symbol"][0])
    if host == "api.tomtom.com" and "copyrights" in path:
        return {"copyrightsCaption": "©TomTom"}
    if host == "api.tomtom.com":
        return traffic(path)
    if host == "api.open-meteo.com":
        return open_meteo(query)
    if host == "air-quality-api.open-meteo.com":
        return air_quality(query)
    if host == "api.github.com":
        return [{"tag_name": "v9.0.0", "prerelease": False}]
    if host == "api.weather.gov":
        return weather_gov(path, query)
    if host == "opengeo.ncep.noaa.gov":
        return radar(query)
    if host == "site.api.espn.com":
        return games(path)
    if host == "logos.test":
        return logo(int(path.strip("/").split(".")[0]))
    if "/media_player_proxy/" in path:
        return logo(7)
    if "/api/states/" in path:
        return home_assistant(path.rsplit("/", 1)[1])
    if path.endswith(".ics"):
        return calendar(path)
    if "rss" in path or "feed" in path:
        return feed()
    return None


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        global mode
        link = urlsplit(self.path)
        host, _, path = link.path.lstrip("/").partition("/")
        if host == "mode":
            mode = path
            return self.reply(200, mode)
        if mode == "errors":
            return self.reply(500, "broken on purpose")
        found = answer(host.split(":")[0], "/" + path, parse_qs(link.query))
        if found is None:
            return self.reply(404, "there is nothing here")
        text = found if isinstance(found, (str, bytes)) else json.dumps(found)
        # Cut in the middle, as when a connection drops.
        self.reply(200, text[: len(text) // 2] if mode == "broken" else text)

    def do_POST(self):
        link = urlsplit(self.path)
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if mode == "errors":
            return self.reply(500, "broken on purpose")
        if link.path.endswith("/audio/transcriptions"):
            return self.reply(200, json.dumps({"text": "How far away is the moon?"}))
        body = json.loads(body)
        if "/api/services/" in link.path:
            switch(body["entity_id"])
            return self.reply(200, "[]")
        text = json.dumps(assistant(body, "anthropic" in link.path))
        self.reply(200, text[: len(text) // 2] if mode == "broken" else text)

    def reply(self, status, text):
        body = text if isinstance(text, bytes) else text.encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8099
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
