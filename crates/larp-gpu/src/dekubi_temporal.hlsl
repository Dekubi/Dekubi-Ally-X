// SPDX-FileCopyrightText: Copyright 2026 Dekubi Project
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Dekubi Temporal Upscaler (HLSL CS 5.0):
// Pass 1 (CSUpscale):
//   - Closest-depth 3x3 motion vector dilation (supports reversed & standard depth)
//   - Sub-pixel un-jittered edge-directed anisotropic Lanczos2 spatial reconstruction
//   - 5-tap Catmull-Rom sharpening bicubic history reprojection
//   - Reinhard HDR luma compression + YCoCg variance AABB clipping + disocclusion blend
// Pass 2 (CSSharpen):
//   - HDR-safe RCAS-style contrast-adaptive spectral sharpening with anti-ringing

cbuffer Constants : register(b0)
{
    float2 render_size;
    float2 upscale_size;
    float2 jitter;
    float2 vectors_scale;
    float reset_history;
    float depth_inverted;
    float vectors_at_output;
    float sharpness;
};

Texture2D<float4> u_color   : register(t0);
Texture2D<float4> u_depth   : register(t1);
Texture2D<float4> u_vel     : register(t2);
Texture2D<float4> u_history : register(t3);
RWTexture2D<float4> u_out   : register(u0);

SamplerState s_linear : register(s0);

float luma(float3 c)
{
    return dot(c, float3(0.2126f, 0.7152f, 0.0722f));
}

float3 compressHdr(float3 c)
{
    float l = max(luma(c), 0.0f);
    return c / (1.0f + l);
}

float3 expandHdr(float3 c)
{
    float l = clamp(luma(c), 0.0f, 0.9995f);
    return max(c / max(1.0f - l, 1e-4f), 0.0f);
}

float3 rgbToYCoCg(float3 c)
{
    float y  =  0.25f * c.r + 0.50f * c.g + 0.25f * c.b;
    float co =  0.50f * c.r               - 0.50f * c.b;
    float cg = -0.25f * c.r + 0.50f * c.g - 0.25f * c.b;
    return float3(y, co, cg);
}

float3 yCoCgToRgb(float3 ycc)
{
    float tmp = ycc.x - ycc.z;
    return float3(tmp + ycc.y, ycc.x + ycc.z, tmp - ycc.y);
}

float lanczos2Weight(float d2)
{
    float x = saturate(d2 * 0.25f);
    float a = 0.4f * d2 - 1.0f;
    float b = 1.0f - x;
    return a * a * b * b;
}

float3 sampleHistoryCatmullRom(float2 uv, float2 tex_size)
{
    float2 pos = uv * tex_size;
    float2 center = floor(pos - 0.5f) + 0.5f;
    float2 f = pos - center;
    float2 f2 = f * f;
    float2 f3 = f2 * f;

    float2 w0 = f2 - 0.5f * (f3 + f);
    float2 w1 = 1.5f * f3 - 2.5f * f2 + 1.0f;
    float2 w3 = 0.5f * (f3 - f2);
    float2 w2 = 1.0f - w0 - w1 - w3;

    float2 w12 = w1 + w2;
    float2 inv_size = 1.0f / tex_size;
    float2 tc0 = (center - 1.0f) * inv_size;
    float2 tc3 = (center + 2.0f) * inv_size;
    float2 tc12 = (center + w2 / max(w12, float2(1e-4f, 1e-4f))) * inv_size;

    float3 result = 0.0f;
    result += u_history.SampleLevel(s_linear, float2(tc12.x, tc0.y),  0).rgb * (w12.x * w0.y);
    result += u_history.SampleLevel(s_linear, float2(tc0.x,  tc12.y), 0).rgb * (w0.x  * w12.y);
    result += u_history.SampleLevel(s_linear, float2(tc12.x, tc12.y), 0).rgb * (w12.x * w12.y);
    result += u_history.SampleLevel(s_linear, float2(tc3.x,  tc12.y), 0).rgb * (w3.x  * w12.y);
    result += u_history.SampleLevel(s_linear, float2(tc12.x, tc3.y),  0).rgb * (w12.x * w3.y);

    float wsum = (w12.x * w0.y) + (w0.x * w12.y) + (w12.x * w12.y) + (w3.x * w12.y) + (w12.x * w3.y);
    return max(result / max(wsum, 1e-4f), 0.0f);
}

