//! A stand-in for the indirect light the title traces rays for.
//!
//! With the ray-tracing structure builder off (`crate::pipeline::builder_runs`)
//! the title's rays find nothing. Its program that resolves the diffuse light
//! of its screen probes (`CS_ScreenProbes_TemporalResolve_*`) then leaves the
//! sky's light outdoors, nothing indoors (walls are black where no lamp or
//! sun reaches) and, in blocks of the picture's tiles, what the probes'
//! memory held. Right after that program the light is raised to an estimate
//! and bounded by a multiple of it.
//!
//! That a stand-in can be put there, and in which of the program's images,
//! is beloooo's find (VIctory-Belobug-AMD, 06031237, 4f45ab88, cd9f78ce,
//! GPL-3.0-or-later), which puts a constant there, shaded in creases from the
//! scene's depth. The estimate here is worked out from the frame instead, so
//! it follows the hour, the room and its lamps by itself: the light the
//! visible surfaces send out (the title keeps it for its own screen traces:
//! `CS_CacheScreenSpaceRadiance`, the frame before) is averaged in 64x36
//! cells, and every point gets the mean of the cells weighted by the share of
//! its surroundings they cover, as a directional value (first-order harmonics
//! at 160x90 points, taken between them by depth).
//!
//! What it assumes: what is not on screen sends out what is (with a slow
//! mean of the last seconds, so that turning into a dark corner is not black
//! at once). No occlusion but the creases'.
//!
//! `VICTORY_AMBIENT`:
//! - unset or `0`/`off`: the title's own output.
//! - a number: that share of the estimate (1: all of it).
//! - `constant:<level>`: the constant, as beloooo's fork has it.
//!
//! `VICTORY_AMBIENT_SHADE=<strength>,<radius in metres>` sets the creases.
//!
//! The air of a room is lit by the same probes: without rays they hold the
//! sky's light indoors too, a brown veil at sunset. `VICTORY_AMBIENT_AIR`
//! bounds what the air scatters by a multiple of the light around.

#[cfg(windows)]
#[allow(unused_imports)]
use crate::drawmeter::CountBarriers as _;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::{HostList, host};

/// Programs of the title the stand-in follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// Resolves the diffuse light.
    Resolve,
    /// Keeps the light visible surfaces send out.
    Radiance,
    /// Adds the lamps' light to what the air scatters (the last program
    /// that writes that volume before it is summed up along the view).
    Air,
    /// (`VICTORY_REFLECT_FIX=1`; after Trexies' Whiplash patch for cool_fox f4b48ad,
    /// GPL-3.0-or-later) `CS_ResolveScreenSpace`: resolves the title's reflections. With ray
    /// tracing off (and `VICTORY_PROBE_RAYS=1` answering every ray test as a miss) a reflection
    /// ray that leaves the screen finds nothing, and the reflection is the sky's, unoccluded:
    /// a frosty blue-white glaze on floors, table tops, glass and eyes indoors. Right after it
    /// they are held to a part of the light around ([`reflect_fix`]).
    Reflect,
}

/// (`VICTORY_REFLECT_FIX=1`, default off) The most a reflection written by
/// `CS_ResolveScreenSpace` may hold, as a part of the light around the pixel
/// (`VICTORY_REFLECT_FIX_HOLD=<part>`, default 0.5; 0.25 darker and flatter, 1 lighter); 0: off.
///
/// A STAND-IN: the console traces these reflections against the scene; we have no rays, so the
/// title's fallback (the sky) is bounded by the light the title's own visible surfaces send out
/// around the pixel (`CS_CacheScreenSpaceRadiance` of the frame before, averaged in cells and
/// gathered at 160x90 points, as the indirect-light estimate does). It only lowers reflections
/// brighter than that bound, scaling their colour; darker ones are left as the title made them.
/// It needs no `VICTORY_AMBIENT`: without it the estimate is still made (the title's light is
/// only read), and nothing else of the picture changes.
pub(crate) fn reflect_fix() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        if std::env::var_os("VICTORY_REFLECT_FIX").is_none_or(|v| v != "1") {
            return 0.0;
        }
        let hold = std::env::var("VICTORY_REFLECT_FIX_HOLD").unwrap_or_default();
        hold.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.5)
    })
}

