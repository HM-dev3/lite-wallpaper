use std::env;
use std::fs;
use std::path::PathBuf;
use windows::core::{PCSTR, s};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::ID3DBlob;

const SHADER_HLSL: &str = r#"
cbuffer Params : register(b0) {
    float4 src_rect;     // u_min, v_min, u_span, v_span
    float4 dst_rect;     // x_min, y_min, x_span, y_span
    float4 color_params; // brightness [-1,1], contrast [-1,1], saturation [-1,1], hue_rad
    float4 extra;        // sharpness [-1,1], texel_x, texel_y, fade_alpha [0,1]
    float4 mode;         // rot (0/1/2/3), bt601 (0/1), full_range (0/1), 0.0
};

struct VSIn {
    float2 pos : POSITION;
    float2 uv  : TEXCOORD0;
};

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

PSIn VS_QUAD(VSIn input) {
    PSIn output;
    output.pos = float4(input.pos, 0.0, 1.0);
    output.uv = input.uv;
    return output;
}

Texture2D tex_y : register(t0);
Texture2D tex_uv : register(t1);
Texture2D tex_bgra : register(t0);
Texture2D tex_prev : register(t2);
SamplerState samp : register(s0);

bool map_uv(float2 out_uv, out float2 src_uv) {
    float2 rel = (out_uv - dst_rect.xy) / dst_rect.zw;
    if (rel.x < 0.0 || rel.x > 1.0 || rel.y < 0.0 || rel.y > 1.0) {
        src_uv = float2(0.0, 0.0);
        return false;
    }
    float rot = mode.x;
    float2 r = rel;
    if (rot > 2.5) {
        r = float2(1.0 - rel.y, rel.x);
    } else if (rot > 1.5) {
        r = float2(1.0 - rel.x, 1.0 - rel.y);
    } else if (rot > 0.5) {
        r = float2(rel.y, 1.0 - rel.x);
    }
    src_uv = src_rect.xy + r * src_rect.zw;
    return true;
}

float3 yuv_to_rgb(float y_raw, float2 uv_raw) {
    bool bt601 = mode.y > 0.5;
    bool full = mode.z > 0.5;

    float y = full ? y_raw : ((y_raw - 16.0 / 255.0) * (255.0 / 219.0));
    float u = full ? (uv_raw.x - 128.0 / 255.0) : ((uv_raw.x - 128.0 / 255.0) * (255.0 / 224.0));
    float v = full ? (uv_raw.y - 128.0 / 255.0) : ((uv_raw.y - 128.0 / 255.0) * (255.0 / 224.0));

    float3 rgb;
    if (bt601) {
        rgb.r = y + 1.402000 * v;
        rgb.g = y - 0.344136 * u - 0.714136 * v;
        rgb.b = y + 1.772000 * u;
    } else {
        rgb.r = y + 1.574800 * v;
        rgb.g = y - 0.187324 * u - 0.468124 * v;
        rgb.b = y + 1.855600 * u;
    }
    return saturate(rgb);
}

float3 apply_visual(float3 rgb) {
    float brightness = color_params.x;
    float contrast = color_params.y;
    float saturation = color_params.z;
    float hue = color_params.w;

    float c_scale = (contrast >= 0.0) ? (1.0 + contrast * 1.5) : (1.0 + contrast * 0.75);
    rgb = (rgb - 0.5) * c_scale + 0.5 + brightness * 0.45;
    rgb = saturate(rgb);

    float lum = dot(rgb, float3(0.2126, 0.7152, 0.0722));
    rgb = lerp(float3(lum, lum, lum), rgb, max(0.0, 1.0 + saturation));

    if (abs(hue) > 1e-4) {
        float3 k = float3(0.57735027, 0.57735027, 0.57735027);
        float c = cos(hue);
        rgb = rgb * c + cross(k, rgb) * sin(hue) + k * dot(k, rgb) * (1.0 - c);
    }
    return saturate(rgb);
}

float4 PS_NV12_FAST(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float y = tex_y.Sample(samp, uv).r;
    float2 c = tex_uv.Sample(samp, uv).rg;
    return float4(yuv_to_rgb(y, c), 1.0);
}

float4 PS_NV12_VISUAL(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float y = tex_y.Sample(samp, uv).r;
    float2 c = tex_uv.Sample(samp, uv).rg;
    return float4(apply_visual(yuv_to_rgb(y, c)), 1.0);
}

float4 PS_NV12_SHARP(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float y = tex_y.Sample(samp, uv).r;
    float2 d = extra.yz;
    float2 uv_min = src_rect.xy + 0.5 * d;
    float2 uv_max = max(uv_min, src_rect.xy + src_rect.zw - 0.5 * d);
    float y_avg = 0.25 * (
        tex_y.Sample(samp, clamp(uv + float2(d.x, 0.0), uv_min, uv_max)).r +
        tex_y.Sample(samp, clamp(uv - float2(d.x, 0.0), uv_min, uv_max)).r +
        tex_y.Sample(samp, clamp(uv + float2(0.0, d.y), uv_min, uv_max)).r +
        tex_y.Sample(samp, clamp(uv - float2(0.0, d.y), uv_min, uv_max)).r
    );
    y = saturate(y + extra.x * 0.85 * (y - y_avg));
    float2 c = tex_uv.Sample(samp, clamp(uv, uv_min, uv_max)).rg;
    return float4(apply_visual(yuv_to_rgb(y, c)), 1.0);
}

