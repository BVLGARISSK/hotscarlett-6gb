//! What does not need NVIDIA's library: the switches, the files the folder
//! must hold and whose signer they must have, the FidelityFX states and
//! flags as the host and Streamline read them, which of an upscaling's
//! textures DLSS is given as what, and the camera constants built from what
//! an upscaling names. Ported from foxhound's `streamline/plan.rs` (DLAA
//! only: the scene is drawn at the output's size, no other DLSS mode, no
//! frame generation).

use super::abi;

/// The files `VICTORY_STREAMLINE_DIR` must hold, each signed by
/// [`NVIDIA_SIGNER`]: Streamline's interposer (loaded by us), its common and
/// DLSS plugins (loaded by it), and DLSS Super Resolution itself (loaded by
/// NGX through the DLSS plugin).
pub const REQUIRED_FILES: [&str; 4] = ["sl.interposer.dll", "sl.common.dll", "sl.dlss.dll", "nvngx_dlss.dll"];

/// The subject name of the certificate NVIDIA signs these DLLs with.
pub const NVIDIA_SIGNER: &str = "NVIDIA Corporation";

/// Whether a signing certificate's subject (its simple display name or its
/// organisation) names NVIDIA: exactly [`NVIDIA_SIGNER`], case and outer
/// spaces aside. Any other signer, also a valid one, is refused.
pub fn nvidia_signer(names: &[&str]) -> bool {
    names.iter().any(|n| n.trim().eq_ignore_ascii_case(NVIDIA_SIGNER))
}

/// `VICTORY_DLSS`: DLAA (the scene at the output's size) or a DLSS mode
/// whose scene is smaller; the output stays 2560x1440 in every mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dlaa,
    Quality,
    Balanced,
    Performance,
}

/// The output every mode is for.
pub const OUTPUT_1440P: [u32; 2] = [2560, 1440];

impl Mode {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "dlaa" => Mode::Dlaa,
            "quality" => Mode::Quality,
            "balanced" => Mode::Balanced,
            "performance" => Mode::Performance,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Dlaa => "dlaa",
            Mode::Quality => "quality",
            Mode::Balanced => "balanced",
            Mode::Performance => "performance",
        }
    }

    /// The scene size for a 2560x1440 output: DLSS's optimal render size for
    /// the mode as the 310 SDK's `slDLSSGetOptimalSettings` reports it
    /// (ratios 1, 0.667, 0.58, 0.5). The image is patched before there is a
    /// device to ask; the run checks the library's answer against these.
    pub fn render_1440p(self) -> [u32; 2] {
        match self {
            Mode::Dlaa => [2560, 1440],
            Mode::Quality => [1707, 960],
            Mode::Balanced => [1485, 835],
            Mode::Performance => [1280, 720],
        }
    }

    /// The scale the title's render size code and temporal pass are patched
    /// to: the title truncates scale times the output size, so the scale is
    /// half a pixel above the wanted width (the height then also lands on
    /// the wanted size; see the tests). 1.0 for DLAA.
    pub fn scale(self) -> f32 {
        match self {
            Mode::Dlaa => 1.0,
            _ => (self.render_1440p()[0] as f32 + 0.5) / OUTPUT_1440P[0] as f32,
        }
    }

    /// The scene size for any output: the 310 SDK's ratios (1, 2/3, 0.58,
    /// 0.5); 2560x1440 at Quality for a 3840x2160 output, as stock Series X.
    pub fn render_for(self, output: [u32; 2]) -> [u32; 2] {
        if output == OUTPUT_1440P {
            return self.render_1440p();
        }
        let ratio = match self {
            Mode::Dlaa => return output,
            Mode::Quality => 2.0 / 3.0,
            Mode::Balanced => 0.58,
            Mode::Performance => 0.5,
        };
        output.map(|v| (f64::from(v) * ratio).round() as u32)
    }

    /// [`Self::scale`] for any output: half a pixel above the wanted width.
    pub fn scale_for(self, output: [u32; 2]) -> f32 {
        match self {
            Mode::Dlaa => 1.0,
            _ => (self.render_for(output)[0] as f32 + 0.5) / output[0] as f32,
        }
    }

    /// The title's render size of `output` at [`Self::scale`] (truncated, as
    /// its sizing code does).
    pub fn title_render(self, output: [u32; 2]) -> [u32; 2] {
        output.map(|v| (v as f32 * self.scale()) as u32)
    }

    /// The FidelityFX quality mode of the same ratio, which the title notes
    /// (native AA, quality, balanced, performance).
    pub fn ffx_mode(self) -> u8 {
        match self {
            Mode::Dlaa => 0,
            Mode::Quality => 1,
            Mode::Balanced => 2,
            Mode::Performance => 3,
        }
    }

    /// The `sl::DLSSMode`.
    pub fn sl_mode(self) -> u32 {
        match self {
            Mode::Dlaa => abi::DLSS_DLAA,
            Mode::Quality => abi::DLSS_MAX_QUALITY,
            Mode::Balanced => abi::DLSS_BALANCED,
            Mode::Performance => abi::DLSS_MAX_PERFORMANCE,
        }
    }
}

