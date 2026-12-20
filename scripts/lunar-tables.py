#!/usr/bin/env python3
"""Writes src/lunar/tables.rs from the Hong Kong Observatory's Gregorian-Lunar
Calendar Conversion Tables, 1901 to 2100: the lengths of the lunar months and
the days of the 24 solar terms.

    scripts/lunar-tables.py [DIR] > src/lunar/tables.rs

DIR holds the tables as T1901e.txt to T2100e.txt; left out, they are
downloaded into a temporary folder.
"""

import datetime
import os
import re
import sys
import tempfile
import time
import urllib.request

FIRST, LAST = 1901, 2100
URL = "https://www.hko.gov.hk/en/gts/time/calendar/text/files/T{}e.txt"
TERMS = ["Moderate Cold", "Severe Cold", "Spring Commences", "Spring Showers", "Insects Waken", "Vernal Equinox",
         "Bright & Clear", "Corn Rain", "Summer Commences", "Corn Forms", "Corn on Ear", "Summer Solstice",
         "Moderate Heat", "Great Heat", "Autumn Commences", "End of Heat", "White Dew", "Autumnal Equinox",
         "Cold Dew", "Frost", "Winter Commences", "Light Snow", "Heavy Snow", "Winter Solstice"]
WEEKDAYS = "Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday"
LINE = re.compile(r"^(\d{4})/(\d{1,2})/(\d{1,2})\s+(.*?)\s+(?:" + WEEKDAYS + r")\s*(.*?)\s*$")
MONTH = re.compile(r"(\d+)(?:st|nd|rd|th) Lunar Month", re.IGNORECASE)


def fetch(folder):
    for year in range(FIRST, LAST + 1):
        path = os.path.join(folder, f"T{year}e.txt")
        if not os.path.exists(path):
            request = urllib.request.Request(URL.format(year), headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(request, timeout=30) as reply, open(path, "wb") as out:
                out.write(reply.read())
            time.sleep(0.2)


def read(folder):
    """Each day: (date, the lunar month that begins on it or None, the solar term on it or "")."""
    days = []
    for year in range(FIRST, LAST + 1):
        text = open(os.path.join(folder, f"T{year}e.txt"), "rb").read().decode("latin-1")
        for line in text.splitlines():
            m = LINE.match(line)
            if not m:
                continue
            y, mo, d, lunar, term = m.groups()
            month = MONTH.fullmatch(lunar.strip())
            if not month and not lunar.strip().isdigit():
                sys.exit(f"cannot read the lunar date in: {line}")
            days.append((datetime.date(int(y), int(mo), int(d)), int(month.group(1)) if month else None, term))
    return days


def months(days):
    """The lunar years that begin and end in the tables: {year: (first day, [(month, leap, days)])}."""
    starts = [(d, n) for d, n, _ in days if n is not None]
    years, year = {}, None
    for i in range(len(starts) - 1):
        (day, n), (following, _) = starts[i], starts[i + 1]
        leap = i > 0 and starts[i - 1][1] == n
        length = (following - day).days
        assert length in (29, 30), (day, length)
        if n == 1 and not leap:
            year = day.year
            years[year] = (day, [])
        if year is not None:
            years[year][1].append((n, leap, length))
    whole = {y: v for y, v in years.items() if y + 1 in years}
    for y, (_, ms) in whole.items():
        assert [n for n, leap, _ in ms if not leap] == list(range(1, 13)), (y, ms)
        assert len(ms) - 12 == sum(1 for _, leap, _ in ms if leap), (y, ms)
    return whole


def terms(days):
    """Each year's 24 solar terms, as their days of the month, from Moderate Cold on."""
    found = {}
    for d, _, term in days:
        if term:
            found.setdefault(d.year, []).append((d, term))
    for y, ts in found.items():
        assert [t for _, t in ts] == TERMS, (y, ts)
        assert all(d.month == k // 2 + 1 for k, (d, _) in enumerate(ts)), y
    return {y: [d.day for d, _ in ts] for y, ts in found.items()}


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp()
    fetch(folder)
    days = read(folder)
    years = months(days)
    first = min(years)
    epoch = datetime.date(1970, 1, 1)
    packed = []
    for y in sorted(years):
        bits = 0
        for i, (_, _, length) in enumerate(years[y][1]):
            if length == 30:
                bits |= 1 << i
        leap = [n for n, is_leap, _ in years[y][1] if is_leap]
        packed.append(bits | (leap[0] if leap else 0) << 13)
    by_year = terms(days)
    base = [min(by_year[y][k] for y in by_year) for k in range(24)]
    term_bits = []
    for y in sorted(by_year):
        bits = 0
        for k, day in enumerate(by_year[y]):
            assert 0 <= day - base[k] <= 3, (y, k)
            bits |= (day - base[k]) << (2 * k)
        term_bits.append(bits)

    def rows(values, width, per_line):
        out = []
        for i in range(0, len(values), per_line):
            out.append("    " + " ".join(f"0x{v:0{width}x}," for v in values[i:i + per_line]))
        return "\n".join(out)

    print(f"""//! Made by scripts/lunar-tables.py from the Hong Kong Observatory's
//! Gregorian-Lunar Calendar Conversion Tables, {FIRST} to {LAST}. Do not edit.

/// The first lunar year of `MONTHS`.
pub const FIRST_YEAR: i32 = {first};
/// The day its first month begins ({years[first][0]}), in days since 1970-01-01.
pub const FIRST_NEW_YEAR: i64 = {(years[first][0] - epoch).days};
/// Each lunar year's months in order, a leap month among them: bit i is set
/// when the i-th has 30 days rather than 29; bits 13 to 16 are the number of
/// the month the leap month follows, 0 for a year without one.
pub const MONTHS: [u32; {len(packed)}] = [
{rows(packed, 5, 10)}
];

/// The first year of `TERMS`.
pub const TERMS_FIRST_YEAR: i32 = {min(by_year)};
/// The earliest day of its month each of the 24 solar terms falls on, from
/// Minor Cold (xiaohan, in January) to the Winter Solstice.
pub const TERM_BASE: [u8; 24] = {base};
/// Each year's 24 solar terms, two bits each from the lowest: how many days
/// after its day in `TERM_BASE` the term falls.
pub const TERMS: [u64; {len(term_bits)}] = [
{rows(term_bits, 12, 6)}
];""")


main()
