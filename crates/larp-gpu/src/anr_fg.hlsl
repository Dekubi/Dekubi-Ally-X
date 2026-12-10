// anr_fg.hlsl - ANR-FG and LSFG optical-flow frame generation (crate::anr_fg). Ported from Dekubi-Ally-X's anr_fg.rs
// (GPL-3.0-or-later) as a compute shader: one dispatch writes one generated frame. MODE 0 is ANR-FG, 1 is LSFG.
// The luma thresholds come in as constants, scaled to the picture's range on the Rust side (`anr_fg::thresholds`).

cbuffer Constants : register(b0)
{
    float alpha;      // where between the frame before (0) and the title's frame (1) this one is
    float inv_w;
    float inv_h;
    float sharpness;  // LSFG's
    float static_t;   // luma/colour difference under which a pixel is taken as still
    float cut_t;      // best match error over which it is a scene cut or an occlusion
    float conf_mul;   // ANR-FG's match error to confidence
    uint width;
    uint height;
    uint pad0;
    uint pad1;
    uint pad2;
};

Texture2D<float4> prevTex : register(t0);
Texture2D<float4> currTex : register(t1);
RWTexture2D<float4> outImg : register(u0);
SamplerState lin : register(s0);

float luma(float3 c) { return dot(c, float3(0.299, 0.587, 0.114)); }

float3 fetch_prev(float2 uv) { return prevTex.SampleLevel(lin, uv, 0).rgb; }
float3 fetch_curr(float2 uv) { return currTex.SampleLevel(lin, uv, 0).rgb; }

#if MODE == 0
// 3x3 cross SAD between prevTex at uv0 and currTex at uv1.
float block_sad(float2 uv0, float2 uv1, float2 step_px)
{
    float2 dx = float2(step_px.x, 0.0);
    float2 dy = float2(0.0, step_px.y);
    float err = 0.0;
    err += abs(luma(fetch_prev(uv0)) - luma(fetch_curr(uv1)));
    err += abs(luma(fetch_prev(uv0 + dx)) - luma(fetch_curr(uv1 + dx)));
    err += abs(luma(fetch_prev(uv0 - dx)) - luma(fetch_curr(uv1 - dx)));
    err += abs(luma(fetch_prev(uv0 + dy)) - luma(fetch_curr(uv1 + dy)));
    err += abs(luma(fetch_prev(uv0 - dy)) - luma(fetch_curr(uv1 - dy)));
    return err * 0.2;
}

// ANR-FG: 2-level coarse-to-fine bidirectional optical flow with occlusion and static-pixel preservation.
float3 shade(float2 uv)
{
    float2 px = float2(inv_w, inv_h);
    float3 c0 = fetch_prev(uv);
    float3 c1 = fetch_curr(uv);
    if (alpha >= 1.0) return c1;

    if (dot(abs(c1 - c0), float3(0.333, 0.333, 0.333)) < static_t) return lerp(c0, c1, alpha);

    float2 best_mv = float2(0.0, 0.0);
    float best_err = block_sad(uv, uv, px * 2.0);
    static const float2 coarse[8] = {
        float2(-8, 0), float2(8, 0), float2(0, -8), float2(0, 8),
        float2(-6, -6), float2(6, -6), float2(-6, 6), float2(6, 6)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float2 mv = coarse[k] * px;
        float e = block_sad(uv - mv * 0.5, uv + mv * 0.5, px * 2.0);
        if (e < best_err) { best_err = e; best_mv = mv; }
    }
    static const float2 fine[8] = {
        float2(-2, 0), float2(2, 0), float2(0, -2), float2(0, 2),
        float2(-2, -2), float2(2, -2), float2(-2, 2), float2(2, 2)
    };
    [unroll]
    for (int f = 0; f < 8; f++) {
        float2 mv = best_mv + fine[f] * px;
        float e = block_sad(uv - mv * 0.5, uv + mv * 0.5, px);
        if (e < best_err) { best_err = e; best_mv = mv; }
    }

    // Scene cut or severe occlusion: blend in place, no smearing.
    if (best_err > cut_t) return lerp(c0, c1, smoothstep(0.15, 0.85, alpha));

    float3 s_prev = fetch_prev(saturate(uv - best_mv * alpha));
    float3 s_curr = fetch_curr(saturate(uv + best_mv * (1.0 - alpha)));
    float conf = saturate(1.0 - best_err * conf_mul);
    return lerp(lerp(c0, c1, alpha), lerp(s_prev, s_curr, alpha), conf);
}
#else
// LSFG: fast single-pass dense optical-flow warp and luminance-preserving adaptive sharpen.
float3 shade(float2 uv)
{
    float2 px = float2(inv_w, inv_h);
    float3 c0 = fetch_prev(uv);
    float3 c1 = fetch_curr(uv);
    if (alpha >= 1.0) return c1;

    if (dot(abs(c1 - c0), float3(0.333, 0.333, 0.333)) < static_t) return lerp(c0, c1, alpha);

    float2 best_mv = float2(0.0, 0.0);
    float best_err = abs(luma(c0) - luma(c1));
    static const float2 taps[8] = {
        float2(-5, 0), float2(5, 0), float2(0, -5), float2(0, 5),
        float2(-3, -3), float2(3, -3), float2(-3, 3), float2(3, 3)
    };
    [unroll]
    for (int k = 0; k < 8; k++) {
        float2 mv = taps[k] * px;
        float e = abs(luma(fetch_prev(uv - mv * 0.5)) - luma(fetch_curr(uv + mv * 0.5)));
        if (e < best_err) { best_err = e; best_mv = mv; }
    }
    if (best_err > cut_t) return lerp(c0, c1, alpha);

    float3 base = lerp(fetch_prev(saturate(uv - best_mv * alpha)), fetch_curr(saturate(uv + best_mv * (1.0 - alpha))), alpha);
    float3 blur = (fetch_curr(saturate(uv + float2(-px.x, 0.0))) + fetch_curr(saturate(uv + float2(px.x, 0.0)))
                 + fetch_curr(saturate(uv + float2(0.0, -px.y))) + fetch_curr(saturate(uv + float2(0.0, px.y)))) * 0.25;
    // No upper clamp: the picture may be FP16 (scRGB, above 1) or PQ.
    return max(base + (base - blur) * sharpness, 0.0);
}
#endif

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= width || id.y >= height) return;
    float2 uv = (float2(id.xy) + 0.5) * float2(inv_w, inv_h);
    outImg[id.xy] = float4(shade(uv), 1.0);
}