/// (`VICTORY_REFLECT_FIX_SKY=<multiple>`, default 4) How bright a reflection may be beside the
/// hold, as a multiple of the diffuse light the title's screen probes resolved at the pixel: the
/// sky's light where they see the sky, little indoors ([`reflect_fix`]).
pub(crate) fn reflect_sky() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("VICTORY_REFLECT_FIX_SKY").unwrap_or_default();
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v >= 0.0).unwrap_or(4.0)
    })
}

/// Holds done and the frames they were left out by turns, since the start ([`reflect_turn`]).
pub(crate) static REFLECT_HOLDS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// (`VICTORY_REFLECT_FIX_TURNS=<seconds>`) The hold on and off by turns of that many seconds
/// (the log says when), to compare one view both ways in one run; unset: always on.
pub(crate) fn reflect_turn() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TURN: OnceLock<u64> = OnceLock::new();
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let turn = *TURN.get_or_init(|| {
        std::env::var("VICTORY_REFLECT_FIX_TURNS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
    });
    turn_at(turn, START.get_or_init(std::time::Instant::now).elapsed().as_secs(), &LAST)
}

/// Whether the hold is on at `secs` since the start, by turns of `turn` seconds (0: always),
/// the first turn off; says so in the log when it flips (`last`: the turn last seen).
fn turn_at(turn: u64, secs: u64, last: &std::sync::atomic::AtomicU64) -> bool {
    if turn == 0 {
        return true;
    }
    let now = secs / turn;
    let on = now % 2 == 1;
    if last.swap(now, std::sync::atomic::Ordering::Relaxed) != now {
        tracing::info!(on, "reflections held (VICTORY_REFLECT_FIX_TURNS): {}", if on { "ON" } else { "OFF" });
    }
    on
}

/// The program's part in this, by its name in the container.
pub(crate) fn role(container: &[u8]) -> Option<Role> {
    let has = |name: &[u8]| container.windows(name.len()).any(|w| w == name);
    if has(b"CS_ScreenProbes_TemporalResolve") {
        Some(Role::Resolve)
    } else if has(b"CS_CacheScreenSpaceRadiance") {
        Some(Role::Radiance)
    } else if has(b"CS_AccumulateLocalLightInscatteringVolume") {
        Some(Role::Air)
    } else if reflect_fix() > 0.0 && has(b"CS_ResolveScreenSpace_") {
        Some(Role::Reflect)
    } else {
        None
    }
}

/// Where the resolve writes the diffuse light (R9G9B9E5 as 32-bit integers)
/// and reads the scene's depth, and where the other writes the light of
/// visible surfaces: root parameter and place in its table, in dwords.
pub(crate) const LIGHT: (u8, u32) = (1, 176);
pub(crate) const DEPTH: (u8, u32) = (0, 464);
pub(crate) const RADIANCE: (u8, u32) = (1, 16);
/// Where the light the air scatters is.
pub(crate) const AIR: (u8, u32) = (1, 32);
/// (`VICTORY_REFLECT_FIX`) Where `CS_ResolveScreenSpace` writes its reflections:
/// R11G11B10_FLOAT (Whiplash's find; checked by format at the hook).
pub(crate) const REFLECTIONS: (u8, u32) = (1, 128);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Off,
    Estimate(f32),
    Constant(f32),
}

fn parse(set: &str) -> Set {
    let set = set.trim();
    let number = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
    match set.strip_prefix("constant:") {
        Some(level) => number(level).map_or(Set::Off, Set::Constant),
        None => number(set).map_or(Set::Off, Set::Estimate),
    }
}

fn set() -> Set {
    static SET: OnceLock<Set> = OnceLock::new();
    *SET.get_or_init(|| parse(&std::env::var("VICTORY_AMBIENT").unwrap_or_default()))
}

