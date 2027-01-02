# Notices

Revontulet is under the GPL, version 3: see `LICENSE`. Some filters follow the code of
projects under licences that ask to keep their copyright lines and their text. Here they
are. `docs/filters.md` names the source of every filter.

A new filter after such a project gets its line here, copied from the project's own
licence file but without email addresses.

## MIT licence

| Project | Filter | Copyright |
|---|---|---|
| FidelityFX CAS | `contrast_adaptive_sharpen` | Copyright (c) 2017-2019 Advanced Micro Devices, Inc. All rights reserved. |
| VapourSynth-CAS | `contrast_adaptive_sharpen` | Copyright (c) 2020 HolyWu |
| adaptivegrain | `grain_mask` | Copyright © 2021 kageru |
| Descale | `descale` | Copyright © 2017-2022 Frechdachs |
| VapourSynth-DCTFilter | `dct_filter` | Copyright (c) 2017 HolyWu |
| vapoursynth-sangnom | `sangnom` | Copyright (c) 2013 Victor Efimov |
| vapoursynth-sangnom | `sangnom` | Copyright (c) 2016 james1201 |
| KAIR | `ffdnet`, `dpir` | Copyright (c) 2019 Kai Zhang |
| DPIR | `dpir` | Copyright (c) 2020 Kai Zhang |
| vs-dpir | `dpir` | Copyright (c) 2021 HolyWu |
| ArtCNN | `artcnn` | Copyright (c) 2024 João Chrisóstomo |
| vs-ffdnet | `ffdnet` | Copyright (c) 2021 HolyWu |
| kagefunc | `crossfade`, `subtitle_mask`, `fading_subtitle_mask`, `descale_mask`, `dark_edge_mask` | Copyright (c) 2017 kageru |
| awsmfunc | `match_edge_lines` | Copyright (c) 2023 OpusGang |
| rekt | `fix_edge_lines` | Copyright (c) 2023 OpusGang |
| VapourSynth-WNNM | `wnnm` | Copyright (c) 2022 WolframRhodium |
| checkmate | `remove_dot_crawl` | Copyright (c) 2013 Victor Efimov |
| vszip | `eedi3`, `limit_change`, `remove_dot_crawl`, `remove_mosquito_noise`, `clahe`, `wnnm`, `comb_mask`, `compress_blocks` | Copyright (c) 2024 Julek |
| zsmooth | `interquartile_mean`, `smart_median`, `degrain_median`, `temporal_repair`, `remove_colour_noise`, `smooth_colours_over_time` | Copyright (c) 2024 Austin Dworaczyk Wiltshire |
| vs-jetpack | `qtgmc`, `repair_deinterlaced`, `remove_shimmer`, `dehalo_alpha`, `fine_dehalo`, `fine_dehalo2`, `vine_dehalo`, `dering`, `edge_cleaner`, `yahr`, `based_aa`, `guided_filter`, `remove_banding`, `detail_mask`, `line_mask`, `ringing_mask`, `texture_mask`, `bright_text_mask`, `contrasharpen`, `contrasharpen_dehaloed`, `in_linear_light`, `fine_sharp`, `soothe`, `darken_lines`, `deblock_qed`, `vinverse`, `even_out_fades`, `remove_field_leftovers`, `deblend`, `fix_edge_lines` for U and V | Copyright (c) 2020 - 2025 Jaded-Encoding-Thaumaturgy |
| soifunc | `replace_repeated`, `undo_decimation`, `filter_along_motion`, `good_resize` | Copyright (c) 2022 Josh Holmer |

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## BSD licence with three clauses

| Project | Filter | Copyright |
|---|---|---|
| ssimulacra2 | `ssimulacra2` | Copyright (c) Cloudinary. All rights reserved. |
| libjxl | `ssimulacra2`, `butteraugli` | Copyright (c) the JPEG XL Project Authors. All rights reserved. |

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## ISC licence

vapoursynth-awarpsharp2 (`warp_sharp`) and vapoursynth-temporalmedian
(`temporal_median`) name this licence in their readme files. They have no copyright line
and no copy of its text to keep.

## The weights of nnedi3

`plugins/doubling/data/nnedi3_weights.bin` holds the trained networks of nnedi3, by Kevin
Stone. The file is the one in vapoursynth-nnedi3, znedi3 and VapourSynth-NNEDI3CL, byte for
byte. Those are under the GPL, version 2 or later, and say nothing else about the file. Its
SHA-256 checksum is
`27f382430435bb7613deb1c52f3c79c300c9869812cfe29079432a9c82251d42`.
