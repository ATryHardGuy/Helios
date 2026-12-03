struct CameraUniforms {
    eye_pos: vec3<f32>,
    fov_y_rad: f32,
    forward: vec3<f32>,
    aspect: f32,
    right: vec3<f32>,
    _pad0: f32,
    up: vec3<f32>,
    _pad1: f32,
    sun_dir: vec3<f32>,
    sphere_radius: f32,
};

struct BodyGpu {
    pos_radius: vec4<f32>,
    params: vec4<f32>,
};

const MAX_BODIES: u32 = 10u;

struct SceneUniforms {
    bodies: array<BodyGpu, 10>,
    sun_pos: vec3<f32>,
    body_count: u32,
    earth_rotation_rad: f32,
    cloud_rotation_rad: f32,
    time_sec: f32,
    atmosphere_steps: u32,
    orrery_blend: f32,
    marker_lat_rad: f32,
    marker_lon_rad: f32,
    focused_body_code: f32,
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;
@group(0) @binding(1) var<uniform> scene: SceneUniforms;

@group(0) @binding(0) var offscreen_tex: texture_2d<f32>;
@group(0) @binding(1) var offscreen_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vid];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = p * 0.5 + vec2<f32>(0.5, 0.5);
    return out;
}

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(443.897, 441.423, 437.195));
    q += dot(q, q.yzx + 19.19);
    return fract((q.x + q.y) * q.z);
}

fn quintic(t: vec3<f32>) -> vec3<f32> {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn vnoise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = quintic(f);

    let n000 = hash31(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));

    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);

    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn fbm5(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    var norm = 0.0;
    for (var i: u32 = 0u; i < 5u; i = i + 1u) {
        sum += amp * vnoise3(p);
        norm += amp;
        p = p * 2.06 + vec3<f32>(19.3, 11.7, 7.1);
        amp *= 0.5;
    }
    return sum / max(norm, 1e-4);
}

fn ridged4(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    var norm = 0.0;
    for (var i: u32 = 0u; i < 4u; i = i + 1u) {
        var r = 1.0 - abs(vnoise3(p) * 2.0 - 1.0);
        r = r * r;
        sum += r * amp;
        norm += amp;
        p = p * 2.12 + vec3<f32>(5.7, 17.3, 9.2);
        amp *= 0.5;
    }
    return sum / max(norm, 1e-4);
}

fn rotate_y(p: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec3<f32>(c * p.x + s * p.z, p.y, -s * p.x + c * p.z);
}

fn starfield(rd: vec3<f32>) -> vec3<f32> {
    let dir = normalize(rd);
    var col = vec3<f32>(0.0);

    let p1 = dir * 340.0;
    let c1 = floor(p1);
    let f1 = fract(p1) - vec3<f32>(0.5);
    let rnd1 = hash31(c1);
    if (rnd1 > 0.9915) {
        let j1 = vec3<f32>(
            hash31(c1 + vec3<f32>(3.1, 1.2, 5.4)),
            hash31(c1 + vec3<f32>(7.7, 2.8, 9.1)),
            hash31(c1 + vec3<f32>(4.3, 8.6, 2.5))
        ) - vec3<f32>(0.5);
        let d = length(f1 - j1 * 0.4);
        let core = smoothstep(0.13, 0.004, d);
        let mag = smoothstep(0.9915, 0.9996, rnd1);
        let tint = mix(
            vec3<f32>(0.68, 0.84, 1.0),
            vec3<f32>(1.0, 0.85, 0.62),
            fract(rnd1 * 137.0)
        );
        col += tint * core * (0.55 + 1.75 * mag);
    }

    let p2 = dir * 160.0;
    let c2 = floor(p2);
    let f2 = fract(p2) - vec3<f32>(0.5);
    let rnd2 = hash31(c2 + vec3<f32>(53.0, 19.0, 31.0));
    if (rnd2 > 0.9958) {
        let delta = f2 - vec3<f32>(
            hash31(c2 + vec3<f32>(8.2, 4.1, 1.7)) - 0.5,
            hash31(c2 + vec3<f32>(2.9, 6.4, 5.3)) - 0.5,
            hash31(c2 + vec3<f32>(9.1, 3.5, 7.8)) - 0.5
        ) * 0.3;
        let d = length(delta);
        let core = smoothstep(0.16, 0.008, d);
        let cross = exp(-abs(delta.x) * 32.0) * exp(-abs(delta.y) * 6.5)
                  + exp(-abs(delta.y) * 32.0) * exp(-abs(delta.x) * 6.5);
        let tint = mix(
            vec3<f32>(0.65, 0.82, 1.0),
            vec3<f32>(1.0, 0.92, 0.76),
            fract(rnd2 * 89.0)
        );
        col += tint * (core * 1.65 + cross * 0.24);
    }

    let band_coord = dir.y * 0.84 + dir.x * 0.36 - dir.z * 0.14;
    let band = exp(-band_coord * band_coord * 14.0);
    let smooth_wave = 0.5 + 0.5 * sin(dir.x * 4.5 + dir.z * 3.2) * cos(dir.y * 5.0 - dir.x * 2.1);
    col += vec3<f32>(0.022, 0.038, 0.072) * band * (0.45 + 0.55 * smooth_wave);

    return col;
}