/// Whether the stand-in is on: set, and the title's rays find nothing.
pub(crate) fn stand_in() -> bool {
    set() != Set::Off && !crate::pipeline::builder_runs()
}

/// Whether anything here follows the title's programs: the stand-in, or the reflection hold
/// ([`reflect_fix`]), while the title's rays find nothing.
pub(crate) fn on() -> bool {
    stand_in() || reflect_fix() > 0.0 && !crate::pipeline::builder_runs()
}

/// The most the air scatters, as a multiple of the light around
/// (`VICTORY_AMBIENT_AIR=<multiple>`; unset or 0: what the title has).
fn air() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("VICTORY_AMBIENT_AIR").unwrap_or_default();
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.0)
    })
}

/// (Dolores 818c180, after megafork's `VICTORY_AMBIENT_MOST`) How many
/// times the estimate the title's own result may keep
/// (`VICTORY_AMBIENT_MOST=<multiple>`, 4 when unset; `VICTORY_AMBIENT_KEEP=0`
/// is 0). Without rays the probes hold the sky's light indoors too: at 4 times
/// the estimate a room looked at towards a window or the sky goes very bright.
fn most() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        if !keep_left() {
            return 0.0;
        }
        std::env::var("VICTORY_AMBIENT_MOST")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(4.0)
    })
}

/// `VICTORY_AMBIENT_KEEP=0`: what the resolve left is not kept at all
/// (without rays its inputs are never written and it holds whatever their
/// memory did: magenta on blinds and lampshades lit from behind).
fn keep_left() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| std::env::var_os("VICTORY_AMBIENT_KEEP").is_none_or(|v| v != "0"))
}

/// (Dolores 826ba15, `VICTORY_AMBIENT_VIOLET=1`, default off) In the raise
/// pass the title's leftover is dropped (then replaced by the estimate) when
/// magenta (green under half of min(red, blue)) or blue-violet (blue over 2.5x
/// green and over red). Heuristic: a true neon magenta or deep blue goes too.
fn violet() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| std::env::var_os("VICTORY_AMBIENT_VIOLET").is_some_and(|v| v == "1"))
}

/// `VICTORY_AMBIENT_OLD_LOOKUP=1`: the stand-in's view lookup as before
/// Dolores d226814/bda6e59 (placed views not resolved, a stencil plane taken
/// as the depth).
pub(crate) fn old_lookup() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| std::env::var_os("VICTORY_AMBIENT_OLD_LOOKUP").is_some_and(|v| v == "1"))
}

/// What the stand-in's lookup did differently from the old one.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Lookup {
    /// A placed texture view resolved through `placed_texture`.
    Placed,
    /// The depth place named a stencil plane and was passed over.
    Stencil,
    /// A depth of the image's size found elsewhere in the tables.
    Scanned,
}

static LOOKUPS: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// Counts one [`Lookup`]; logs the counts on the first and every 2000th.
pub(crate) fn count_lookup(what: Lookup) {
    use std::sync::atomic::Ordering;
    let n = LOOKUPS[what as usize].fetch_add(1, Ordering::Relaxed);
    if n % 2000 == 0 {
        tracing::info!(
            ?what,
            placed = LOOKUPS[0].load(Ordering::Relaxed),
            stencil = LOOKUPS[1].load(Ordering::Relaxed),
            scanned = LOOKUPS[2].load(Ordering::Relaxed),
            "stand-in lookup counts (placed views resolved, stencil-plane depths passed over, depths found by scan)"
        );
    }
}

