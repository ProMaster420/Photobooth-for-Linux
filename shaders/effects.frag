#ifdef GL_ES
// 16-bit floats cannot hold a running clock precisely, which makes animation step.
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
#endif
varying vec2 v_texcoord;
uniform sampler2D tex;
uniform float width;
uniform float height;
uniform int effect;
uniform float amount;
uniform float ox, oy; // where the distortion is centred; dragged with the mouse
uniform float time;
// Warped faces are limited by GPU uniform space; hearts and birds are drawn elsewhere and are not.
#define MAX_PEOPLE 32
uniform float count;
uniform float people[416]; // 13 values each
float lx, ly, ex, ey, nx, ny, mx, my, cx, cy, fw, fh, roll; // the person being worked on
#define LOAD(i) lx = people[i*13]; ly = people[i*13+1]; ex = people[i*13+2]; ey = people[i*13+3]; \
    nx = people[i*13+4]; ny = people[i*13+5]; mx = people[i*13+6]; my = people[i*13+7]; cx = people[i*13+8]; \
    cy = people[i*13+9]; fw = people[i*13+10]; fh = people[i*13+11]; roll = people[i*13+12];

vec2 px;
vec3 at(vec2 p) { return texture2D(tex, clamp(p, 0.001, 0.999)).rgb; }
float luma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
float edge(vec2 p) {
    float x = luma(at(p + vec2(px.x, 0.0))) - luma(at(p - vec2(px.x, 0.0)));
    float y = luma(at(p + vec2(0.0, px.y))) - luma(at(p - vec2(0.0, px.y)));
    return length(vec2(x, y));
}
vec3 blur(vec2 p, float r) {
    vec3 sum = vec3(0.0);
    for (int i = -2; i <= 2; i++)
        for (int j = -2; j <= 2; j++) sum += at(p + vec2(float(i), float(j)) * px * r);
    return sum / 25.0;
}
vec3 heat(float t) {
    vec3 c = mix(vec3(0.0, 0.0, 0.35), vec3(0.55, 0.0, 0.65), smoothstep(0.0, 0.25, t));
    c = mix(c, vec3(1.0, 0.1, 0.1), smoothstep(0.25, 0.5, t));
    c = mix(c, vec3(1.0, 0.85, 0.0), smoothstep(0.5, 0.75, t));
    return mix(c, vec3(1.0, 1.0, 0.85), smoothstep(0.75, 1.0, t));
}
/* Distortions work in square coordinates so they stay round at any resolution. */
vec2 warp(vec2 uv) {
    if (effect == 13) return vec2(uv.x > ox ? 2.0 * ox - uv.x : uv.x, uv.y);
    float aspect = width / height;
    vec2 d = (uv - vec2(ox, oy)) * vec2(aspect, 1.0);
    float r = length(d);
    float core = 1.0 - smoothstep(0.0, 0.5, r);
    if (effect == 9) d *= 1.0 - 0.65 * amount * core;
    if (effect == 10) d *= 1.0 + 1.4 * amount * core;
    if (effect == 11) {
        float a = 4.5 * amount * core * core;
        d = mat2(cos(a), sin(a), -sin(a), cos(a)) * d;
    }
    if (effect == 12) d.x *= 1.0 + 1.1 * amount * (1.0 - smoothstep(0.0, 0.5, abs(d.y)));
    if (effect == 14) {
        float rim = mix(0.55, 0.18, amount);
        if (r > rim) d *= rim / r;
    }
    if (effect == 15) d *= (1.0 + 1.8 * amount * r * r) / (1.0 + 0.7 * amount);
    if (effect == 16) d *= vec2(1.0 - 0.65 * amount * (1.0 - smoothstep(0.0, 0.65, abs(d.x))), 1.0);
    return d / vec2(aspect, 1.0) + vec2(ox, oy);
}
/* Face effects work in the head's own frame: origin at its centre, y down, units of frame height. */
vec2 local(vec2 uv) {
    vec2 d = (uv - vec2(cx, cy)) * vec2(width / height, 1.0);
    return mat2(cos(roll), -sin(roll), sin(roll), cos(roll)) * d;
}
vec2 unlocal(vec2 q) {
    vec2 d = mat2(cos(roll), sin(roll), -sin(roll), cos(roll)) * q;
    return d / vec2(width / height, 1.0) + vec2(cx, cy);
}
/* k > 0 magnifies around c, k < 0 shrinks */
vec2 lens(vec2 q, vec2 c, float radius, float k) {
    vec2 d = q - c;
    float f = 1.0 - smoothstep(0.0, radius, length(d));
    return c + d * (1.0 - k * f);
}
float inside(vec2 q) { return 1.0 - smoothstep(0.8, 1.15, length(q / vec2(fw, fh))); }
vec2 faceWarp(vec2 q) {
    vec2 l = local(vec2(lx, ly)), r = local(vec2(ex, ey)), n = local(vec2(nx, ny)), m = local(vec2(mx, my));
    if (effect == 19) {
        q = lens(lens(q, l, fw * 0.55, 0.62), r, fw * 0.55, 0.62);
        vec2 d = q - m;
        q.x = m.x + d.x * (1.0 - 0.45 * (1.0 - smoothstep(0.0, fw, length(d))));
    }
    if (effect == 20) {
        q = lens(lens(q, vec2(-fw * 0.55, n.y + fh * 0.12), fw * 0.75, 0.55), vec2(fw * 0.55, n.y + fh * 0.12), fw * 0.75, 0.55);
        q = lens(lens(q, l, fw * 0.42, -0.6), r, fw * 0.42, -0.6); // small eyes
    }
    if (effect == 21) {
        vec2 d = q - n;
        float f = 1.0 - smoothstep(0.0, fw * 0.7, length(d));
        float a = 4.0 * f * f;
        q = n + mat2(cos(a), sin(a), -sin(a), cos(a)) * d;
    }
    if (effect == 22) q = lens(lens(q, l, fw * 0.55, 0.68), r, fw * 0.55, 0.68);
    if (effect == 23) {
        vec2 u = q / vec2(fw, fh);
        float box = max(abs(u.x), abs(u.y));
        float squared = box / max(length(u), 0.001);
        q *= mix(squared * 0.95, 1.0, smoothstep(1.0, 1.5, box));
    }
    if (effect == 24) {
        q = lens(q, vec2(0.0, -fh * 0.75), fw * 1.4, 0.45);
        q = lens(lens(q, l, fw * 0.6, 0.6), r, fw * 0.6, 0.6);
        q = lens(q, m, fw * 0.55, -0.7);
        q.x *= 1.0 + 0.45 * smoothstep(n.y, fh, q.y) * (1.0 - smoothstep(fw, fw * 2.6, abs(q.x))) * (1.0 - smoothstep(fh, fh * 1.7, q.y));
    }
    return q;
}
/* Head-local coordinate transform. q is centred on the detected face,
   aspect-corrected, and rotated so +x follows the eye line and +y points down. */