/// The switches (`VICTORY_DLSS=<mode>` and the rest), read from `var`.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// `VICTORY_DLSS=dlaa|quality|balanced|performance`.
    pub mode: Option<Mode>,
    /// `VICTORY_DLSS` set to something else than a mode, `0` or nothing.
    pub unknown: Option<String>,
    /// `VICTORY_STREAMLINE_DIR`.
    pub dir: Option<std::path::PathBuf>,
    /// `VICTORY_DLSS_JITTER` and `VICTORY_DLSS_MV`: sign or scale fixes.
    pub jitter: [f32; 2],
    pub mvec: [f32; 2],
    /// `VICTORY_DLSS_REACTIVE=0`: the reactive mask is not given to DLSS.
    pub reactive: bool,
    /// `VICTORY_STREAMLINE_LOG=<folder>`: Streamline's own log there, verbose.
    pub log_dir: Option<std::path::PathBuf>,
    /// `VICTORY_DLSS_PRESET=<letter>`: the DLSS model preset for every mode (`sl::DLSSPreset`:
    /// A = 1 ... O = 15; K and later are the transformer models), 0 (unset): the library's default.
    pub preset: u32,
}

/// `VICTORY_DLSS_PRESET`'s letter as `sl::DLSSPreset` (A = 1, B = 2, ...), 0 for none or another value.
pub fn preset(value: Option<&str>) -> u32 {
    match value.map(|v| v.trim().to_ascii_uppercase()).as_deref() {
        Some(v) if v.len() == 1 && ("A"..="O").contains(&v) => u32::from(v.as_bytes()[0] - b'A') + 1,
        _ => 0,
    }
}

impl Asked {
    pub fn from_env() -> Self {
        Self::from(|name| std::env::var(name).ok())
    }

    pub fn from(var: impl Fn(&str) -> Option<String>) -> Self {
        let dlss = var("VICTORY_DLSS").map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty() && v != "0");
        let folder = |name: &str| {
            var(name).filter(|v| !v.trim().is_empty() && v.trim() != "0").map(|v| std::path::PathBuf::from(v.trim()))
        };
        Asked {
            mode: dlss.as_deref().and_then(Mode::from_name),
            unknown: dlss.filter(|v| Mode::from_name(v).is_none()),
            dir: folder("VICTORY_STREAMLINE_DIR"),
            jitter: pair(var("VICTORY_DLSS_JITTER").as_deref()),
            mvec: pair(var("VICTORY_DLSS_MV").as_deref()),
            reactive: var("VICTORY_DLSS_REACTIVE").is_none_or(|v| v.trim() != "0"),
            log_dir: folder("VICTORY_STREAMLINE_LOG"),
            preset: preset(var("VICTORY_DLSS_PRESET").as_deref()),
        }
    }
}

// FidelityFX API upscale flags (`FFX_UPSCALE_ENABLE_*`), the context's.
pub const FFX_HIGH_DYNAMIC_RANGE: u32 = 1 << 0;
pub const FFX_DISPLAY_RESOLUTION_MOTION_VECTORS: u32 = 1 << 1;
pub const FFX_MOTION_VECTORS_JITTER_CANCELLATION: u32 = 1 << 2;
pub const FFX_DEPTH_INVERTED: u32 = 1 << 3;
pub const FFX_DEPTH_INFINITE: u32 = 1 << 4;
pub const FFX_AUTO_EXPOSURE: u32 = 1 << 5;