/// Strength and radius of the creases' shade.
fn shade() -> [f32; 2] {
    static SET: OnceLock<[f32; 2]> = OnceLock::new();
    *SET.get_or_init(|| {
        let mut shade = [1.0, 0.6];
        let set = std::env::var("VICTORY_AMBIENT_SHADE").unwrap_or_default();
        for (to, v) in shade.iter_mut().zip(set.split(',')) {
            if let Ok(v) = v.trim().parse() {
                *to = v;
            }
        }
        shade
    })
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=14, b0), DescriptorTable(SRV(t0)), DescriptorTable(UAV(u0)), UAV(u1), UAV(u2), UAV(u3)"
#define CX 64
#define CY 36
#define CELLS (CX * CY)
#define PX 160
#define PY 90
cbuffer Set : register(b0) {
    float level; float constant; float strength; float radius;
    float near; float tan_y; uint width; uint height;
    float follow; float most; float air; float held;
    float sky; uint violet;
};
Texture2D<float> depth : register(t0);
// Cells: the light they send out (then, at CELLS, the slow mean), from
// CELLS + 1 on where they are.
RWStructuredBuffer<float4> cells : register(u1);
// Three a point: red, green and blue, each a mean and a direction.
RWStructuredBuffer<float4> points : register(u2);
// (`VICTORY_REFLECT_FIX`) A point each: the brightness of the diffuse light the title's screen
// probes resolved there (`CS_ScreenProbes_TemporalResolve`, before anything of ours), the last
// frame it was seen.
RWStructuredBuffer<float> probe : register(u3);
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// The point seen at a texel, in metres from the eye (x right, y up, z away).
float3 seen(int2 p, float2 size) {
    float d = depth.Load(int3(clamp(p, int2(0, 0), int2(size) - 1), 0));
    float z = min(near / max(d, 1e-7), 1000.0);
    float2 ndc = (float2(p) + 0.5) / size * 2.0 - 1.0;
    return float3(ndc.x * tan_y * size.x / size.y * z, -ndc.y * tan_y * z, z);
}

#ifdef KEEP
RWTexture2D<float3> radiance : register(u0);
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void keep(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    radiance.GetDimensions(w, h);
    float3 sum = 0;
    for (uint y = 0; y < 5; y++) for (uint x = 0; x < 5; x++) {
        uint2 p = uint2((float2(at.xy) + (float2(x, y) + 0.5) / 5.0) * float2(w, h) / float2(CX, CY));
        float3 c = max(radiance[p], 0.0);
        c = any(isnan(c)) || any(isinf(c)) ? 0.0 : c;
        // Lamps and glints count, but not for everything.
        sum += c / max(1.0, dot(c, LUMA) / 20.0);
    }
    cells[at.y * CX + at.x] = float4(sum / 25.0, 1.0);
}
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void mean() {
    float3 sum = 0;
    for (uint i = 0; i < CELLS; i++) sum += cells[i].rgb;
    float4 was = cells[CELLS];
    float3 now = sum / CELLS;
    cells[CELLS] = float4(was.a > 0.0 ? lerp(was.rgb, now, follow) : now, 1.0);
}
#endif

#ifdef PLACE
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void place(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(CX, CY)), size);
    cells[CELLS + 1 + at.y * CX + at.x] = float4(p, p.z * p.z);
}
#endif

#ifdef GATHER
[RootSignature(RS)]
[numthreads(8, 2, 1)]
void gather(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(PX, PY)), size);
    float r2 = 0.25 + 0.0025 * p.z * p.z;
    float whole = 0;
    float3 toward = 0, light = 0, red = 0, green = 0, blue = 0;
    for (uint i = 0; i < CELLS; i++) {
        float4 c = cells[CELLS + 1 + i];
        float3 L = cells[i].rgb;
        float3 d = c.xyz - p;
        float dd = dot(d, d);
        float w = c.w / (dd + r2);
        float3 dir = d / sqrt(dd + 0.25 * r2);
        whole += w;
        toward += w * dir;
        light += w * L;
        red += w * L.r * dir;
        green += w * L.g * dir;
        blue += w * L.b * dir;
    }
    whole = max(whole, 1e-6);
    light /= whole;
    toward /= whole;
    uint at0 = (at.y * PX + at.x) * 3;
    points[at0] = float4(red / whole - light.r * toward, light.r);
    points[at0 + 1] = float4(green / whole - light.g * toward, light.g);
    points[at0 + 2] = float4(blue / whole - light.b * toward, light.b);
}
#endif

