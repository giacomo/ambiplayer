// Video-Rechteck im Hauptfenster und Ambilight auf den übrigen Bildschirmen.

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

// ---------------------------------------------------------------- Video

struct VideoOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_video(@builtin(vertex_index) i: u32) -> VideoOut {
    // Der Viewport entspricht dem Bildrechteck, also füllt das Viereck ihn ganz.
    let uv = vec2f(f32(i & 1u), f32(i >> 1u));
    var out: VideoOut;
    out.pos = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@fragment
fn fs_video(in: VideoOut) -> @location(0) vec4f {
    return vec4f(textureSample(tex, samp, in.uv).rgb, 1.0);
}

// ---------------------------------------------------------------- Ambilight

struct Ambient {
    origin: vec2f,   // linke obere Ecke dieses Bildschirms auf dem Desktop
    size: vec2f,
    src_min: vec2f,  // leuchtendes Bild auf dem Desktop
    src_max: vec2f,
    gap: f32,        // Abstand dieses Bildschirms zum Bild
    reach: f32,      // wie weit der Schein in den Bildschirm ragt
    strength: f32,
    fade: f32,
    digit: u32,      // Nummer in der Bildschirmmitte, 0 = keine
    scale: vec2f,    // nur für das verteilte Bild: Einheiten je Pixel
    warp: vec4f,     // nur Panorama: Bildmitte, links, rechts, an/aus
    crop: vec4f,     // gezeigter Teil des Videobilds: links, oben, rechts, unten
    frame: vec4f,    // nur Cinema Mode: ganzes Videobild (x, y, Breite, Höhe)
}

@group(1) @binding(0) var<uniform> amb: Ambient;

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

fn in_box(p: vec2f, center: vec2f, half_size: vec2f) -> bool {
    return all(abs(p - center) <= half_size);
}

// Ziffer im Stil einer Siebensegmentanzeige, mittig auf dem Bildschirm.
fn in_digit(p: vec2f, digit: u32, height: f32) -> bool {
    var masks = array<u32, 10>(0x3fu, 0x06u, 0x5bu, 0x4fu, 0x66u, 0x6du, 0x7du, 0x07u, 0x7fu, 0x6fu);
    let mask = masks[digit % 10u];
    let h = height * 0.5;
    let w = height * 0.28;
    let t = height * 0.055;
    // Die „1“ besteht nur aus der rechten Seite: zur Mitte rücken.
    let q = vec2f(p.x + select(0.0, w, digit == 1u), p.y);
    let across = vec2f(w + t, t);
    let upright = vec2f(t, h * 0.5 + t);
    return ((mask & 0x01u) != 0u && in_box(q, vec2f(0.0, -h), across))
        || ((mask & 0x02u) != 0u && in_box(q, vec2f(w, -h * 0.5), upright))
        || ((mask & 0x04u) != 0u && in_box(q, vec2f(w, h * 0.5), upright))
        || ((mask & 0x08u) != 0u && in_box(q, vec2f(0.0, h), across))
        || ((mask & 0x10u) != 0u && in_box(q, vec2f(-w, h * 0.5), upright))
        || ((mask & 0x20u) != 0u && in_box(q, vec2f(-w, -h * 0.5), upright))
        || ((mask & 0x40u) != 0u && in_box(q, vec2f(0.0, 0.0), across));
}

@fragment
fn fs_ambient(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    if amb.digit > 0u && in_digit(pos.xy - amb.size * 0.5, amb.digit, amb.size.y * 0.45) {
        return vec4f(0.85, 0.85, 0.85, 1.0);
    }

    return vec4f(glow(pos.xy, amb.strength, true), 1.0);
}

// Schein, der vom Bild (src_min..src_max) auf diese Stelle fällt.
// Ohne `fading` leuchtet die Stelle überall gleich stark.
fn glow(at: vec2f, strength: f32, fading: bool) -> vec3f {
    let p = amb.origin + at;
    let q = clamp(p, amb.src_min, amb.src_max);
    let delta = p - q;
    let dist = length(delta);

    let x = clamp(max(dist - amb.gap, 0.0) / amb.reach, 0.0, 1.0);
    let falloff = select(1.0, pow(1.0 - x, 2.4), fading);
    if falloff <= 0.0 {
        return vec3f(0.0);
    }

    // Die Farbe kommt aus einem groben, bereits weichen Lichtfeld (siehe ambient.rs).
    var color = textureSampleLevel(tex, samp, at / amb.size, 0.0).rgb;

    // Etwas kräftiger als das Original, wie bei LED-Ambilight.
    let luma = dot(color, vec3f(0.2126, 0.7152, 0.0722));
    color = max(mix(vec3f(luma), color, 1.3), vec3f(0.0));

    let lit = color * falloff * strength * amb.fade;
    let noise = (hash(at) - 0.5) / 255.0;  // gegen Farbstufen im Verlauf
    return lit + noise;
}

// ---------------------------------------------------------------- Cinema Mode

// Dunkle Flächen in Logos, die das Licht frei lässt, und das Videobild selbst.
@group(2) @binding(0) var mask: texture_2d<f32>;
@group(2) @binding(1) var mask_samp: sampler;
@group(3) @binding(0) var video: texture_2d<f32>;
@group(3) @binding(1) var video_samp: sampler;

// So weit reicht das Licht ins Bild: Sender laufen an der Kante oft über ein paar Pixel dunkel aus.
const EDGE: f32 = 8.0;

// Licht in den schwarzen Balken des Videobildschirms, über das fertige Video gelegt.
// Je Seite (links, oben, rechts, unten) sagt `warp`, wie weit der Balken leuchten darf, und
// `crop`, wie hell der dort anschließende Bildschirm ist (0 = keiner).
@fragment
fn fs_cinema(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let near = amb.src_min + select(vec2f(0.0), vec2f(EDGE), amb.src_min > vec2f(1.0));
    let far = amb.src_max - select(vec2f(0.0), vec2f(EDGE), amb.src_max < amb.size - 1.0);
    let before = pos.xy < near;
    let after = pos.xy > far;
    if !any(before) && !any(after) {
        discard;
    }
    var lit = 1.0;
    var next = 0.0;
    if before.x { lit = min(lit, amb.warp.x); next = max(next, amb.crop.x); }
    if before.y { lit = min(lit, amb.warp.y); next = max(next, amb.crop.y); }
    if after.x { lit = min(lit, amb.warp.z); next = max(next, amb.crop.z); }
    if after.y { lit = min(lit, amb.warp.w); next = max(next, amb.crop.w); }
    // Zu einem beleuchteten Bildschirm läuft das Licht durch, sonst zum Rand hin aus.
    let alone = next == 0.0;
    let uv = (pos.xy - amb.frame.xy) / amb.frame.zw;
    var own = vec3f(0.0);
    var hole = 0.0;
    if all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0)) {
        own = textureSampleLevel(video, video_samp, uv, 0.0).rgb;
        hole = textureSampleLevel(mask, mask_samp, uv, 0.0).r;
    }
    let light = glow(pos.xy, select(next, amb.strength, alone), alone) * lit * (1.0 - hole);
    let bright = max(own.r, max(own.g, own.b));
    // Auffüllen, was dunkler ist als das Licht. Gerechnet wird mit der Helligkeit, nicht je
    // Farbkanal, sonst würde aus einem roten Logo ein rosa Streifen.
    let level = max(light.r, max(light.g, light.b));
    let fill = light * clamp(1.0 - bright / max(level, 0.001), 0.0, 1.0);
    // Im Bild wird nur aufgefüllt.
    if all(pos.xy >= amb.src_min) && all(pos.xy <= amb.src_max) {
        // Ragt etwas Helles aus dem Balken hier herein, bleibt es unberührt.
        var outer = pos.xy;
        outer = select(outer, amb.src_min - 3.0, before);
        outer = select(outer, amb.src_max + 3.0, after);
        // Auch daneben nachsehen: die dunkle Spitze eines Logos liegt zwischen zwei hellen Teilen.
        // Eine Seite allein genügt nicht, sonst bliebe neben jedem Logo ein dunkler Strich.
        let along = select(vec2f(8.0, 0.0), vec2f(0.0, 8.0), before.x || after.x);
        var near_by: array<f32, 5>;
        for (var k = 0; k < 5; k++) {
            let source = (outer + along * f32(k - 2) - amb.frame.xy) / amb.frame.zw;
            let c = textureSampleLevel(video, video_samp, source, 0.0).rgb;
            near_by[k] = max(c.r, max(c.g, c.b));
        }
        let sides = min(max(near_by[0], near_by[1]), max(near_by[3], near_by[4]));
        let crossing = max(near_by[2], sides);
        let whole = 1.0 - smoothstep(0.1, 0.4, crossing);
        return vec4f(fill * whole, 1.0);
    }
    // Im Balken: Fast Schwarzes wird ebenso aufgefüllt (sonst stünden Kompressionsreste als
    // Streifen da). Bei Logos kommt umso weniger Licht dazu, je heller sie sind, so bleiben
    // ihre Ränder weich.
    let cover = clamp((bright - 0.06) / 0.65, 0.0, 1.0);
    return vec4f(mix(fill, light * (1.0 - cover), smoothstep(0.12, 0.35, bright)), 1.0);
}