void main() {
    px = vec2(height / width, 1.0) / 480.0;
    vec2 uv = v_texcoord;
    if (effect >= 9 && effect <= 16) uv = warp(uv);
    if (effect >= 19) {
        for (int i = 0; i < MAX_PEOPLE; i++) {
            if (float(i) >= count) break;
            LOAD(i)
            vec2 q = local(uv);
            if (length(q / vec2(fw, fh)) < 3.5) uv = unlocal(faceWarp(q));
        }
    }
    vec3 c = at(uv);
    float l = luma(c);
    if (effect == 1) c = vec3(l * 1.12 + 0.07, l * 0.9 + 0.03, l * 0.65);
    if (effect == 2) c = vec3(smoothstep(0.04, 0.94, l));
    if (effect == 3) c = heat(luma(blur(uv, 2.0)));
    if (effect == 4) c = pow(vec3(1.0 - l), vec3(1.7)) * vec3(0.75, 0.95, 1.15);
    if (effect == 5) {
        vec3 flat_ = floor(mix(vec3(l), c, 1.5) * 4.0 + 0.5) / 4.0;
        c = flat_ * (1.0 - smoothstep(0.1, 0.25, edge(uv)));
    }
    if (effect == 6) {
        float stroke = clamp(edge(uv) * 6.0, 0.0, 1.0);
        float hatch = step(0.5, fract((uv.x * width / height + uv.y) * 90.0));
        vec3 paper = mix(vec3(0.98, 0.96, 0.92), c, 0.3 + 0.35 * hatch * (1.0 - l));
        c = mix(paper, c * 0.6, stroke);
    }
    if (effect == 7) c = 1.0 - (1.0 - c * 1.05) * (1.0 - blur(uv, 5.0) * 0.65);
    if (effect == 8) {
        c.r = at(uv + px * 2.0).r;
        c = (mix(vec3(luma(c)), c, 1.45) - 0.5) * 1.2 + 0.52;
        c *= vec3(1.06, 1.0, 0.9) * (1.0 - smoothstep(0.3, 0.8, length(v_texcoord - 0.5)) * 0.85);
    }
    if (effect == 19 || effect == 24) {
        for (int i = 0; i < MAX_PEOPLE; i++) {
            if (float(i) >= count) break;
            LOAD(i)
            float here = inside(local(v_texcoord));
            if (effect == 19) c = mix(c, c * vec3(0.55, 1.15, 0.4), here);
            else c = mix(c, vec3(luma(c)) * vec3(0.8, 1.1, 0.95), here * 0.85);
        }
    }
    gl_FragColor = vec4(c, 1.0);
}