#ifdef AIR
RWTexture3D<float3> scattered : register(u0);
// No more than a multiple of the light around: of the room as the last
// seconds showed it, and of the surface seen in this direction (towards a
// window the air outside may be as bright as the sky is).
[RootSignature(RS)]
[numthreads(8, 8, 2)]
void clear_air(uint3 at : SV_DispatchThreadID) {
    uint w, h, d;
    scattered.GetDimensions(w, h, d);
    if (at.x >= w || at.y >= h || at.z >= d) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint at0 = (q.y * PX + q.x) * 3;
    float3 seen_there = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
    float far = float(at.z) / float(d);
    float cap = air * lerp(dot(cells[CELLS].rgb, LUMA), dot(seen_there, LUMA), far);
    float3 c = scattered[at];
    float has = dot(c, LUMA);
    if (has > cap) scattered[at] = c * (cap / has);
}
#endif

#ifdef PROBE
// (`VICTORY_REFLECT_FIX`) The probes' diffuse light at the points, as the title left it.
RWTexture2D<uint> probes : register(u0);
[RootSignature(RS)]
[numthreads(8, 2, 1)]
void keep_probe(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    probes.GetDimensions(w, h);
    float sum = 0;
    for (uint y = 0; y < 2; y++) for (uint x = 0; x < 2; x++) {
        uint2 q = min(uint2((float2(at.xy) + (float2(x, y) + 0.5) / 2.0) * float2(w, h) / float2(PX, PY)), uint2(w - 1, h - 1));
        uint v = probes[q];
        float3 c = float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
        sum += dot(c, LUMA);
    }
    probe[at.y * PX + at.x] = sum / 4.0;
}
#endif

#ifdef REFLECT
// (`VICTORY_REFLECT_FIX`, after Whiplash) `CS_ResolveScreenSpace`'s reflections, a typed
// R11G11B10_FLOAT image: no brighter than a part (`held`) of the light around, the estimate at
// the nearest point with a fifth of the room's slow mean, PLUS `sky` times the diffuse light the
// title's own screen probes found there. Where the probes see the sky (outdoors, open water)
// that diffuse light is the sky's, and the bound is far above any reflection of it: left as the
// title made it. Where they do not (indoors: the probes' screen traces hit walls and ceilings)
// it is small, and the sky the reflection fell back to is held to the room's light.
RWTexture2D<float3> refl : register(u0);
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void hold(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    refl.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint at0 = (q.y * PX + q.x) * 3;
    float3 around = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
    around = lerp(around, cells[CELLS].rgb, 0.2);
    float cap = held * dot(around, LUMA) + sky * probe[q.y * PX + q.x];
    float3 c = refl[at.xy];
    float has = dot(c, LUMA);
    if (has > cap) refl[at.xy] = c * (cap / max(has, 1e-9));
}
#endif

