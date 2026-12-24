# The panels' USB protocols

This describes what FleetStrip sends to Thermalright's USB panels and what they
answer. Two families are written from our own testing: "LY", on the Trofeo
Vision 11.3" (USB `0416:5408`), which comes first, and [HID](#hid-panels), on
the Trofeo Vision of 1280 × 480 (`0416:5302`). The [others](#other-panels) are
written from what others found, and not tried yet. Those, and the models, come
from the public notes of
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux),
which with [MacTR](https://github.com/beret21/MacTR) also helped us find our
way with the first two. Thermalright publishes no specification, so treat every value here as observed,
not guaranteed.

## The Trofeo Vision 11.3" ("LY")

| | |
|---|---|
| USB ID | `0416:5408`, product string `USBDISPLAY` |
| Speed | USB 2.0 High Speed (480 Mb/s) |
| Interface | one vendor-specific interface (class 255) with one bulk OUT and one bulk IN endpoint |
| Power | requests 500 mA |

The panel is not a display in the operating system's sense: there is no video
signal. It shows its logo until a program sends it JPEG pictures, and goes back
to the logo two to three seconds after the last one. A program therefore has to
keep sending, at least every two seconds.

No kernel driver claims the interface on macOS or Linux, so a user-space program
can open it without administrator rights. Only one program can hold it at a time.

## Handshake

Send 2048 bytes, all zero except:

| Offset | Value |
|---|---|
| 0 | `0x02` |
| 1 | `0xFF` |
| 8 | `0x01` |

Then read one 512-byte reply.

| Offset | Meaning |
|---|---|
| 0, 1 | `0x03 0xFF` for a valid reply |
| 8 | `1` ready; `2` still starting up (wait ~200 ms and send the handshake again) |
| 16–19 | serial number: Thermalright's app shows these four bytes as eight hex digits and keeps each panel's settings under them |
| 20 | model byte: model = 64 + this value, or 65 if it is 3 or less. The 11.3" panel gives 69. |
| 22 | kind of the model, less 1: `1`, so kind 2, for the 11.3" Trofeo Vision. See [Models](#models). |
| 24–27 | width, little-endian u32 |
| 28–31 | height before correction, little-endian u32 |
| 44 | subtracted from the height above |

FleetStrip shows the model's name and the serial number in its menu.

The 11.3" panel reports 1920 × 440, but its glass shows 1920 × 400. FleetStrip
sends 1920 × 400 pictures, which fill the glass edge to edge; the
`output_height` setting makes them higher.

## Sending a picture

A picture is one baseline JPEG, smaller than 450 000 bytes (larger ones are
silently dropped). It is cut into 512-byte chunks, each a 16-byte header and up
to 496 bytes of the JPEG:

| Offset | Size | Value |
|---|---|---|
| 0 | 1 | `0x01` |
| 1 | 1 | `0xFF` |
| 2 | 4 | total JPEG size, little-endian |
| 6 | 2 | number of JPEG bytes in this chunk |
| 8 | 1 | `0x01` |
| 9 | 2 | number of chunks |
| 11 | 2 | index of this chunk, from 0 |
| 13 | 3 | zero |
| 16 | 496 | JPEG bytes, zero-padded |

The number of chunks is `size / 496 + 1` (so a size that is an exact multiple of
496 ends with an empty chunk). After the last chunk, empty 512-byte chunks pad
the transfer to a multiple of four chunks. The whole buffer is written to the
bulk OUT endpoint in 4096-byte transfers, then the panel acknowledges with one
512-byte packet on the bulk IN endpoint.

## Brightness and orientation

The protocol has no command for the backlight or for turning the picture.
Thermalright's own app (TRCC) darkens the picture and turns it before encoding
it, and FleetStrip does the same: its brightness setting scales every colour
value, so black stays as black as the panel shows it.

## Speed

Decoding the JPEG on the panel, not USB, limits how fast it can change. Measured
with 1920 × 400 pictures:

| JPEG chroma | Pictures per second | Time per picture |
|---|---|---|
| 4:4:4 (full colour resolution) | about 13 | about 74 ms |
| 4:2:0 | about 26 | about 39 ms |

Only about 4 MB/s cross the cable at those rates. FleetStrip sends one 4:4:4
picture per second: full colour resolution keeps small coloured text sharp, and
a status display has no need for more. While a picture moves (a video, a
picture fading into the next) it sends 4:2:0 pictures 20 times a second, as
Thermalright's app does for its 24-frame videos; once the picture stands still,
4:4:4 again.

## HID panels

USB ID `0416:5302`. Seen on the Trofeo Vision of 1280 × 480 (firmware 4.07);
small screens on coolers use the same ID, and only the model byte tells them
apart. Interface 0 is a HID device with a vendor-defined usage page (`0xFF06`),
output reports of 512 bytes and input reports of 36. macOS keeps the interface
for its own HID driver, so FleetStrip sends reports through IOKit's
`IOHIDDevice`, which needs neither administrator rights nor a permission.

Ask with one report, all zero except `DA DB DC DD` at 0 and `1` at 12. The reply:

| Offset | Meaning |
|---|---|
| 0–3 | `DA DB DC DD` |
| 4 | kind |
| 5 | model: 128 for 1280 × 480 |
| 12 | `1` |
| 16 | `0x10` when a serial number follows |
| 20–35 | serial number |

A picture is a 20-byte header, then the picture, padded with zeros to a multiple
of 512 bytes and sent as reports of 512:

| Offset | Size | Value |
|---|---|---|
| 0 | 4 | `DA DB DC DD` |
| 4 | 4 | `02 00 00 00` for a JPEG, `02 00 01 00` for raw pixels |
| 8 | 2 | width, little-endian (240 for raw pixels) |
| 10 | 2 | height, little-endian (320 for raw pixels) |
| 12 | 4 | `02 00 00 00` |
| 16 | 4 | number of bytes in the picture, little-endian |

The panel does not acknowledge pictures, but it holds the sender back until it
has taken one. Sent one after the other without a pause:

| JPEG chroma | Size of the pictures | Pictures per second | Time per picture |
|---|---|---|---|
| 4:4:4 (full colour resolution) | 58 KB | about 30 | about 31 ms |
| 4:2:0 | 31 KB | about 54 | about 17 ms |

These times are about two and one sixtieths of a second. The cable limits larger
pictures: a report of 512 bytes goes every 125 µs, 4 MB/s. FleetStrip sends this
panel 30 pictures a second while a video plays and 40 while a desktop comes in,
at a lower quality where one would not be over in time.

## Other panels

Not tried by us.

**`0416:5409`** ("LY1") is the LY protocol with a handshake of 512 bytes, `2` at
offset 8 of each chunk's header, and no empty chunks at the end. Its model is
49 + byte 20 of the reply, its kind byte 22.

**`87ad:70db`** has a vendor-specific interface with bulk endpoints. Ask with 64
bytes, all zero except `12 34 56 78` at 0 and `1` at 56; the reply of up to 1024
bytes has the model at 24, the kind at 36 and, when byte 56 is `0x81`, a serial
number at 48–51. A picture follows a 64-byte header in one transfer, with an
empty packet after it when the whole is a multiple of 512 bytes. The header, in
little-endian numbers of four bytes: `12 34 56 78` at 0; `2` for a JPEG or `3`
for raw pixels at 4; width at 8; height at 12; `2` at 56; the picture's length at 60.

**`0416:5406`, `0418:5303`, `0418:5304`** take raw pixels only. Every message
starts with 16 bytes: `F5`, `0` to ask or `1` for a picture, `01 00 BC FF B6 C8`,
four zeros, and the length of what follows. Ask with 1024 zeros. The first byte
of the reply is the model plus one (53: 320 × 240; 100 and 101: 320 × 320), and
bytes 10–13 a serial number. The panel answers each picture with 16 bytes.

**`0402:3922`, `87cd:70db`** are USB storage devices that take pictures in SCSI
commands. FleetStrip does not support them.

## Models

The model says the panel's size:

| Model | Size |
|---|---|
| 69 | 1920 × 440 (the 11.3" shows 400 rows of it) |
| 65, 66, and 1 of kind 49 | 1920 × 462 |
| 63, 64, and 1 of kind 48 | 1600 × 720 |
| 68, 128 | 1280 × 480 |
| 10, 16 | 960 × 540 |
| 13, 17, 18 | 960 × 320 |
| 9, 11, 20 | 854 × 480 |
| 12 | 800 × 480 |
| 7, 14 | 640 × 480 |
| 15 | 640 × 172 |
| 72, 129 | 480 × 480 |
| 54 | 360 × 360 |
| 5, 49–53, 58 | 320 × 240 |
| 60 | 320 × 176 |
| 32, 100–102 | 320 × 320 |
| 36, 37 | 240 × 240 |

On `87ad:70db` and `0416:5409` any model not in the first ten rows, 5, 32 or 50
is a square of 480. Those panels take JPEG pictures but for models 32 and 50;
HID panels take them for the first ten rows and 54 (not of kind 4). The others
take raw pixels of 16 bits (five red, six green, five blue), the low byte
first; models 32, 49, 100–102, and 50 on `87ad:70db`, the high byte first.

Some panels sit turned in their case, and the picture is turned the other way
before it is sent: by 180° for 1920 × 440 and 1920 × 462 but for kinds 2 to 4,
1600 × 720 but for kind 3, 960 × 320 from kind 5, 960 × 540 of kinds 5 and 7,
and model 6; by 90° clockwise for 1280 × 480 of kind 2, and for raw pixels on a
panel that is not square. If one shows its picture upside down, **Rotate picture
180°** in the settings puts it right.