fn orrery_orbit_rings(ro: vec3<f32>, rd: vec3<f32>) -> vec3<f32> {
    if (scene.orrery_blend <= 0.02 || abs(rd.y) < 1e-4) {
        return vec3<f32>(0.0);
    }
    let t = -ro.y / rd.y;
    if (t <= 0.0 || t > 280.0) {
        return vec3<f32>(0.0);
    }
    let hit = ro + rd * t;
    let r = length(hit.xz);

    var radii = array<f32, 8>(
        pow(0.387, 0.68) * 6.4,
        pow(0.723, 0.68) * 6.4,
        pow(1.000, 0.68) * 6.4,
        pow(1.524, 0.68) * 6.4,
        pow(5.203, 0.68) * 6.4,
        pow(9.537, 0.68) * 6.4,
        pow(19.19, 0.68) * 6.4,
        pow(30.07, 0.68) * 6.4,
    );

    let fade = smoothstep(280.0, 18.0, t) * scene.orrery_blend;
    var ring_glow = 0.0;
    for (var i: u32 = 0u; i < 8u; i = i + 1u) {
        let d = abs(r - radii[i]);
        let width = max(0.014, t * 0.00032);
        ring_glow += exp(-(d * d) / (width * width)) * 0.42;
    }

    let focused_code = u32(round(max(scene.focused_body_code, 0.0)));
    if (focused_code >= 1u && focused_code <= 9u) {
        let idx = select(focused_code - 1u, 2u, focused_code == 9u);
        let fd = abs(r - radii[idx]);
        let fwidth = max(0.024, t * 0.00055);
        ring_glow += exp(-(fd * fd) / (fwidth * fwidth)) * 0.60;
    }

    return vec3<f32>(0.42, 0.68, 0.98) * ring_glow * fade;
}

fn ray_sphere_hit(ro: vec3<f32>, rd: vec3<f32>, center: vec3<f32>, radius: f32) -> f32 {
    let oc = ro - center;
    let b = dot(oc, rd);
    let c = dot(oc, oc) - radius * radius;
    let disc = b * b - c;
    if (disc < 0.0) {
        return -1.0;
    }
    let sq = sqrt(disc);
    let t0 = -b - sq;
    if (t0 > 0.001) {
        return t0;
    }
    let t1 = -b + sq;
    if (t1 > 0.001) {
        return t1;
    }
    return -1.0;
}

fn body_shadow_factor(hit_pos: vec3<f32>, light_dir: vec3<f32>, self_idx: i32) -> f32 {
    let to_sun = scene.sun_pos - hit_pos;
    let sun_dist = length(to_sun);
    if (sun_dist <= 1e-4) {
        return 1.0;
    }
    let shadow_dir = to_sun / sun_dist;
    let origin = hit_pos + shadow_dir * 0.015;
    let count = min(scene.body_count, MAX_BODIES);
    var visibility = 1.0;

    for (var i: u32 = 0u; i < count; i = i + 1u) {
        if (i32(i) == self_idx) {
            continue;
        }
        let b = scene.bodies[i];
        let type_code = u32(round(b.params.z));
        if (type_code == 0u) {
            continue;
        }
        let c = b.pos_radius.xyz;
        let r = max(b.pos_radius.w, 1e-4);
        let oc = c - origin;
        let proj = dot(oc, shadow_dir);
        if (proj > 0.0 && proj < sun_dist) {
            let perp_dist = length(oc - shadow_dir * proj);
            let cone_spread = r * 0.22 * (1.0 + proj / max(sun_dist, 1.0));
            let inner_r = max(r - cone_spread * 0.5, 0.0);
            let outer_r = r + cone_spread;
            if (perp_dist < outer_r) {
                let factor = smoothstep(inner_r, outer_r, perp_dist);
                visibility = min(visibility, mix(0.14, 1.0, factor));
            }
        }
    }
    return visibility;
}