// The resources of a FidelityFX upscale dispatch, in its order.
pub const COLOUR: usize = 0;
pub const DEPTH: usize = 1;
pub const MOTION: usize = 2;
pub const EXPOSURE: usize = 3;
pub const REACTIVE: usize = 4;
/// Transparency and composition mask: DLSS has no input for it.
pub const TRANSPARENCY: usize = 5;
pub const OUTPUT: usize = 6;

/// A FidelityFX resource state as the host resource state it means (as the
/// PC backend reads it); `None` for generic read and indirect arguments,
/// which a texture DLSS reads cannot be in. (From DexNom's `fidelityfx.rs`,
/// through foxhound.)
pub fn host_state(state: u32) -> Option<u32> {
    Some(match state {
        0x1 | 0x80 => 0,  // common, present
        0x2 => 0x8,       // unordered access
        0x4 => 0x40,      // compute read
        0x8 => 0x80,      // pixel read
        0xc => 0xc0,      // both
        0x10 => 0x800,    // copy source
        0x20 => 0x400,    // copy destination
        0x100 => 0x4,     // render target
        0x200 => 0x10,    // depth write
        _ => return None, // generic read, indirect arguments
    })
}

/// The host state DLSS is told an input is in: the one the title gave, or,
/// where that cannot be a texture's, shader resource.
pub fn input_state(ffx_state: u32) -> u32 {
    host_state(ffx_state).filter(|&s| s != 0x800 && s != 0x400 && s != 0).unwrap_or(0xc0)
}

/// The host state DLSS is told the output is in: the one the title gave if
/// that is unordered access, else unordered access.
pub fn output_state(ffx_state: u32) -> u32 {
    host_state(ffx_state).filter(|&s| s == 0x8).unwrap_or(0x8)
}

/// What an upscaling says of the camera, and of how to read its inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub jitter: [f32; 2],
    /// Multiplies the motion vectors into render pixels (FidelityFX).
    pub motion_scale: [f32; 2],
    pub render: [u32; 2],
    pub output: [u32; 2],
    pub near: f32,
    pub far: f32,
    pub fov_y: f32,
    pub reset: bool,
    /// The context's creation flags (`FFX_*` above).
    pub flags: u32,
}

impl Camera {
    pub fn depth_inverted(&self) -> bool {
        self.flags & FFX_DEPTH_INVERTED != 0
    }

    pub fn display_motion_vectors(&self) -> bool {
        self.flags & FFX_DISPLAY_RESOLUTION_MOTION_VECTORS != 0
    }

    pub fn auto_exposure(&self) -> bool {
        self.flags & FFX_AUTO_EXPOSURE != 0
    }

    /// The size the motion vectors cover.
    pub fn motion_size(&self) -> [u32; 2] {
        if self.display_motion_vectors() { self.output } else { self.render }
    }

    /// Streamline's motion vector scale: it multiplies by the render size
    /// itself before handing the scale to DLSS, which then gets FidelityFX's
    /// scale back.
    pub fn mvec_scale(&self, multiplier: [f32; 2]) -> [f32; 2] {
        let size = self.motion_size();
        [0, 1].map(|i| self.motion_scale[i] * multiplier[i] / size[i].max(1) as f32)
    }