// ---------------------------------------------------------------- Verteiltes Bild

// Jeder Bildschirm zeigt den Teil des Bilds (src_min..src_max), vor dem er steht.
@fragment
fn fs_wall(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = amb.origin + pos.xy * amb.scale;
    var uv = (p - amb.src_min) / (amb.src_max - amb.src_min);
    if amb.warp.w > 0.0 {
        // Panorama: von der Mitte aus immer schneller gestreckt, die Ränder bleiben Ränder.
        let center = amb.warp.x;
        let right = p.x >= center;
        let t = (p.x - center) / select(center - amb.src_min.x, amb.src_max.x - center, right);
        let f = select(amb.warp.y, amb.warp.z, right);
        let a = abs(t);
        uv.x = 0.5 + 0.5 * sign(t) * (f * a - (f - 1.0) * a * a);
    }
    // Eine halbe Bildzeile Abstand zum Rand, damit die Balken nicht mit einfließen.
    let half_texel = 0.5 / vec2f(textureDimensions(tex));
    let at = clamp(mix(amb.crop.xy, amb.crop.zw, uv), amb.crop.xy + half_texel, amb.crop.zw - half_texel);
    let color = textureSampleLevel(tex, samp, at, 0.0).rgb;
    let inside = all(uv >= vec2f(0.0)) && all(uv <= vec2f(1.0));
    return vec4f(select(vec3f(0.0), color * amb.fade, inside), 1.0);
}