float4 PS_BGRA_FAST(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    return float4(tex_bgra.Sample(samp, uv).rgb, 1.0);
}

float4 PS_BGRA_VISUAL(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float3 rgb = tex_bgra.Sample(samp, uv).rgb;
    return float4(apply_visual(rgb), 1.0);
}

float4 PS_BGRA_SHARP(PSIn input) : SV_TARGET {
    float2 uv;
    if (!map_uv(input.uv, uv)) {
        return float4(0.0, 0.0, 0.0, 1.0);
    }
    float3 rgb = tex_bgra.Sample(samp, uv).rgb;
    float3 w = float3(0.2126, 0.7152, 0.0722);
    float2 d = extra.yz;
    float2 uv_min = src_rect.xy + 0.5 * d;
    float2 uv_max = max(uv_min, src_rect.xy + src_rect.zw - 0.5 * d);
    float lum_c = dot(rgb, w);
    float lum_avg = 0.25 * (
        dot(tex_bgra.Sample(samp, clamp(uv + float2(d.x, 0.0), uv_min, uv_max)).rgb, w) +
        dot(tex_bgra.Sample(samp, clamp(uv - float2(d.x, 0.0), uv_min, uv_max)).rgb, w) +
        dot(tex_bgra.Sample(samp, clamp(uv + float2(0.0, d.y), uv_min, uv_max)).rgb, w) +
        dot(tex_bgra.Sample(samp, clamp(uv - float2(0.0, d.y), uv_min, uv_max)).rgb, w)
    );
    rgb = saturate(rgb + extra.x * 0.85 * (lum_c - lum_avg));
    return float4(apply_visual(rgb), 1.0);
}

float4 PS_NV12_CROSSFADE(PSIn input) : SV_TARGET {
    float3 next_rgb = float3(0.0, 0.0, 0.0);
    float2 uv;
    if (map_uv(input.uv, uv)) {
        float y = tex_y.Sample(samp, uv).r;
        float2 c = tex_uv.Sample(samp, uv).rg;
        next_rgb = apply_visual(yuv_to_rgb(y, c));
    }
    float3 prev_rgb = tex_prev.Sample(samp, input.uv).rgb;
    return float4(lerp(prev_rgb, next_rgb, saturate(extra.w)), 1.0);
}

float4 PS_BGRA_CROSSFADE(PSIn input) : SV_TARGET {
    float3 next_rgb = float3(0.0, 0.0, 0.0);
    float2 uv;
    if (map_uv(input.uv, uv)) {
        next_rgb = apply_visual(tex_bgra.Sample(samp, uv).rgb);
    }
    float3 prev_rgb = tex_prev.Sample(samp, input.uv).rgb;
    return float4(lerp(prev_rgb, next_rgb, saturate(extra.w)), 1.0);
}
"#;

fn compile_shader(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let res = unsafe {
        D3DCompile(
            SHADER_HLSL.as_ptr() as *const core::ffi::c_void,
            SHADER_HLSL.len(),
            s!("litewall_shaders.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(err) = res {
        let msg = errors
            .as_ref()
            .map(|blob| unsafe {
                let ptr = blob.GetBufferPointer() as *const u8;
                let len = blob.GetBufferSize();
                String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
            })
            .unwrap_or_default();
        panic!("D3DCompile failed for entry {:?}: {err} — {msg}", entry);
    }
    let blob = code.expect("compiled shader blob");
    unsafe {
        let ptr = blob.GetBufferPointer() as *const u8;
        let len = blob.GetBufferSize();
        std::slice::from_raw_parts(ptr, len).to_vec()
    }
}

fn format_bytes(name: &str, bytes: &[u8]) -> String {
    let mut out = format!("pub static {name}: &[u8] = &[\n");
    for chunk in bytes.chunks(16) {
        out.push_str("   ");
        for b in chunk {
            out.push_str(&format!(" 0x{b:02X},"));
        }
        out.push('\n');
    }
    out.push_str("];\n");
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let entries: [(&str, PCSTR, PCSTR); 9] = [
        ("VS_QUAD", s!("VS_QUAD"), s!("vs_4_0_level_9_1")),
        ("PS_NV12_FAST", s!("PS_NV12_FAST"), s!("ps_4_0")),
        ("PS_NV12_VISUAL", s!("PS_NV12_VISUAL"), s!("ps_4_0")),
        ("PS_NV12_SHARP", s!("PS_NV12_SHARP"), s!("ps_4_0")),
        ("PS_NV12_CROSSFADE", s!("PS_NV12_CROSSFADE"), s!("ps_4_0")),
        ("PS_BGRA_FAST", s!("PS_BGRA_FAST"), s!("ps_4_0_level_9_1")),
        ("PS_BGRA_VISUAL", s!("PS_BGRA_VISUAL"), s!("ps_4_0_level_9_3")),
        ("PS_BGRA_SHARP", s!("PS_BGRA_SHARP"), s!("ps_4_0_level_9_3")),
        ("PS_BGRA_CROSSFADE", s!("PS_BGRA_CROSSFADE"), s!("ps_4_0_level_9_3")),
    ];
    let mut generated = String::from("// Auto-generated precompiled D3D11 bytecode.\n");
    for (name, entry, target) in entries {
        let bytecode = compile_shader(entry, target);
        generated.push_str(&format_bytes(name, &bytecode));
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("shaders.rs"), generated).expect("write shaders.rs");
}