#ifdef RAISE
RWTexture2D<uint> light : register(u0);
float3 unpack(uint v) {
    return float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
}
uint pack(float3 c) {
    c = clamp(c, 0.0, 65408.0);
    float top = max(c.r, max(c.g, c.b));
    int e = clamp(int(floor(log2(max(top, 1e-9)))) + 16, 0, 31);
    float scale = exp2(float(24 - e));
    if (top * scale >= 511.5) { e = min(e + 1, 31); scale = exp2(float(24 - e)); }
    uint3 m = min(uint3(c * scale + 0.5), 511u);
    return m.r | (m.g << 9) | (m.b << 18) | (uint(e) << 27);
}
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void raise(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    if (at.x >= width || at.y >= height) return;
    int2 p = int2(at.xy);
    float3 c = seen(p, size);
    float3 l = seen(p + int2(-1, 0), size), r = seen(p + int2(1, 0), size);
    float3 u = seen(p + int2(0, -1), size), d = seen(p + int2(0, 1), size);
    float3 dx = abs(l.z - c.z) < abs(r.z - c.z) ? c - l : r - c;
    float3 dy = abs(u.z - c.z) < abs(d.z - c.z) ? c - u : d - c;
    float3 n = normalize(cross(dy, dx) + float3(0, 0, -1e-9));
    if (dot(n, c) > 0.0) n = -n;
    // How open it is (as in beloooo's cd9f78ce).
    float open = 1.0;
    float px = min(radius * size.y / (2.0 * tan_y * c.z), 128.0);
    float noise = frac(52.9829189 * frac(dot(float2(p), float2(0.06711056, 0.00583715))));
    if (strength > 0.0 && px >= 1.5 && c.z < 400.0) {
        float sum = 0.0;
        const int N = 12;
        for (int i = 0; i < N; i++) {
            float a = i * 2.399963 + noise * 6.2831853;
            float2 o = float2(cos(a), sin(a)) * (sqrt((i + 0.5) / N) * px);
            float3 v = seen(p + int2(round(o)), size) - c;
            float vv = dot(v, v);
            float over = dot(v, n) - 0.004 * c.z - 0.005;
            sum += max(over, 0.0) / sqrt(vv + 1e-6) * saturate(1.0 - vv / (radius * radius));
        }
        open = saturate(1.0 - strength * 2.0 * sum / N);
    }
    float3 found;
    if (constant > 0.0) {
        found = float3(1.0, 0.98, 0.94) * constant * open;
        light[p] = pack(found);
        return;
    }
    // Between the four points around, those at its own depth first; which
    // four is dithered a little.
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5 + (noise - 0.5) * 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float w = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += w * points[at0];
        sg += w * points[at0 + 1];
        sb += w * points[at0 + 2];
        sum += w;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    found = all + 1.2 * float3(dot(sr.xyz, n), dot(sg.xyz, n), dot(sb.xyz, n)) / sum;
    found = clamp(found, 0.2 * all, 2.5 * all);
    found = lerp(found, cells[CELLS].rgb, 0.2) * level * open;
    float3 was = unpack(light[p]);
    // (VICTORY_AMBIENT_VIOLET=1) Magenta/violet garbage the probes' memory
    // held: dropped (Dolores 826ba15, after VIctory-Belobug-AMD).
    if (violet != 0) {
        if (was.g < 0.5 * min(was.r, was.b) && max(was.r, was.b) > 0.02) was = 0.0;
        if (was.b > 2.5 * was.g && was.b > was.r && was.b > 0.02) was = 0.0;
    }
    // What the program left counts as far as it can be true: the sky's light
    // outdoors, not the blocks of other memory.
    float top = max(dot(found, LUMA) * most, 1e-6);
    float has = dot(was, LUMA);
    was *= min(1.0, top / max(has, 1e-6));
    light[p] = pack(max(was, found));
}
#endif
"#;

/// Bytes of the cells' buffer and of the points'.
const CELLS: u64 = 64 * 36;
const CELL_BYTES: u64 = (2 * CELLS + 1) * 16;
const POINT_BYTES: u64 = 160 * 90 * 48;
const PROBE_BYTES: u64 = 160 * 90 * 4;