fn ray_ring_plane_hit(ro: vec3<f32>, rd: vec3<f32>, center: vec3<f32>, radius: f32, tilt_rad: f32) -> f32 {
    let normal = normalize(vec3<f32>(sin(tilt_rad) * 0.35, cos(tilt_rad), sin(tilt_rad) * 0.15));
    let denom = dot(rd, normal);
    if (abs(denom) < 1e-4) {
        return -1.0;
    }
    let t = dot(center - ro, normal) / denom;
    if (t <= 0.001) {
        return -1.0;
    }
    let hit = ro + rd * t;
    let r_rel = length(hit - center) / max(radius, 1e-4);
    if (r_rel < 1.26 || r_rel > 2.38) {
        return -1.0;
    }
    return t;
}

fn height_fast(type_code: u32, local_n: vec3<f32>) -> f32 {
    if (type_code == 3u) {
        let warp = vec3<f32>(
            vnoise3(local_n * 2.5 + vec3<f32>(1.3, 0.0, 4.1)),
            vnoise3(local_n * 2.5 + vec3<f32>(5.2, 2.7, 1.9)),
            vnoise3(local_n * 2.5 + vec3<f32>(8.4, 6.1, 3.3))
        ) - vec3<f32>(0.5);
        let cont = fbm5(local_n * 3.0 + warp * 0.58);
        let ridge = ridged4(local_n * 8.0 + warp * 0.35);
        let mtn = smoothstep(0.50, 0.62, cont) * ridge * 0.22;
        return cont * 0.78 + mtn;
    }
    return ridged4(local_n * 6.5) * 0.55 + fbm5(local_n * 12.0) * 0.45;
}

fn bump_normal_fast(type_code: u32, local_n: vec3<f32>, world_n: vec3<f32>, h_center: f32, strength: f32) -> vec3<f32> {
    let eps = 0.0055;
    let ref_up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(local_n.y) > 0.9);
    let t1 = normalize(cross(local_n, ref_up));
    let t2 = cross(local_n, t1);

    let hx = height_fast(type_code, normalize(local_n + t1 * eps));
    let hy = height_fast(type_code, normalize(local_n + t2 * eps));

    let w_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(world_n.y) > 0.9);
    let wt1 = normalize(cross(world_n, w_ref));
    let wt2 = cross(world_n, wt1);

    return normalize(world_n - (wt1 * ((hx - h_center) / eps) + wt2 * ((hy - h_center) / eps)) * strength);
}

fn earth_cloud_density(cloud_local: vec3<f32>) -> f32 {
    let swirl = vnoise3(cloud_local * 3.4 + vec3<f32>(scene.time_sec * 0.006, 0.0, 1.4));
    let macro_c = fbm5(cloud_local * 3.2 + vec3<f32>(swirl * 1.1, -swirl * 0.6, 2.1));
    let fine_c = ridged4(cloud_local * 8.0 + vec3<f32>(swirl * 1.4));
    return smoothstep(0.54, 0.78, macro_c * 0.65 + fine_c * 0.40);
}

