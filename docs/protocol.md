# The Trofeo Vision USB protocol ("LY")

This describes what FleetStrip sends to a Thermalright Trofeo Vision panel and
what the panel answers, as observed on the 11.3" model. It is written from our
own testing; the public notes of
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux)
and [MacTR](https://github.com/beret21/MacTR) helped us find our way.
Thermalright publishes no specification, so treat every value here as observed,
not guaranteed.

## The device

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
| 22 | kind of the model: `1` for the 11.3" Trofeo Vision. For model 69 Thermalright's app turns the picture 180° unless this is 1 or 3. |
| 24–27 | width, little-endian u32 |
| 28–31 | height before correction, little-endian u32 |
| 44 | subtracted from the height above |

FleetStrip shows the model's name and the serial number in its menu.

The 11.3" panel reports 1920 × 440, but its glass shows 1920 × 400. FleetStrip
sends 1920 × 400 pictures, which fill the glass edge to edge; the
`output_height` setting exists for panels of the same family that need more rows.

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
