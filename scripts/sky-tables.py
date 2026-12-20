#!/usr/bin/env python3
"""Writes src/sky/tables.rs from the data of d3-celestial by Olaf Frohn: the
stars to magnitude 5.5, the constellations' figures, and where their names go.

    scripts/sky-tables.py [DIR] > src/sky/tables.rs

DIR holds stars.6.json, starnames.json, constellations.json and
constellations.lines.json; left out, they are downloaded into a temporary
folder. The Chinese names of the constellations and of the bright stars are
written here.
"""

import json
import os
import sys
import tempfile
import urllib.request

VERSION = "0.7.35"
URL = "https://cdn.jsdelivr.net/npm/d3-celestial@{}/data/{}"
FILES = ["stars.6.json", "starnames.json", "constellations.json", "constellations.lines.json"]
FAINTEST = 5.5

LICENSE = """Copyright (c) 2015, Olaf Frohn
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""

# The 88 constellations as the Chinese Astronomical Society names them.
CHINESE = {
    "And": "仙女座", "Ant": "唧筒座", "Aps": "天燕座", "Aqr": "宝瓶座", "Aql": "天鹰座", "Ara": "天坛座",
    "Ari": "白羊座", "Aur": "御夫座", "Boo": "牧夫座", "Cae": "雕具座", "Cam": "鹿豹座", "Cnc": "巨蟹座",
    "CVn": "猎犬座", "CMa": "大犬座", "CMi": "小犬座", "Cap": "摩羯座", "Car": "船底座", "Cas": "仙后座",
    "Cen": "半人马座", "Cep": "仙王座", "Cet": "鲸鱼座", "Cha": "蝘蜓座", "Cir": "圆规座", "Col": "天鸽座",
    "Com": "后发座", "CrA": "南冕座", "CrB": "北冕座", "Crv": "乌鸦座", "Crt": "巨爵座", "Cru": "南十字座",
    "Cyg": "天鹅座", "Del": "海豚座", "Dor": "剑鱼座", "Dra": "天龙座", "Equ": "小马座", "Eri": "波江座",
    "For": "天炉座", "Gem": "双子座", "Gru": "天鹤座", "Her": "武仙座", "Hor": "时钟座", "Hya": "长蛇座",
    "Hyi": "水蛇座", "Ind": "印第安座", "Lac": "蝎虎座", "Leo": "狮子座", "LMi": "小狮座", "Lep": "天兔座",
    "Lib": "天秤座", "Lup": "豺狼座", "Lyn": "天猫座", "Lyr": "天琴座", "Men": "山案座", "Mic": "显微镜座",
    "Mon": "麒麟座", "Mus": "苍蝇座", "Nor": "矩尺座", "Oct": "南极座", "Oph": "蛇夫座", "Ori": "猎户座",
    "Pav": "孔雀座", "Peg": "飞马座", "Per": "英仙座", "Phe": "凤凰座", "Pic": "绘架座", "Psc": "双鱼座",
    "PsA": "南鱼座", "Pup": "船尾座", "Pyx": "罗盘座", "Ret": "网罟座", "Sge": "天箭座", "Sgr": "人马座",
    "Sco": "天蝎座", "Scl": "玉夫座", "Sct": "盾牌座", "Ser": "巨蛇座", "Sex": "六分仪座", "Tau": "金牛座",
    "Tel": "望远镜座", "Tri": "三角座", "TrA": "南三角座", "Tuc": "杜鹃座", "UMa": "大熊座", "UMi": "小熊座",
    "Vel": "船帆座", "Vir": "室女座", "Vol": "飞鱼座", "Vul": "狐狸座",
}

# The brightest stars, and the pole star, by Hipparcos number: the English
# name the data gives them, and the name they go by in Chinese.
NAMED = [
    (32349, "Sirius", "天狼星"), (30438, "Canopus", "老人星"), (71683, "Rigil Kentaurus", "南门二"),
    (69673, "Arcturus", "大角星"), (91262, "Vega", "织女星"), (24608, "Capella", "五车二"),
    (24436, "Rigel", "参宿七"), (37279, "Procyon", "南河三"), (7588, "Achernar", "水委一"),
    (27989, "Betelgeuse", "参宿四"), (68702, "Hadar", "马腹一"), (97649, "Altair", "牛郎星"),
    (60718, "Acrux", "十字架二"), (21421, "Aldebaran", "毕宿五"), (80763, "Antares", "心宿二"),
    (65474, "Spica", "角宿一"), (37826, "Pollux", "北河三"), (113368, "Fomalhaut", "北落师门"),
    (102098, "Deneb", "天津四"), (62434, "Mimosa", "十字架三"), (49669, "Regulus", "轩辕十四"),
    (11767, "Polaris", "北极星"),
]


def fetch(folder):
    for name in FILES:
        path = os.path.join(folder, name)
        if not os.path.exists(path):
            request = urllib.request.Request(URL.format(VERSION, name), headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(request, timeout=60) as reply, open(path, "wb") as out:
                out.write(reply.read())


def place(lon, lat):
    """Right ascension (0 to 360) and declination in hundredths of a degree."""
    ra = round((lon % 360.0) * 100) % 36000
    return ra, round(lat * 100)


def rows(items, per_line):
    out = []
    for i in range(0, len(items), per_line):
        out.append("    " + " ".join(items[i:i + per_line]))
    return "\n".join(out)


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp()
    fetch(folder)
    load = lambda name: json.load(open(os.path.join(folder, name), encoding="utf-8"))

    stars = []
    for f in load("stars.6.json")["features"]:
        mag = float(f["properties"]["mag"])
        if mag > FAINTEST:
            continue
        bv = f["properties"].get("bv")
        # Two stars have no colour index: white, as most stars are near.
        bv = float(bv) if bv not in (None, "") else 0.5
        ra, dec = place(*f["geometry"]["coordinates"])
        stars.append((round(mag * 100), ra, dec, round(bv * 100), int(f["id"])))
    stars.sort()
    index = {hip: i for i, (_, _, _, _, hip) in enumerate(stars)}

    names = load("starnames.json")
    named = []
    for hip, english, chinese in NAMED:
        given = names.get(str(hip), {}).get("name")
        if given != english or hip not in index:
            sys.exit(f"HIP {hip} is {given!r} in the data, not {english!r}")
        named.append((index[hip], english, chinese))

    constellations = []
    for f in load("constellations.json")["features"]:
        p = f["properties"]
        latin = "Serpens" if f["id"] == "Ser" else p["name"]
        ra, dec = place(*f["geometry"]["coordinates"])
        constellations.append((latin, CHINESE[f["id"]], ra, dec, int(p["rank"])))
    if len({c[0] for c in constellations}) != 88:
        sys.exit("expected the 88 constellations")

    lines = []
    for f in load("constellations.lines.json")["features"]:
        for line in f["geometry"]["coordinates"]:
            lines.append([place(*p) for p in line])

    star_rows = rows([f"({ra}, {dec}, {mag}, {bv})," for mag, ra, dec, bv, _ in stars], 6)
    named_rows = "\n".join(f'    ({i}, "{e}", "{z}"),' for i, e, z in named)
    constellation_rows = "\n".join(f'    ("{l}", "{z}", {ra}, {dec}, {rank}),' for l, z, ra, dec, rank in constellations)
    line_rows = "\n".join("    &[" + ", ".join(f"({ra}, {dec})" for ra, dec in line) + "]," for line in lines)
    license = "\n".join(("//! " + l).rstrip() for l in LICENSE.splitlines())

    print(f"""//! Made by scripts/sky-tables.py from the data of d3-celestial {VERSION}
//! (https://github.com/ofrohn/d3-celestial), whose stars come from the XHIP
//! compilation of Hipparcos (Anderson and Francis, 2012) and whose figures
//! follow the IAU's constellation charts. Do not edit.
//!
{license}

/// The stars to magnitude {FAINTEST}, the brightest first: right ascension and
/// declination (J2000) in hundredths of a degree, then magnitude and colour
/// index (B-V) in hundredths.
pub const STARS: [(u16, i16, i16, i16); {len(stars)}] = [
{star_rows}
];

/// Bright stars by name: their place in `STARS`, their name in English and in Chinese.
pub const NAMED: [(u16, &str, &str); {len(named)}] = [
{named_rows}
];

/// The constellations (Serpens in its two parts): the name in Latin and in
/// Chinese, where it is written (J2000, hundredths of a degree), and its rank,
/// 1 for the large and bright ones that are named first.
pub const CONSTELLATIONS: [(&str, &str, u16, i16, u8); {len(constellations)}] = [
{constellation_rows}
];

/// The constellations' figures: lines through their stars (J2000, hundredths of a degree).
pub const LINES: [&[(u16, i16)]; {len(lines)}] = [
{line_rows}
];""")


main()