fn shade_body(
    type_code: u32,
    local_n: vec3<f32>,
    world_n: vec3<f32>,
    light_dir: vec3<f32>,
    view_dir: vec3<f32>,
    shadow_vis: f32
) -> vec3<f32> {
    let ndotv = clamp(dot(world_n, view_dir), 0.0, 1.0);
    let ndotl_raw = dot(world_n, light_dir);
    let fresnel = pow(1.0 - ndotv, 4.0);
    let use_bump = scene.atmosphere_steps > 0u;

    if (type_code == 0u) {
        let gran = ridged4(local_n * 10.5 + vec3<f32>(scene.time_sec * 0.06));
        let cells = fbm5(local_n * 18.0 - vec3<f32>(scene.time_sec * 0.04));
        let limb = pow(ndotv, 0.42);
        let hot = vec3<f32>(1.0, 0.97, 0.84);
        let mid = vec3<f32>(1.0, 0.66, 0.18);
        let dark = vec3<f32>(0.78, 0.20, 0.03);
        let surf = mix(mid, hot, clamp(gran * 0.65 + cells * 0.45, 0.0, 1.0));
        let photosphere = mix(dark * 0.8, surf, limb) * (1.85 + 0.48 * gran);
        let limb_corona = vec3<f32>(1.0, 0.58, 0.16) * pow(1.0 - ndotv, 2.2) * 1.2;
        return photosphere + limb_corona;
    }

    if (type_code == 3u) {
        let h = height_fast(3u, local_n);
        let n_bn = select(world_n, bump_normal_fast(3u, local_n, world_n, h, 0.0020), use_bump);
        let ndotl = max(dot(n_bn, light_dir), 0.0);

        let lat = abs(local_n.y);
        let sea_level = 0.525;
        let land_mask = smoothstep(sea_level - 0.006, sea_level + 0.010, h);
        let coast_glow = exp(-pow((h - sea_level) * 115.0, 2.0));

        let shelf = smoothstep(sea_level - 0.055, sea_level, h);
        let ocean_col = mix(vec3<f32>(0.010, 0.052, 0.19), vec3<f32>(0.030, 0.24, 0.46), shelf);

        let arid = fbm5(local_n * 4.8 + vec3<f32>(11.0, 3.0, 7.0));
        let desert_w = smoothstep(0.46, 0.70, arid)
                     * (1.0 - smoothstep(0.16, 0.46, lat))
                     * (1.0 - smoothstep(sea_level, sea_level + 0.13, h));
        let alpine_w = smoothstep(sea_level + 0.045, sea_level + 0.155, h);

        let forest_col = mix(vec3<f32>(0.035, 0.17, 0.055), vec3<f32>(0.10, 0.32, 0.095), ridged4(local_n * 9.5));
        let desert_col = mix(vec3<f32>(0.66, 0.47, 0.24), vec3<f32>(0.84, 0.67, 0.40), arid);
        let alpine_col = mix(vec3<f32>(0.32, 0.29, 0.26), vec3<f32>(0.80, 0.82, 0.86), smoothstep(sea_level + 0.09, sea_level + 0.19, h));

        var land_col = mix(forest_col, desert_col, desert_w);
        land_col = mix(land_col, alpine_col, alpine_w);

        let polar_w = smoothstep(0.75 + (h - sea_level) * 0.35, 0.88, lat + (h - sea_level) * 0.22);
        var surface_col = mix(ocean_col, land_col, land_mask);
        surface_col = mix(surface_col, vec3<f32>(0.94, 0.97, 1.0), polar_w);
        surface_col += vec3<f32>(0.06, 0.15, 0.22) * coast_glow * (1.0 - polar_w) * (1.0 - land_mask);

        let cloud_local = rotate_y(local_n, scene.cloud_rotation_rad - scene.earth_rotation_rad);
        let cloud_alpha = earth_cloud_density(cloud_local);

        let sun_local = normalize(rotate_y(light_dir, -scene.earth_rotation_rad));
        let shadow_local = normalize(cloud_local - sun_local * 0.015);
        let cloud_shadow = earth_cloud_density(shadow_local) * 0.60 * smoothstep(-0.05, 0.25, ndotl_raw);

        // Current / selected location beacon on Earth
        let m_cos_lat = cos(scene.marker_lat_rad);
        let marker_local = normalize(vec3<f32>(
            m_cos_lat * cos(scene.marker_lon_rad),
            sin(scene.marker_lat_rad),
            m_cos_lat * sin(scene.marker_lon_rad)
        ));
        let ang_dist = acos(clamp(dot(normalize(local_n), marker_local), -1.0, 1.0));
        let pulse = 0.044 + 0.012 * sin(scene.time_sec * 3.2);
        let outer_halo = (smoothstep(pulse + 0.014, pulse, ang_dist) - smoothstep(pulse, pulse - 0.008, ang_dist)) * 0.55;
        let pin_ring = smoothstep(0.030, 0.018, ang_dist) - smoothstep(0.018, 0.008, ang_dist);
        let pin_dot = smoothstep(0.012, 0.002, ang_dist);
        let pin_mask = clamp(pin_ring * 0.95 + pin_dot + outer_halo, 0.0, 1.0);
        let beacon_col = mix(vec3<f32>(0.25, 0.85, 1.0), vec3<f32>(1.0, 0.24, 0.18), pin_dot);
        surface_col = mix(surface_col, beacon_col, pin_mask);

        let day_term = smoothstep(-0.03, 0.18, ndotl_raw) * shadow_vis;
        let lit_ground = surface_col * (1.0 - cloud_shadow) * (0.012 + 1.38 * ndotl * day_term);

        let half_v = normalize(light_dir + view_dir);
        let spec_water = (1.0 - land_mask) * (1.0 - cloud_alpha) * smoothstep(0.02, 0.28, ndotl_raw) * shadow_vis;
        let spec_col = vec3<f32>(1.0, 0.96, 0.88) * pow(max(dot(n_bn, half_v), 0.0), 110.0) * spec_water * 0.9;

        let cloud_col = vec3<f32>(0.98, 0.99, 1.0) * (0.015 + 1.28 * max(ndotl_raw, 0.0) * shadow_vis);
        var out_col = mix(lit_ground, cloud_col, cloud_alpha * 0.88) + spec_col;

        let night_w = smoothstep(0.06, -0.26, ndotl_raw);
        let urban_w = smoothstep(0.56, 0.78, fbm5(local_n * 16.0 + vec3<f32>(2.4, 7.1, 4.8)));
        let fine_w = smoothstep(0.58, 0.86, ridged4(local_n * 38.0));
        let city_w = urban_w * fine_w * land_mask * (1.0 - polar_w) * (1.0 - cloud_alpha * 0.70) * night_w;
        out_col += vec3<f32>(1.0, 0.70, 0.26) * city_w * 2.0;

        let terminator_band = exp(-pow((ndotl_raw + 0.04) * 7.5, 2.0)) * fresnel;
        let sun_facing = smoothstep(-0.25, 0.70, ndotl_raw);
        let rayleigh_rim = vec3<f32>(0.24, 0.60, 1.0) * pow(1.0 - ndotv, 4.4) * (0.20 + 1.15 * sun_facing);
        let twilight_glow = vec3<f32>(1.0, 0.45, 0.16) * terminator_band * 0.6;

        return out_col + rayleigh_rim + twilight_glow;
    }

    if (type_code == 1u || type_code == 4u || type_code == 9u) {
        let h = height_fast(type_code, local_n);
        let n_bn = select(world_n, bump_normal_fast(type_code, local_n, world_n, h, 0.0022), use_bump);
        let ndotl = max(dot(n_bn, light_dir), 0.0) * shadow_vis;

        var col_low = vec3<f32>(0.20, 0.20, 0.22);
        var col_high = vec3<f32>(0.72, 0.72, 0.74);
        if (type_code == 1u) {
            col_low = vec3<f32>(0.24, 0.22, 0.20);
            col_high = vec3<f32>(0.68, 0.64, 0.58);
        } else if (type_code == 4u) {
            col_low = vec3<f32>(0.34, 0.10, 0.04);
            col_high = vec3<f32>(0.90, 0.42, 0.20);
        }

        let albedo = mix(col_low, col_high, smoothstep(0.22, 0.78, h));
        return albedo * (0.018 + 1.32 * ndotl) + vec3<f32>(0.55, 0.70, 0.90) * fresnel * 0.10;
    }

    let ndotl = max(dot(world_n, light_dir), 0.0) * shadow_vis;
    let eddy = fbm5(local_n * vec3<f32>(4.5, 9.0, 4.5) + vec3<f32>(scene.time_sec * 0.015, 0.0, 1.7));
    let fine_jet = ridged4(local_n * vec3<f32>(6.5, 22.0, 6.5) + vec3<f32>(eddy * 2.0));
    let band_mix = 0.5 + 0.5 * sin(local_n.y * 20.0 + eddy * 4.2 + (fine_jet - 0.5) * 1.2);
    let polar_shade = mix(1.0, 0.76, smoothstep(0.62, 0.98, abs(local_n.y)));

    var c_a = vec3<f32>(0.70, 0.56, 0.34);
    var c_b = vec3<f32>(0.96, 0.89, 0.74);
    var atmo_c = vec3<f32>(0.85, 0.75, 0.58);

    if (type_code == 2u) {
        c_a = vec3<f32>(0.74, 0.52, 0.20);
        c_b = vec3<f32>(0.98, 0.90, 0.66);
        atmo_c = vec3<f32>(1.0, 0.82, 0.42);
    } else if (type_code == 5u) {
        c_a = vec3<f32>(0.58, 0.31, 0.16);
        c_b = vec3<f32>(0.96, 0.88, 0.76);
        atmo_c = vec3<f32>(0.92, 0.74, 0.52);
    } else if (type_code == 6u) {
        c_a = vec3<f32>(0.68, 0.56, 0.34);
        c_b = vec3<f32>(0.96, 0.90, 0.74);
        atmo_c = vec3<f32>(0.95, 0.86, 0.64);
    } else if (type_code == 7u) {
        c_a = vec3<f32>(0.28, 0.68, 0.80);
        c_b = vec3<f32>(0.66, 0.92, 0.98);
        atmo_c = vec3<f32>(0.45, 0.85, 0.98);
    } else if (type_code == 8u) {
        c_a = vec3<f32>(0.08, 0.20, 0.64);
        c_b = vec3<f32>(0.26, 0.54, 0.98);
        atmo_c = vec3<f32>(0.25, 0.55, 1.0);
    }

    let albedo = mix(c_a, c_b, smoothstep(0.15, 0.85, band_mix)) * polar_shade;
    let rim_glow = atmo_c * fresnel * (0.18 + 0.65 * max(ndotl_raw, 0.0));
    return albedo * (0.025 + 1.28 * ndotl) + rim_glow;
}