float3 clipAABB(float3 aabb_min, float3 aabb_max, float3 history)
{
    float3 center = 0.5f * (aabb_max + aabb_min);
    float3 extents = 0.5f * (aabb_max - aabb_min) + 1e-4f;
    float3 offset = history - center;
    float3 unit = abs(offset / extents);
    float max_comp = max(unit.x, max(unit.y, unit.z));
    if (max_comp > 1.0f) {
        return center + offset / max_comp;
    }
    return history;
}

[numthreads(8, 8, 1)]
void CSUpscale(uint3 tid : SV_DispatchThreadID)
{
    if (tid.x >= (uint)upscale_size.x || tid.y >= (uint)upscale_size.y) {
        return;
    }

    float2 out_uv = (float2(tid.xy) + 0.5f) / upscale_size;
    float2 inv_render = 1.0f / max(render_size, float2(1.0f, 1.0f));

    float2 render_pos = out_uv * render_size + jitter;
    float2 base_texel = floor(render_pos - 0.5f);
    float2 f = (render_pos - 0.5f) - base_texel;
    float2 base_uv = (base_texel + 0.5f) * inv_render;

    float3 m1 = 0.0f;
    float3 m2 = 0.0f;
    float3 neigh_rgb[9];
    float neigh_luma[9];

    float best_depth = depth_inverted > 0.5f ? 0.0f : 1.0f;
    int2 best_offset = int2(0, 0);

    int idx = 0;
    [unroll]
    for (int y = -1; y <= 1; ++y) {
        [unroll]
        for (int x = -1; x <= 1; ++x) {
            float2 suv = saturate(base_uv + float2(x, y) * inv_render);
            float3 raw_c = max(u_color.SampleLevel(s_linear, suv, 0).rgb, 0.0f);
            float3 c = compressHdr(raw_c);
            neigh_rgb[idx] = c;
            neigh_luma[idx] = luma(c);
            float3 ycc = rgbToYCoCg(c);
            m1 += ycc;
            m2 += ycc * ycc;

            float d = u_depth.SampleLevel(s_linear, suv, 0).r;
            bool closer = depth_inverted > 0.5f ? (d > best_depth) : (d < best_depth);
            if (closer) {
                best_depth = d;
                best_offset = int2(x, y);
            }
            ++idx;
        }
    }

    float gx = (neigh_luma[2] + 2.0f * neigh_luma[5] + neigh_luma[8]) -
               (neigh_luma[0] + 2.0f * neigh_luma[3] + neigh_luma[6]);
    float gy = (neigh_luma[6] + 2.0f * neigh_luma[7] + neigh_luma[8]) -
               (neigh_luma[0] + 2.0f * neigh_luma[1] + neigh_luma[2]);
    float grad_len = length(float2(gx, gy));
    float2 edge_dir = grad_len > 1e-4f ? float2(gx, gy) / grad_len : float2(1.0f, 0.0f);
    float2 edge_tan = float2(-edge_dir.y, edge_dir.x);

    float aniso = saturate(grad_len * 2.5f);
    float stretch_n = lerp(1.0f, 1.55f, aniso);
    float stretch_t = lerp(1.0f, 0.70f, aniso);

    float3 spatial_acc = 0.0f;
    float spatial_wsum = 0.0f;
    idx = 0;
    [unroll]
    for (int y = -1; y <= 1; ++y) {
        [unroll]
        for (int x = -1; x <= 1; ++x) {
            float2 d = float2((float)x, (float)y) - f;
            float dn = dot(d, edge_dir) * stretch_n;
            float dt = dot(d, edge_tan) * stretch_t;
            float w = lanczos2Weight(dn * dn + dt * dt);
            spatial_acc += neigh_rgb[idx] * w;
            spatial_wsum += w;
            ++idx;
        }
    }
    float3 current_c = spatial_wsum > 1e-5f ? (spatial_acc / spatial_wsum) : neigh_rgb[4];
    float3 min3 = min(min(min(neigh_rgb[1], neigh_rgb[3]), min(neigh_rgb[4], neigh_rgb[5])), neigh_rgb[7]);
    float3 max3 = max(max(max(neigh_rgb[1], neigh_rgb[3]), max(neigh_rgb[4], neigh_rgb[5])), neigh_rgb[7]);
    current_c = clamp(current_c, min3, max3);

    float2 vel_uv = saturate(base_uv + float2(best_offset) * inv_render);
    float2 vel_raw = u_vel.SampleLevel(s_linear, vel_uv, 0).rg;
    float2 vel_px = vel_raw * vectors_scale;
    float2 inv_mv_domain = vectors_at_output > 0.5f
        ? (1.0f / max(upscale_size, float2(1.0f, 1.0f)))
        : inv_render;
    float2 prev_uv = out_uv + vel_px * inv_mv_domain;

    bool offscreen = any(prev_uv < 0.0f) || any(prev_uv > 1.0f);
    if (reset_history > 0.5f || offscreen) {
        u_out[tid.xy] = float4(expandHdr(current_c), 1.0f);
        return;
    }

    float3 history_raw = sampleHistoryCatmullRom(prev_uv, upscale_size);
    float3 history_c = compressHdr(history_raw);

    float3 mean = m1 / 9.0f;
    float3 variance = max(m2 / 9.0f - mean * mean, 0.0f);
    float3 stddev = sqrt(variance);

    float motion_mag = length(vel_px);
    float gamma = lerp(1.35f, 0.85f, saturate(motion_mag * 0.15f));
    float3 aabb_min = mean - gamma * stddev;
    float3 aabb_max = mean + gamma * stddev;

    float3 clipped_ycc = clipAABB(aabb_min, aabb_max, rgbToYCoCg(history_c));
    float3 clipped_c = max(yCoCgToRgb(clipped_ycc), 0.0f);

    float sample_dist = length(f - 0.5f);
    float subpixel_boost = lerp(0.14f, 0.06f, saturate(sample_dist * 1.414f));
    float luma_diff = abs(luma(current_c) - luma(clipped_c)) /
                      max(max(luma(current_c), luma(clipped_c)), 0.15f);
    float alpha = clamp(subpixel_boost + luma_diff * 0.18f, 0.05f, 0.85f);

    float3 blended_c = lerp(clipped_c, current_c, alpha);
    u_out[tid.xy] = float4(expandHdr(blended_c), 1.0f);
}

