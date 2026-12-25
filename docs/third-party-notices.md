# Third-party notices

The stars and the constellations' figures of the Night Sky widget come from the
data of [d3-celestial](https://github.com/ofrohn/d3-celestial), made into
`src/sky/tables.rs` by `scripts/sky-tables.py`. Its license:

```
Copyright (c) 2015, Olaf Frohn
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
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

Its stars come from the XHIP compilation of the Hipparcos catalogue (Anderson
and Francis, 2012, VizieR V/137D), and its figures follow the constellation
charts of the International Astronomical Union.

On Linux, names of places are converted between Simplified and Traditional
Chinese with the dictionaries of [OpenCC](https://github.com/BYVoid/OpenCC)
(Open Chinese Convert), by Carbo Kuo and contributors, as the
[ferrous-opencc](https://github.com/apoint123/ferrous-opencc) crate by
apoint123 builds them in. Both are under the Apache License, Version 2.0, a
copy of which is in [LICENSE-APACHE](../LICENSE-APACHE).