@fragment
fn fs_scene(in: VsOut) -> @location(0) vec4<f32> {
    let ndc_x = in.uv.x * 2.0 - 1.0;
    let ndc_y = in.uv.y * 2.0 - 1.0;
    let tan_half_fov = tan(cam.fov_y_rad * 0.5);

    let rd = normalize(
        cam.forward
        + cam.right * (ndc_x * cam.aspect * tan_half_fov)
        + cam.up * (ndc_y * tan_half_fov)
    );
    let ro = cam.eye_pos;

    var color = starfield(rd) + orrery_orbit_rings(ro, rd);
    var best_t = 1e20;
    var hit_idx: i32 = -1;

    let count = min(scene.body_count, MAX_BODIES);
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let b = scene.bodies[i];
        let center = b.pos_radius.xyz;
        let radius = max(b.pos_radius.w, 1e-4);
        let t = ray_sphere_hit(ro, rd, center, radius);
        if (t > 0.0 && t < best_t) {
            best_t = t;
            hit_idx = i32(i);
        }
    }

    var ring_t = 1e20;
    var ring_center = vec3<f32>(0.0);
    var ring_radius = 1.0;
    var hit_ring = false;

    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let b = scene.bodies[i];
        let type_code = u32(round(b.params.z));
        if (type_code == 6u) {
            let c = b.pos_radius.xyz;
            let r = max(b.pos_radius.w, 1e-4);
            let tilt = b.params.y;
            let rt = ray_ring_plane_hit(ro, rd, c, r, tilt);
            if (rt > 0.0 && rt < best_t && rt < ring_t) {
                ring_t = rt;
                ring_center = c;
                ring_radius = r;
                hit_ring = true;
            }
        }
    }

    if (hit_idx >= 0) {
        let b = scene.bodies[u32(hit_idx)];
        let center = b.pos_radius.xyz;
        let type_code = u32(round(b.params.z));
        let hit_pos = ro + rd * best_t;
        let world_n = normalize(hit_pos - center);
        let view_dir = normalize(ro - hit_pos);
        let light_dir = normalize(scene.sun_pos - hit_pos);
        let shadow_vis = body_shadow_factor(hit_pos, light_dir, hit_idx);

        var local_n = world_n;
        if (type_code == 3u) {
            local_n = normalize(rotate_y(world_n, -scene.earth_rotation_rad));
        } else {
            local_n = normalize(rotate_y(world_n, -b.params.x));
        }

        color = shade_body(type_code, local_n, world_n, light_dir, view_dir, shadow_vis);
    } else if (hit_ring) {
        let hit_pos = ro + rd * ring_t;
        let r_norm = length(hit_pos - ring_center) / ring_radius;
        let ringlets = 0.55 + 0.45 * sin(r_norm * 110.0) * cos(r_norm * 32.0);
        let c_ring = smoothstep(1.26, 1.38, r_norm);
        let cassini_gap = smoothstep(0.035, 0.085, abs(r_norm - 1.82));
        let edge_fade = smoothstep(1.26, 1.36, r_norm) * smoothstep(2.38, 2.18, r_norm);
        let light_dir = normalize(scene.sun_pos - hit_pos);
        let shadow_t = ray_sphere_hit(hit_pos + light_dir * 0.02, light_dir, ring_center, ring_radius);
        let shadow = select(1.0, 0.12, shadow_t > 0.0);
        let band_col = mix(vec3<f32>(0.52, 0.43, 0.30), vec3<f32>(0.95, 0.87, 0.71), ringlets) * (0.72 + 0.28 * c_ring);
        let alpha = clamp(edge_fade * cassini_gap * 0.88, 0.0, 1.0);
        color = mix(color, band_col * shadow, alpha);
    }

    if (scene.orrery_blend > 0.02) {
        let to_sun = scene.sun_pos - ro;
        let sun_dist = length(to_sun);
        if (sun_dist > 1e-3) {
            let sun_dir_ray = to_sun / sun_dist;
            let cos_ang = max(dot(rd, sun_dir_ray), 0.0);
            let ang_err = acos(clamp(cos_ang, -1.0, 1.0));
            let corona = exp(-ang_err * 14.0) * 0.24 * scene.orrery_blend;
            if (best_t > sun_dist) {
                color += vec3<f32>(1.0, 0.68, 0.24) * corona;
            }
        }
    }

    if (scene.atmosphere_steps > 0u) {
        for (var i: u32 = 0u; i < count; i = i + 1u) {
            let b = scene.bodies[i];
            let type_code = u32(round(b.params.z));
            if (type_code == 3u || type_code == 2u || type_code == 5u || type_code == 6u || type_code == 7u || type_code == 8u) {
                let c = b.pos_radius.xyz;
                let r = max(b.pos_radius.w, 1e-4);
                let atmo_r = r * 1.03;
                let oc = ro - c;
                let b_coef = dot(oc, rd);
                let c_coef = dot(oc, oc) - atmo_r * atmo_r;
                let disc = b_coef * b_coef - c_coef;
                if (disc > 0.0) {
                    let t_enter = max(0.0, -b_coef - sqrt(disc));
                    let t_exit = -b_coef + sqrt(disc);
                    if (t_exit > t_enter && t_enter < best_t) {
                        let mid_pos = ro + rd * (t_enter + min(t_exit - t_enter, best_t - t_enter) * 0.5);
                        let n_mid = normalize(mid_pos - c);
                        let l_mid = normalize(scene.sun_pos - mid_pos);
                        let limb_factor = 1.0 - abs(dot(n_mid, rd));
                        let sun_factor = smoothstep(-0.20, 0.65, dot(n_mid, l_mid));
                        let halo_col = select(vec3<f32>(0.24, 0.62, 1.0), vec3<f32>(0.95, 0.80, 0.55), type_code != 3u);
                        color += halo_col * pow(limb_factor, 2.6) * sun_factor * 0.34;
                    }
                }
            }
        }
    }

    return vec4<f32>(color, 1.0);
}

@fragment
fn fs_blit(in: VsOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(offscreen_tex, offscreen_sampler, in.uv).rgb;

    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let tone_mapped = clamp(
        (hdr * (a * hdr + b)) / (hdr * (c * hdr + d) + e),
        vec3<f32>(0.0),
        vec3<f32>(1.0)
    );

    let ndc = in.uv * 2.0 - vec2<f32>(1.0, 1.0);
    let vig = clamp(1.0 - dot(ndc, ndc) * 0.10, 0.82, 1.0);

    let srgb = pow(tone_mapped * vig, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(srgb, 1.0);
}