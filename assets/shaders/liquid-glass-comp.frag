// Hyprlume Liquid Glass compositor fragment shader (GLES 3.0 / Smithay GlesRenderer).
//
// Applied by `hyprlume-comp` behind `wlr-layer-shell` surfaces matching the
// `glass` layer-rule (`hyprlume-bar`, `hyprlume-sheet`, `hyprlume-osd`,
// `hyprlume-popup`, `hyprlume-auth`). Samples the blurred live scene backdrop
// with SDF rounded-rect edge lensing, Caldera petrol tinting, and a top-edge
// specular rim highlight.
#version 300 es
precision mediump float;

in vec2 v_coords;
out vec4 frag_color;

uniform sampler2D u_backdrop_blur;   // Dual-Kawase blurred live framebuffer
uniform vec2 u_surface_size;         // Logical surface size in px
uniform float u_corner_radius;       // Rounded corner radius in px
uniform float u_refraction;          // Edge lensing displacement in px (0 = flat blur)
uniform float u_specular;            // Top-edge specular rim intensity [0.0..1.0]
uniform vec4 u_tint_top;             // Caldera upper glass tint (#1b2e2e)
uniform vec4 u_tint_bottom;          // Caldera lower glass tint (#101f20)
uniform vec3 u_accent_copper;        // Warm copper highlight (#f3a56e)

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 pixel = v_coords * u_surface_size;
    vec2 half_size = u_surface_size * 0.5;
    vec2 centered = pixel - half_size;
    float radius = min(u_corner_radius, min(half_size.x, half_size.y));

    float dist = sd_rounded_box(centered, half_size, radius);
    float mask = 1.0 - smoothstep(-0.75, 0.75, dist);
    if (mask <= 0.001) {
        discard;
    }

    // Edge-weighted refractive displacement for macOS-like Liquid Glass bevel.
    float bevel_zone = smoothstep(-22.0, -1.0, dist);
    vec2 normal = normalize(centered + vec2(0.0001));
    vec2 uv_offset = (normal * u_refraction * bevel_zone) / max(u_surface_size, vec2(1.0));
    vec2 sample_uv = clamp(v_coords - uv_offset, vec2(0.001), vec2(0.999));

    // Subtle chromatic dispersion along the outer bevel.
    vec2 disp = uv_offset * 0.14;
    float r_ch = texture(u_backdrop_blur, clamp(sample_uv + disp, 0.001, 0.999)).r;
    float g_ch = texture(u_backdrop_blur, sample_uv).g;
    float b_ch = texture(u_backdrop_blur, clamp(sample_uv - disp, 0.001, 0.999)).b;
    vec3 backdrop = vec3(r_ch, g_ch, b_ch);

    // Luminance-adaptive tinting: darken slightly over very bright windows for legibility.
    float luma = dot(backdrop, vec3(0.2126, 0.7152, 0.0722));
    vec4 tint = mix(u_tint_top, u_tint_bottom, clamp(v_coords.y, 0.0, 1.0));
    float adaptive_alpha = clamp(tint.a + luma * 0.14, 0.0, 0.96);
    vec3 glass = mix(backdrop, tint.rgb, adaptive_alpha);

    // Crisp Fresnel rim + directional top-edge specular sheen.
    float rim = smoothstep(-2.0, -0.5, dist) * (1.0 - smoothstep(-0.5, 0.75, dist));
    float top_sheen = (1.0 - smoothstep(0.0, 0.22, v_coords.y)) * smoothstep(-3.0, -0.5, dist);
    vec3 rim_color = mix(vec3(0.96, 0.93, 0.85), u_accent_copper, 0.25);
    glass += rim_color * (rim * 0.16 + top_sheen * 0.24 * u_specular);

    frag_color = vec4(glass, mask);
}