struct Pass {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    mean: ID3D12PipelineState,
    place: ID3D12PipelineState,
    gather: ID3D12PipelineState,
    raise: ID3D12PipelineState,
    air: ID3D12PipelineState,
    hold: ID3D12PipelineState,
    keep_probe: ID3D12PipelineState,
    cells: ID3D12Resource,
    probe: ID3D12Resource,
    points: ID3D12Resource,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn make(device: &ID3D12Device, buffer: impl Fn(u64) -> Option<ID3D12Resource>) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(&format!("#define {part}\n{SOURCE}"), entry, s!("cs_5_1"))?;
        // SAFETY: the root signature is inside the shader; plain creations.
        unsafe {
            if root.is_none() {
                root = Some(device.CreateRootSignature(0, &code)?);
            }
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            device.CreateComputePipelineState(&desc)
        }
    };
    let keep = pipeline("KEEP", s!("keep"))?;
    let mean = pipeline("KEEP", s!("mean"))?;
    let place = pipeline("PLACE", s!("place"))?;
    let gather = pipeline("GATHER", s!("gather"))?;
    let raise = pipeline("RAISE", s!("raise"))?;
    let air = pipeline("AIR", s!("clear_air"))?;
    let hold = pipeline("REFLECT", s!("hold"))?;
    let keep_probe = pipeline("PROBE", s!("keep_probe"))?;
    let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
    Ok(Pass {
        root: root.ok_or_else(windows::core::Error::empty)?,
        keep,
        mean,
        place,
        gather,
        raise,
        air,
        hold,
        keep_probe,
        cells: made(CELL_BYTES)?,
        probe: made(PROBE_BYTES)?,
        points: made(POINT_BYTES)?,
    })
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let host = host()?;
        make(&host.device, |bytes| host.uav_buffer(bytes))
            .inspect_err(|e| tracing::warn!(error = %e, "no stand-in for the indirect light"))
            .ok()
    })
    .as_ref()
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.barriers_counted(&[barrier]) };
}

/// Whether the light of a frame has been kept: the estimate has something
/// to begin with.
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// (`VICTORY_REFLECT_FIX`) Whether the probes' diffuse light has been kept once.
static PROBE_KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the passes read and write, as views in the heap the list has set.
pub(crate) struct Views {
    /// The image the title's program just wrote.
    pub(crate) image: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The scene's depth, for [`Role::Resolve`].
    pub(crate) depth: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The size of the image, and how many slices it has.
    pub(crate) size: [u32; 2],
    pub(crate) slices: u32,
}