    /// The common constants of a frame. The title names no camera matrices:
    /// the projection is made of the field of view, the aspect and the depth
    /// range it gives; camera motion is in the motion vectors, so the
    /// clip-to-previous-clip matrices stay the identity and the camera stands
    /// at the origin looking down +z. (DLSS Super Resolution reads none of
    /// the matrices.) Near and far are passed as the title names them, as
    /// foxhound does for DLSS.
    pub fn constants(&self, jitter_multiplier: [f32; 2], mvec_multiplier: [f32; 2]) -> abi::Constants {
        let aspect = self.render[0].max(1) as f32 / self.render[1].max(1) as f32;
        let view_to_clip = projection(self.near, self.far, self.fov_y, aspect, self.depth_inverted());
        let clip_to_view = invert(&view_to_clip).unwrap_or(IDENTITY);
        abi::Constants {
            base: abi::BaseStructure::new(abi::CONSTANTS, 2),
            camera_view_to_clip: view_to_clip,
            clip_to_camera_view: clip_to_view,
            clip_to_lens_clip: IDENTITY,
            clip_to_prev_clip: IDENTITY,
            prev_clip_to_clip: IDENTITY,
            jitter_offset: [self.jitter[0] * jitter_multiplier[0], self.jitter[1] * jitter_multiplier[1]],
            mvec_scale: self.mvec_scale(mvec_multiplier),
            camera_pinhole_offset: [0.0, 0.0],
            camera_pos: [0.0, 0.0, 0.0],
            camera_up: [0.0, 1.0, 0.0],
            camera_right: [1.0, 0.0, 0.0],
            camera_fwd: [0.0, 0.0, 1.0],
            camera_near: self.near,
            camera_far: self.far,
            camera_fov: self.fov_y,
            camera_aspect_ratio: aspect,
            motion_vectors_invalid_value: 0.0,
            depth_inverted: abi::boolean(self.depth_inverted()),
            camera_motion_included: abi::TRUE,
            motion_vectors_3d: abi::FALSE,
            reset: abi::boolean(self.reset),
            orthographic_projection: abi::FALSE,
            motion_vectors_dilated: abi::FALSE,
            motion_vectors_jittered: abi::boolean(self.flags & FFX_MOTION_VECTORS_JITTER_CANCELLATION != 0),
            min_relative_linear_depth_object_separation: 40.0,
        }
    }
}

/// Why DLSS in `mode` cannot take an upscaling of these sizes, if it
/// cannot: DLAA needs the scene at the output's size, the other modes a
/// scene no larger than the output.
pub fn refusal(mode: Mode, camera: &Camera) -> Option<&'static str> {
    if camera.render.contains(&0) || camera.output.contains(&0) {
        Some("an empty render or output size")
    } else if mode == Mode::Dlaa && camera.render != camera.output {
        Some("the render size is not the output size (DLAA)")
    } else if camera.render[0] > camera.output[0] || camera.render[1] > camera.output[1] {
        Some("the render size is larger than the output")
    } else {
        None
    }
}

/// Which textures of an upscaling DLSS is tagged with, as what buffer and of
/// which size: colour, depth and motion vectors always; the exposure
/// texture only without auto exposure; the reactive mask as DLSS's bias
/// hint unless `reactive` is off; the output. `present[i]`: the dispatch
/// names resource `i`. Resource 5 (transparency and composition) is not
/// given: DLSS has no such input.
pub fn tags(camera: &Camera, present: [bool; 7], reactive: bool) -> Vec<(usize, u32, [u32; 2])> {
    let wanted = [
        (COLOUR, abi::BUFFER_SCALING_INPUT_COLOR, camera.render),
        (DEPTH, abi::BUFFER_DEPTH, camera.render),
        (MOTION, abi::BUFFER_MOTION_VECTORS, camera.motion_size()),
        (EXPOSURE, abi::BUFFER_EXPOSURE, [1, 1]),
        (REACTIVE, abi::BUFFER_BIAS_CURRENT_COLOR_HINT, camera.render),
        (OUTPUT, abi::BUFFER_SCALING_OUTPUT_COLOR, camera.output),
    ];
    wanted
        .into_iter()
        .filter(|&(i, _, _)| present[i])
        .filter(|&(i, _, _)| i != EXPOSURE || !camera.auto_exposure())
        .filter(|&(i, _, _)| i != REACTIVE || reactive)
        .collect()
}

pub const IDENTITY: abi::Float4x4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// A left-handed perspective projection in Streamline's layout (row vectors,
/// rows as stored): depth 0 at `near` and 1 at `far`, or reversed; a far
/// plane past 1e30 (or not finite) is at infinity. Degenerate inputs give
/// the identity.
pub fn projection(near: f32, far: f32, fov_y: f32, aspect: f32, inverted: bool) -> abi::Float4x4 {
    if !(near > 0.0 && fov_y > 0.0 && fov_y < std::f32::consts::PI && aspect > 0.0) || near.is_nan() {
        return IDENTITY;
    }
    let y = 1.0 / (fov_y * 0.5).tan();
    let x = y / aspect;
    let infinite = !far.is_finite() || far > 1e30 || far <= near;
    let (a, b) = match (infinite, inverted) {
        (false, false) => (far / (far - near), -near * far / (far - near)),
        (false, true) => (near / (near - far), far * near / (far - near)),
        (true, false) => (1.0, -near),
        (true, true) => (0.0, near),
    };
    [[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, a, 1.0], [0.0, 0.0, b, 0.0]]
}

