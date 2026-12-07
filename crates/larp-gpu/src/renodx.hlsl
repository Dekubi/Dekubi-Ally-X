// Portions (the tonemapping and grading math) after clshortfuse/renodx, used under the MIT License:
//
// MIT License
//
// Copyright (c) 2025 Carlos Lopez Jr.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// renodx.hlsl - RenoDX-style grading and highlight roll-off on the final picture (crate::renodx). The math is
// ported from Dekubi-Ally-X's compose.rs (itself after clshortfuse/renodx, MIT), as one compute pass over the
// picture before it is presented: src is a copy of the back buffer, out is written back to it.
// FLAGS: 1 the picture is PQ (HDR10, BT.2020), 2 decode gamma 2.2 (else sRGB), 4 keep the result inside paper white (SDR).

cbuffer Constants : register(b0)
{
    float exposure_mul;  // 2^EV
    float contrast;
    float saturation;
    float highlights;
    float shadows;
    float peak_ratio;    // peak white over reference white
    float paper_white;   // nits of 1.0, PQ pictures only
    uint width;
    uint height;
    uint flags;
    uint pad0;
    uint pad1;
};

Texture2D<float4> src : register(t0);
RWTexture2D<float4> out_img : register(u0);

float3 srgb_to_linear(float3 c)
{
    float3 a = max(c, 0.0);
    return (a <= 0.04045) ? (a / 12.92) : pow((a + 0.055) / 1.055, 2.4);
}

float3 linear_to_srgb(float3 c)
{
    float3 a = max(c, 0.0);
    return (a <= 0.0031308) ? (a * 12.92) : (1.055 * pow(a, 1.0 / 2.4) - 0.055);
}

static const float M1 = 0.1593017578125;
static const float M2 = 78.84375;
static const float C1 = 0.8359375;
static const float C2 = 18.8515625;
static const float C3 = 18.6875;

float3 pq_to_nits(float3 e)
{
    float3 p = pow(saturate(e), 1.0 / M2);
    return pow(max(p - C1, 0.0) / (C2 - C3 * p), 1.0 / M1) * 10000.0;
}

float3 nits_to_pq(float3 nits)
{
    float3 y = pow(saturate(nits / 10000.0), M1);
    return pow((C1 + C2 * y) / (1.0 + C3 * y), M2);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height) return;
    float4 s = src.Load(int3(id.xy, 0));
    bool pq = (flags & 1u) != 0u;
    // Linear light with 1.0 at reference white: PQ's nits over paper white, or the display gamma's decode.
    float3 c = pq ? pq_to_nits(s.rgb) / paper_white
                  : (((flags & 2u) != 0u) ? pow(max(s.rgb, 0.0), 2.2) : srgb_to_linear(s.rgb));
    // Luma weights of the picture's primaries (BT.2020 in HDR10, BT.709 otherwise).
    float3 luma_w = pq ? float3(0.2627, 0.6780, 0.0593) : float3(0.2126, 0.7152, 0.0722);
    c *= exposure_mul;
    float y = max(dot(c, luma_w), 1e-6);
    // Weber-Fechner luminance contrast around 0.18 mid-gray.
    float y_c = pow(y / 0.18, contrast) * 0.18;
    // Highlights (above 0.18) and shadows (below it) luminance shaping.
    float y_h = (y_c > 0.18) ? (0.18 + (y_c - 0.18) * highlights) : y_c;
    float y_s = (y_h < 0.18) ? (0.18 * pow(max(y_h / 0.18, 0.0), 2.0 - shadows)) : y_h;
    c *= (y_s / y);
    float y_sat = dot(c, luma_w);
    c = max(lerp(y_sat.xxx, c, saturation), 0.0);
    // RenoDRT: smooth Reinhard highlight compression with peak headroom, and a little desaturation of the brightest.
    float peak = max(peak_ratio, 0.5);
    float y_in = max(dot(c, luma_w), 1e-6);
    float y_tm = (y_in * (1.0 + y_in / (peak * peak * 16.0))) / (1.0 + y_in / peak);
    float3 tm = c * (y_tm / y_in);
    c = lerp(tm, y_tm.xxx, saturate(y_in / (peak * 2.5)) * 0.25);
    if ((flags & 4u) != 0u) c = min(c, 1.0);
    // Encoded once: PQ for an HDR10 picture, the sRGB curve as the source does otherwise.
    float3 o = pq ? nits_to_pq(c * paper_white) : linear_to_srgb(c);
    out_img[id.xy] = float4(o, s.a);
}
