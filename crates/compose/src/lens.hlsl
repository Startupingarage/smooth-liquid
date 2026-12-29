// Smooth Liquid. Modified by Startupingarage on 2026-12-27. See CHANGES.md.
// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
// Smooth Liquid. Positions are in physical pixels relative to one display.
// Only the background goes through the lens. Text and icons are composed later.
cbuffer Lens : register(b0) {
    float4 box;         // x, y, width, height
    float4 optics;      // radius, inverse display dimensions, DPI scale
    float4 finish;      // tint, dark, refraction, dock
    float4 bufferInfo;  // inverse scratch dimensions, padding, centre weight
    float4 pairs[4];    // two linear filtering pairs per entry (offset, weight)
};
Texture2D<float4> scene : register(t0);
Texture2D<float4> halfImage : register(t1);
SamplerState linearClamp : register(s0);

float4 vs(uint id : SV_VertexID) : SV_Position {
    return float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
}

float3 sampleScene(float2 p) {
    return scene.SampleLevel(linearClamp, (box.xy + p) * optics.yz, 0).rgb;
}

float4 reduce2(float4 pos : SV_Position) : SV_Target {
    // At 2x stride a linear sample covers exactly four source texels.
    return float4(sampleScene(pos.xy * 2.0 - bufferInfo.z), 1);
}

float3 scratch(float2 uv) {
    return halfImage.SampleLevel(linearClamp, uv, 0).rgb;
}

float4 blur(float2 p, float2 direction) {
    float2 uv = p * bufferInfo.xy;
    float2 stepUV = direction * bufferInfo.xy;
    float3 sum = scratch(uv) * bufferInfo.w;
    [unroll] for (int i = 0; i < 4; ++i) {
        float4 pair = pairs[i];
        float2 a = pair.x * stepUV;
        float2 b = pair.z * stepUV;
        sum += (scratch(uv + a) + scratch(uv - a)) * pair.y;
        sum += (scratch(uv + b) + scratch(uv - b)) * pair.w;
    }
    return float4(sum, 1);
}

float4 horizontal(float4 pos : SV_Position) : SV_Target {
    return blur(pos.xy, float2(1, 0));
}

float4 vertical(float4 pos : SV_Position) : SV_Target {
    return blur(pos.xy, float2(0, 1));
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 halfSize = box.zw * 0.5;
    float2 local = pos.xy - halfSize;
    float small = min(halfSize.x, halfSize.y);
    float radius = min(optics.x, small);
    float2 q = abs(local) - halfSize + radius;
    float2 corner = max(q, 0);
    float dist = length(corner);
    float depth = max(0, radius - dist - min(max(q.x, q.y), 0));
    float2 n = (dist > 0.001 ? corner / dist : (q.x > q.y ? float2(1,0) : float2(0,1))) * sign(local);

    // Flat centre, continuous roll into the edge. Restrict the travel on
    // large surfaces so that text behind a tall menu cannot fold back.
    float scale = optics.w;
    float pane = smoothstep(100, 260, 2 * small / scale);
    float bevel = min(small, clamp(radius * (0.76 + 0.32 * pane), 2, (15 + 16 * pane) * scale));
    float t = saturate(1 - depth / max(bevel, 0.001));
    float roll = t * t * (3 - 2 * t);
    float si = 0.975 * lerp(t, roll, pane);
    float sr = si / 1.49;
    float ci = sqrt(1 - si * si);
    float cr = sqrt(1 - sr * sr);
    float bend = 0.97 * bevel * (si * cr - ci * sr) / (ci * cr + si * sr);
    bend *= lerp(1, 0.28, pane) * finish.z;

    float2 tangent = float2(n.y, -n.x);
    float along = dot(local, tangent);
    float arc = roll * along * 0.075 / (1 + abs(along) / (560 * scale));
    float2 body = clamp(-0.013 * local, -7 * scale, 7 * scale);
    float2 pillOffset = lerp(body, -0.034 * local, roll) - tangent * arc;
    float2 paneOffset = body - 0.14 * bevel * roll * (local / halfSize);
    float2 p = pos.xy + lerp(pillOffset, paneOffset, pane) * finish.z - n * bend;
    float3 color = scratch((p + bufferInfo.z) * 0.5 * bufferInfo.xy);
    [branch] if (t > 0 && finish.z > 0) {
        float2 split = n * min(1.15 * scale, bend * 0.052);
        float3 clear = float3(sampleScene(p + split).r, sampleScene(p).g, sampleScene(p - split).b);
        float clarity = pow(saturate(t / 0.94), 2.6 - 1.2 * pane);
        color = lerp(color, clear, lerp(clarity, 1, (0.22 - 0.16 * pane) * roll));
    }

    // The matte face and the transparent bevel share the same tint.
    float gray = dot(color, float3(0.2126, 0.7152, 0.0722));
    float3 tint = lerp(float3(0.95, 0.97, 1), float3(0.068, 0.079, 0.097), finish.y);
    float opacity = saturate(finish.x + 0.08 * pane + 0.06 * (1 - finish.y) - 0.02 * finish.w);
    color = lerp(saturate(lerp(gray.xxx, color, 1.18)), tint, opacity);
    // Tone-map each blurred pixel towards the theme's neutral pole. A smooth
    // shoulder leaves low-energy colours intact. The polished bevel is exempt.
    float3 pole = (1 - finish.y).xxx;
    float3 delta = color - pole;
    float energy = sqrt(dot(delta * delta, float3(0.2126, 0.7152, 0.0722)));
    float excess = max(energy - lerp(0.11, 0.17, finish.y), 0);
    float compression = excess * excess / ((excess + 0.145) * max(energy, 0.001));
    color -= delta * (compression * smoothstep(1.6 * scale, 6 * scale, depth));

    // One soft reflection from above. The underside should transmit the
    // scene without drawing a second white contour around the whole shape.
    float facing = saturate(dot(n, float2(-0.49, -0.872)));
    float gleam = pow(facing, 5);
    float rim = exp2(-depth / (0.66 * scale)) * (0.012 + 0.126 * gleam);
    float highlight = 0.014 * roll * roll * gleam;
    return float4(lerp(color, float3(0.95, 0.985, 1), saturate(rim + highlight)), 1);
}