/// A 4x4 inverse by Gauss-Jordan elimination; `None` if singular.
pub fn invert(m: &abi::Float4x4) -> Option<abi::Float4x4> {
    let mut a: [[f64; 8]; 4] = std::array::from_fn(|r| {
        std::array::from_fn(|c| if c < 4 { f64::from(m[r][c]) } else if c - 4 == r { 1.0 } else { 0.0 })
    });
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        if a[pivot][col].abs() < 1e-30 || !a[pivot][col].is_finite() {
            return None;
        }
        a.swap(col, pivot);
        let p = a[col][col];
        for v in &mut a[col] {
            *v /= p;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                for c in 0..8 {
                    a[r][c] -= f * a[col][c];
                }
            }
        }
    }
    Some(std::array::from_fn(|r| std::array::from_fn(|c| a[r][c + 4] as f32)))
}

/// `"x,y"` as two multipliers (`VICTORY_DLSS_JITTER`, `VICTORY_DLSS_MV`):
/// what a run may have to flip; unset or malformed is `[1, 1]`.
pub fn pair(value: Option<&str>) -> [f32; 2] {
    let Some(value) = value else { return [1.0, 1.0] };
    let mut parts = value.split(',').map(|p| p.trim().parse::<f32>());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(x)), Some(Ok(y)), None) if x.is_finite() && y.is_finite() => [x, y],
        _ => [1.0, 1.0],
    }
}