[numthreads(8, 8, 1)]
void CSSharpen(uint3 tid : SV_DispatchThreadID)
{
    if (tid.x >= (uint)upscale_size.x || tid.y >= (uint)upscale_size.y) {
        return;
    }

    float2 inv_size = 1.0f / max(upscale_size, float2(1.0f, 1.0f));
    float2 uv = (float2(tid.xy) + 0.5f) * inv_size;

    float3 c = max(u_history.SampleLevel(s_linear, uv, 0).rgb, 0.0f);
    if (sharpness <= 0.001f) {
        u_out[tid.xy] = float4(c, 1.0f);
        return;
    }

    float3 n = max(u_history.SampleLevel(s_linear, uv + float2(0.0f, -inv_size.y), 0).rgb, 0.0f);
    float3 s = max(u_history.SampleLevel(s_linear, uv + float2(0.0f,  inv_size.y), 0).rgb, 0.0f);
    float3 w = max(u_history.SampleLevel(s_linear, uv + float2(-inv_size.x, 0.0f), 0).rgb, 0.0f);
    float3 e = max(u_history.SampleLevel(s_linear, uv + float2( inv_size.x, 0.0f), 0).rgb, 0.0f);

    float lc = luma(compressHdr(c));
    float ln = luma(compressHdr(n));
    float ls = luma(compressHdr(s));
    float lw = luma(compressHdr(w));
    float le = luma(compressHdr(e));

    float min_l = min(lc, min(min(ln, ls), min(lw, le)));
    float max_l = max(lc, max(max(ln, ls), max(lw, le)));

    float hit_min = min_l / max(4.0f * max_l, 1e-4f);
    float hit_max = (1.0f - max_l) / max(4.0f * min_l - 4.0f, -1e-4f);
    float lobe = max(-hit_min, hit_max);
    float weight = clamp(lobe, -0.1875f, 0.0f) * saturate(sharpness);

    float3 sharpened = (c + weight * (n + s + w + e)) / (1.0f + 4.0f * weight);
    float3 min_rgb = min(c, min(min(n, s), min(w, e)));
    float3 max_rgb = max(c, max(max(n, s), max(w, e)));
    float3 margin = 0.02f * (1.0f + max_rgb);
    float3 result = clamp(sharpened, max(min_rgb - margin, 0.0f), max_rgb + margin);

    u_out[tid.xy] = float4(result, 1.0f);
}