/// After the title's program of that role, in `list` with the program's view
/// heap set. Replaces the list's compute root signature and pipeline; false
/// if it recorded nothing.
pub(crate) fn after(list: &HostList, role: Role, views: &Views) -> bool {
    use std::sync::atomic::Ordering;
    let Some(pass) = pass() else {
        return false;
    };
    // (`VICTORY_REFLECT_FIX` without the stand-in: the estimate is made, at level 1, and
    // only the reflections are changed.)
    let stand_in = stand_in();
    let (level, constant) = match set() {
        _ if !stand_in && reflect_fix() > 0.0 => (1.0, 0.0f32),
        Set::Off => return false,
        Set::Estimate(level) => (level, 0.0f32),
        Set::Constant(level) => (0.0, level),
    };
    if role != Role::Radiance && constant == 0.0 && !KEPT.load(Ordering::Relaxed) {
        return false;
    }
    if role == Role::Air && (!stand_in || constant > 0.0 || air() == 0.0) {
        return false;
    }
    // The hold needs the estimate: not with a constant.
    if role == Role::Reflect {
        // (and not before the probes' light has been kept once: without it every reflection,
        // the sea's too, would be held to the room's light)
        if constant > 0.0 || reflect_fix() == 0.0 || !PROBE_KEPT.load(Ordering::Relaxed) {
            return false;
        }
        if !reflect_turn() {
            REFLECT_HOLDS[1].fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let n = REFLECT_HOLDS[0].fetch_add(1, Ordering::Relaxed);
        if n % 600 == 0 {
            tracing::info!(
                holds = n + 1,
                left_out_by_turns = REFLECT_HOLDS[1].load(Ordering::Relaxed),
                part = reflect_fix(),
                "reflections held to the light around where the title's probes see no sky (VICTORY_REFLECT_FIX; a stand-in for the traced reflections; its card time on the pass times line as 'reflection hold')"
            );
        }
    }
    static SAID: Mutex<u32> = Mutex::new(0);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if *said < 4 {
            *said += 1;
            tracing::info!(?role, size = ?views.size, level, constant, most = most(), violet = violet(), "a stand-in for the indirect light");
        }
    }
    list.keep(&pass.cells);
    list.keep(&pass.points);
    list.keep(&pass.probe);
    let [strength, radius] = shade();
    let floats = [level, constant, strength, radius, 0.1, 0.45];
    let mut words = [0u32; 14];
    for (to, v) in words.iter_mut().zip(floats) {
        *to = v.to_bits();
    }
    words[6] = views.size[0];
    words[7] = views.size[1];
    words[8] = 0.04f32.to_bits();
    words[9] = most().to_bits();
    words[10] = air().to_bits();
    words[11] = reflect_fix().to_bits();
    words[12] = reflect_sky().to_bits();
    words[13] = u32::from(violet());
    let l = &list.list;
    // SAFETY: an open list with the heap of the views set; the title's
    // program has just used both views, so their textures are in the states
    // these views need; buffers the list keeps.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, 14, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, views.depth);
        l.SetComputeRootDescriptorTable(2, views.image);
        l.SetComputeRootUnorderedAccessView(3, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(4, pass.points.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(5, pass.probe.GetGPUVirtualAddress());
        let run = |pso: &ID3D12PipelineState, x, y, z| {
            l.SetPipelineState(pso);
            l.Dispatch(x, y, z);
            uav_barrier(l);
        };
        match role {
            Role::Radiance => {
                run(&pass.keep, 8, 9, 1);
                run(&pass.mean, 1, 1, 1);
                KEPT.store(true, Ordering::Relaxed);
            }
            Role::Air => run(&pass.air, views.size[0].div_ceil(8), views.size[1].div_ceil(8), views.slices.div_ceil(2)),
            Role::Resolve => {
                if constant == 0.0 {
                    run(&pass.place, 8, 9, 1);
                    run(&pass.gather, 20, 45, 1);
                }
                // (`VICTORY_REFLECT_FIX`) The probes' own light, before the stand-in raises it.
                if reflect_fix() > 0.0 {
                    run(&pass.keep_probe, 20, 45, 1);
                    PROBE_KEPT.store(true, Ordering::Relaxed);
                }
                // (without the stand-in: the estimate only, for the reflection hold)
                if stand_in {
                    run(&pass.raise, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
                }
            }
            Role::Reflect => run(&pass.hold, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1),
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        assert_eq!(parse(""), Set::Off);
        assert_eq!(parse("off"), Set::Off);
        assert_eq!(parse("0"), Set::Off);
        assert_eq!(parse("0.8"), Set::Estimate(0.8));
        assert_eq!(parse("constant:0.3"), Set::Constant(0.3));
        assert_eq!(parse("constant:nan"), Set::Off);
    }

    #[test]
    fn roles_by_name() {
        assert_eq!(role(b"..CS_ScreenProbes_TemporalResolve_a911b49c_Wrapped.."), Some(Role::Resolve));
        assert_eq!(role(b"..CS_CacheScreenSpaceRadiance_eed2fc35.."), Some(Role::Radiance));
        assert_eq!(role(b"CS_AccumulateLocalLightInscatteringVolume_7e2f5eef"), Some(Role::Air));
        assert_eq!(role(b"CS_TemporalResolve"), None);
        // (`VICTORY_REFLECT_FIX` unset in tests: the reflections are no role)
        assert_eq!(role(b"..CS_ResolveScreenSpace_ed816b5d_Wrapped.."), None);
    }

    /// `VICTORY_REFLECT_FIX_TURNS`: off for the first turn, then on, off ... ; unset: always on.
    #[test]
    fn turns_flip_every_turn() {
        let last = std::sync::atomic::AtomicU64::new(u64::MAX);
        assert!(turn_at(0, 0, &last));
        assert!(turn_at(0, 1234, &last));
        let seen: Vec<bool> = [0, 5, 9, 10, 15, 19, 20, 29, 30].iter().map(|&s| turn_at(10, s, &last)).collect();
        assert_eq!(seen, [false, false, false, true, true, true, false, false, true]);
    }

    /// The passes compile with the system's compiler and the host takes them.
    #[test]
    fn the_passes_build() {
        let Some(host) = host() else {
            return;
        };
        make(&host.device, |bytes| host.uav_buffer(bytes)).expect("the passes");
    }
}