/// Card time of an evaluation from its two timestamps, in ms; `None` when
/// the pair was not written (zeros) or is out of order.
pub fn stamp_ms(begin: u64, end: u64, ticks_per_second: u64) -> Option<f64> {
    (begin != 0 && end > begin && ticks_per_second > 0).then(|| (end - begin) as f64 * 1000.0 / ticks_per_second as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |name| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn switches_are_off_by_default() {
        let a = Asked::from(env(&[]));
        assert_eq!(a.mode, None);
        assert_eq!(a.unknown, None);
        assert_eq!(a.dir, None);
        assert_eq!((a.jitter, a.mvec, a.reactive), ([1.0, 1.0], [1.0, 1.0], true));
        assert_eq!(Asked::from(env(&[("VICTORY_DLSS", "0")])).mode, None);
        let a = Asked::from(env(&[("VICTORY_DLSS", " DLAA "), ("VICTORY_STREAMLINE_DIR", r"D:\sl\bin\x64")]));
        assert!(a.mode == Some(Mode::Dlaa) && a.unknown.is_none());
        assert_eq!(a.dir.as_deref(), Some(std::path::Path::new(r"D:\sl\bin\x64")));
        for (name, mode) in [("quality", Mode::Quality), ("Balanced", Mode::Balanced), ("performance", Mode::Performance)] {
            let a = Asked::from(env(&[("VICTORY_DLSS", name)]));
            assert_eq!((a.mode, a.unknown), (Some(mode), None));
        }
        // Anything else is named, and stays off.
        let a = Asked::from(env(&[("VICTORY_DLSS", "ultraperformance")]));
        assert_eq!(a.mode, None);
        assert_eq!(a.unknown.as_deref(), Some("ultraperformance"));
        assert_eq!(Asked::from(env(&[("VICTORY_DLSS", "1")])).mode, None);
        assert!(!Asked::from(env(&[("VICTORY_DLSS_REACTIVE", "0")])).reactive);
    }

    #[test]
    fn only_nvidia_signs() {
        assert!(nvidia_signer(&["NVIDIA Corporation"]));
        assert!(nvidia_signer(&["Some CA", " nvidia corporation "]));
        assert!(!nvidia_signer(&["Microsoft Corporation"]));
        assert!(!nvidia_signer(&["NVIDIA Corporation Ltd"]));
        assert!(!nvidia_signer(&["Not NVIDIA Corporation"]));
        assert!(!nvidia_signer(&[]));
        assert_eq!(REQUIRED_FILES[0], "sl.interposer.dll");
    }

    #[test]
    fn states_read_as_the_pc_backend_reads_them() {
        assert_eq!(host_state(0xc), Some(0xc0));
        assert_eq!(host_state(0x2), Some(0x8));
        assert_eq!(host_state(0x200), Some(0x10));
        assert_eq!(host_state(0x14), None);
        assert_eq!(input_state(0x14), 0xc0);
        assert_eq!(input_state(0x10), 0xc0);
        assert_eq!(input_state(0x4), 0x40);
        assert_eq!(input_state(0x200), 0x10);
        assert_eq!(output_state(0x2), 0x8);
        assert_eq!(output_state(0x100), 0x8);
    }

    fn camera(flags: u32) -> Camera {
        Camera {
            jitter: [0.25, -0.5],
            motion_scale: [2560.0, 1440.0],
            render: [2560, 1440],
            output: [2560, 1440],
            near: 10_000.0,
            far: 0.15,
            fov_y: 1.0,
            reset: true,
            flags,
        }
    }

    /// The dispatch's textures as DLSS's tags: what each FidelityFX slot
    /// becomes, and which are left out.
    #[test]
    fn dispatch_textures_map_to_dlss_tags() {
        let all = [true; 7];
        let c = camera(FFX_DEPTH_INVERTED);
        assert_eq!(
            tags(&c, all, true),
            vec![
                (COLOUR, abi::BUFFER_SCALING_INPUT_COLOR, [2560, 1440]),
                (DEPTH, abi::BUFFER_DEPTH, [2560, 1440]),
                (MOTION, abi::BUFFER_MOTION_VECTORS, [2560, 1440]),
                (EXPOSURE, abi::BUFFER_EXPOSURE, [1, 1]),
                (REACTIVE, abi::BUFFER_BIAS_CURRENT_COLOR_HINT, [2560, 1440]),
                (OUTPUT, abi::BUFFER_SCALING_OUTPUT_COLOR, [2560, 1440]),
            ]
        );
        // Auto exposure: no exposure texture; reactive off: no hint; the
        // transparency mask is never given.
        let c = camera(FFX_AUTO_EXPOSURE);
        let kinds: Vec<usize> = tags(&c, all, false).iter().map(|t| t.0).collect();
        assert_eq!(kinds, vec![COLOUR, DEPTH, MOTION, OUTPUT]);
        // A slot the dispatch leaves empty is not tagged.
        let mut some = all;
        some[REACTIVE] = false;
        some[EXPOSURE] = false;
        assert_eq!(tags(&camera(0), some, true).len(), 4);
    }

    #[test]
    fn modes_take_their_sizes() {
        assert_eq!(refusal(Mode::Dlaa, &camera(0)), None);
        let mut c = camera(0);
        c.render = [1707, 960];
        assert!(refusal(Mode::Dlaa, &c).is_some());
        assert_eq!(refusal(Mode::Quality, &c), None);
        c.render = [2561, 1440];
        assert!(refusal(Mode::Quality, &c).is_some());
        c.render = [0, 1440];
        assert_eq!(refusal(Mode::Balanced, &c), Some("an empty render or output size"));
    }

    /// The patched scale makes the title's truncated sizes land exactly on
    /// DLSS's optimal render size for each mode, both ways.
    #[test]
    fn mode_scales_land_on_the_optimal_sizes() {
        for mode in [Mode::Dlaa, Mode::Quality, Mode::Balanced, Mode::Performance] {
            assert_eq!(mode.title_render(OUTPUT_1440P), mode.render_1440p(), "{mode:?}");
            assert_eq!(Mode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(Mode::Dlaa.scale(), 1.0);
        assert!((Mode::Quality.scale() - 0.667).abs() < 0.001);
        assert!((Mode::Balanced.scale() - 0.5803).abs() < 0.001);
        assert!((Mode::Performance.scale() - 0.5002).abs() < 0.001);
        assert_eq!(
            [Mode::Dlaa, Mode::Quality, Mode::Balanced, Mode::Performance].map(Mode::sl_mode),
            [abi::DLSS_DLAA, abi::DLSS_MAX_QUALITY, abi::DLSS_BALANCED, abi::DLSS_MAX_PERFORMANCE]
        );
        assert_eq!(Mode::Balanced.ffx_mode(), 2);
    }

    #[test]
    fn constants_follow_the_upscaling() {
        let c = camera(FFX_HIGH_DYNAMIC_RANGE | FFX_DEPTH_INVERTED | FFX_AUTO_EXPOSURE).constants([1.0, 1.0], [1.0, 1.0]);
        // Motion vectors in render pixels scaled back to [-1, 1] by Streamline.
        assert_eq!(c.mvec_scale, [1.0, 1.0]);
        assert_eq!(c.jitter_offset, [0.25, -0.5]);
        assert_eq!((c.depth_inverted, c.reset, c.camera_motion_included), (abi::TRUE, abi::TRUE, abi::TRUE));
        assert_eq!(c.motion_vectors_jittered, abi::FALSE);
        // As the title names them (far first), as foxhound gives DLSS.
        assert_eq!((c.camera_near, c.camera_far), (10_000.0, 0.15));
        let flipped = camera(FFX_MOTION_VECTORS_JITTER_CANCELLATION).constants([-1.0, 1.0], [1.0, -2.0]);
        assert_eq!(flipped.jitter_offset, [-0.25, -0.5]);
        assert_eq!(flipped.mvec_scale, [1.0, -2.0]);
        assert_eq!(flipped.depth_inverted, abi::FALSE);
        assert_eq!(flipped.motion_vectors_jittered, abi::TRUE);
        let mut display = camera(FFX_DISPLAY_RESOLUTION_MOTION_VECTORS);
        display.output = [3840, 2160];
        assert_eq!(display.motion_size(), [3840, 2160]);
        assert_eq!(display.mvec_scale([1.0, 1.0]), [2560.0 / 3840.0, 1440.0 / 2160.0]);
    }

    #[test]
    fn projections_place_near_and_far() {
        let depth = |m: &abi::Float4x4, z: f32| (z * m[2][2] + m[3][2]) / (z * m[2][3] + m[3][3]);
        let standard = projection(0.5, 100.0, 1.2, 16.0 / 9.0, false);
        assert!((depth(&standard, 0.5) - 0.0).abs() < 1e-5);
        assert!((depth(&standard, 100.0) - 1.0).abs() < 1e-5);
        let reversed = projection(0.5, 100.0, 1.2, 16.0 / 9.0, true);
        assert!((depth(&reversed, 0.5) - 1.0).abs() < 1e-5);
        assert!((depth(&reversed, 100.0) - 0.0).abs() < 1e-5);
        assert_eq!(projection(0.0, 100.0, 1.2, 1.0, false), IDENTITY);
        let inverse = invert(&standard).unwrap();
        let product: abi::Float4x4 =
            std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| standard[r][k] * inverse[k][c]).sum()));
        for (r, row) in product.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                let want = if r == c { 1.0 } else { 0.0 };
                assert!((v - want).abs() < 1e-4, "{r} {c} {v}");
            }
        }
        assert_eq!(invert(&[[0.0; 4]; 4]), None);
    }

    #[test]
    fn multiplier_pairs_and_stamps() {
        assert_eq!(pair(None), [1.0, 1.0]);
        assert_eq!(pair(Some("-1, 1")), [-1.0, 1.0]);
        assert_eq!(pair(Some("1")), [1.0, 1.0]);
        assert_eq!(pair(Some("1,2,3")), [1.0, 1.0]);
        assert_eq!(pair(Some("x,1")), [1.0, 1.0]);
        assert_eq!(stamp_ms(1_000, 11_000, 10_000_000), Some(1.0));
        assert_eq!(stamp_ms(0, 11_000, 10_000_000), None);
        assert_eq!(stamp_ms(11_000, 1_000, 10_000_000), None);
    }
    #[test]
    fn four_k_output_renders_at_stock_sizes() {
        let out = [3840, 2160];
        assert_eq!(Mode::Quality.render_for(out), [2560, 1440]);
        assert_eq!(Mode::Performance.render_for(out), [1920, 1080]);
        for mode in [Mode::Quality, Mode::Performance] {
            let s = mode.scale_for(out);
            assert_eq!(out.map(|v| (v as f32 * s) as u32), mode.render_for(out), "{mode:?}");
        }
        assert_eq!(Mode::Quality.scale_for(OUTPUT_1440P), Mode::Quality.scale());
    }
}
