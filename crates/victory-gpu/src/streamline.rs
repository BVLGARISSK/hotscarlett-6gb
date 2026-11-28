//! (fox DLSS) NVIDIA DLAA (DLSS Super Resolution at the output's size)
//! through NVIDIA Streamline, loaded at run time from a folder the user
//! names; off by default. Ported from foxhound (`victory-gpu/src/streamline.rs`,
//! its DLSS part; no frame generation, Reflex, latency markers, swap chain
//! proxies or present hooks).
//!
//! - `VICTORY_DLSS=dlaa`: the title's FidelityFX upscale dispatch (its
//!   `ffxDispatch`, served by `victory_hle::modules::fidelityfx`) is done by
//!   DLSS instead, from the same colour, depth, motion vectors (exposure,
//!   reactive mask) into the same output, at the same place of the title's
//!   command list. The scene is drawn at the output's size (the app patches
//!   the title for a 2560x1440 output and scene, `native_1440p`).
//! - `VICTORY_STREAMLINE_DIR=<folder>`: where `sl.interposer.dll`,
//!   `sl.common.dll`, `sl.dlss.dll` and `nvngx_dlss.dll` are. Each must be
//!   validly signed with a certificate issued to NVIDIA Corporation (checked
//!   offline before anything is loaded); otherwise nothing is loaded.
//!
//! Every check that can fail before the title runs is made in [`init`], which
//! the app calls before it patches the title onto its FidelityFX path: if it
//! fails, the title is left on its own temporal pass, untouched. Streamline
//! is used with manual hooking: nothing of D3D12 or DXGI is hooked; it is
//! given the host device and records into our host lists.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub(crate) mod abi;
pub mod plan;

pub use plan::{Asked, COLOUR, DEPTH, EXPOSURE, MOTION, OUTPUT, REACTIVE};

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::object::Object;

/// The project id NGX is given (engine "custom", no NVIDIA application id).
const PROJECT_ID: &CStr = c"6f0d7b2e-3a41-4c1e-9b57-2d8e4f1a9c30";
const ENGINE_VERSION: &CStr = c"VIctory 0.1";
/// The viewport of the upscaling.
const VIEWPORT_DLSS: u32 = 1;

/// One upscaling the title asked for: a FidelityFX `ffxDispatch` of an
/// upscale, in its own terms (`victory_hle::modules::fidelityfx` reads it).
#[derive(Clone, Copy, Debug)]
pub struct Upscale {
    /// The FidelityFX context.
    pub context: usize,
    /// The title's command list.
    pub list: *const Object,
    /// Colour, depth, motion vectors, exposure, reactive mask, transparency
    /// and composition mask, output: the title's resource (null if none) and
    /// the FidelityFX state it is in.
    pub resources: [(*const Object, u32); 7],
    pub camera: plan::Camera,
    pub pre_exposure: f32,
    pub frame_ms: f32,
}

// SAFETY: pointers to title objects that live until the list has run (the
// title's part, as on the console); nothing else is shared.
unsafe impl Send for Upscale {}

/// What became of an upscaling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// DLSS does it: the title's own must not run.
    Dlss,
    /// Not taken: the title's own runs. Why, for the log.
    No(&'static str),
}

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

struct Library(windows_sys::Win32::Foundation::HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: this owns the reference LoadLibraryExW took.
        unsafe { windows_sys::Win32::Foundation::FreeLibrary(self.0) };
    }
}

// SAFETY: a module handle.
unsafe impl Send for Library {}
// SAFETY: as above.
unsafe impl Sync for Library {}

/// The library's exported functions.
struct Sl {
    _library: Library,
    init: abi::SlInit,
    is_feature_supported: abi::SlIsFeatureSupported,
    evaluate_feature: abi::SlEvaluateFeature,
    free_resources: abi::SlFreeResources,
    get_feature_requirements: abi::SlGetFeatureRequirements,
    get_feature_version: abi::SlGetFeatureVersion,
    set_constants: abi::SlSetConstants,
    get_feature_function: abi::SlGetFeatureFunction,
    get_new_frame_token: abi::SlGetNewFrameToken,
    set_d3d_device: abi::SlSetD3DDevice,
}

static SL: OnceLock<Sl> = OnceLock::new();
/// The switches, once Streamline is loaded and DLSS is supported here.
static PLAN: OnceLock<Asked> = OnceLock::new();
/// Why DLSS is not active, once (the per-second line names it once more).
static FALLBACK: OnceLock<String> = OnceLock::new();

/// Set once the device is handed over.
static SET_OPTIONS: OnceLock<abi::SlDlssSetOptions> = OnceLock::new();
static OPTIMAL: OnceLock<abi::SlDlssGetOptimalSettings> = OnceLock::new();
/// DLSS's optimal render size for the asked mode at the first output, and
/// its allowed range (min, max), once asked.
static OPTIMAL_SIZE: OnceLock<Option<([u32; 2], [u32; 2], [u32; 2])>> = OnceLock::new();
static DLSS_READY: AtomicBool = AtomicBool::new(false);
/// Streamline's and NGX's versions of DLSS, for the first evaluation's line.
static VERSIONS: OnceLock<(String, String)> = OnceLock::new();

/// The sizes the last options named (another one names them again).
static LAST: Mutex<Option<([u32; 2], [u32; 2])>> = Mutex::new(None);

// Since the last frame-rate line: upscalings done by DLSS, failed, left to
// the title; in all.
static EVALUATED: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static FORWARDED: AtomicU64 = AtomicU64::new(0);
static EVALUATED_ALL: AtomicU64 = AtomicU64::new(0);
/// Upscalings noted so far (their ids).
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Notes why DLSS stays off, once, as a warning.
fn fall_back(why: String) {
    tracing::warn!("DLSS not active: {why}; the title keeps its own anti-aliasing");
    let _ = FALLBACK.set(why);
}

/// DLSS was asked for and cannot be had for `why` (found by the app before
/// Streamline is looked at): named once, as [`init`]'s reasons are.
pub fn refuse(why: String) {
    fall_back(why);
}

/// Loads Streamline from `asked.dir` for DLAA, if `asked` asks for it, and
/// checks DLSS is supported on this GPU; call once, before the host device
/// is made and before the title's imports are bound or its image patched.
/// True if DLSS can take the title's upscalings; false, with the reason
/// logged once, otherwise (nothing is changed then).
pub fn init(asked: &Asked) -> bool {
    if let Some(other) = &asked.unknown {
        fall_back(format!("VICTORY_DLSS={other}: not one of dlaa, quality, balanced, performance"));
        return false;
    }
    if asked.mode.is_none() {
        return false;
    }
    match load_and_init(asked) {
        Ok(()) => true,
        Err(why) => {
            fall_back(why);
            false
        }
    }
}

fn load_and_init(asked: &Asked) -> Result<(), String> {
    let dir = asked.dir.as_deref().ok_or("VICTORY_STREAMLINE_DIR is not set")?;
    let dir = std::path::absolute(dir).map_err(|e| format!("VICTORY_STREAMLINE_DIR: {e}"))?;
    let missing: Vec<&str> = plan::REQUIRED_FILES.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
    if !missing.is_empty() {
        return Err(format!("{} missing in {}", missing.join(", "), dir.display()));
    }
    for file in plan::REQUIRED_FILES {
        verify_signature(&dir.join(file))?;
    }
    let path = dir.join(plan::REQUIRED_FILES[0]);
    let sl = load(&path)?;
    let sl = SL.get_or_init(|| sl);
    let dir_wide: Vec<u16> = wide(&dir);
    let paths = [dir_wide.as_ptr()];
    let log_wide = asked.log_dir.as_deref().map(wide);
    let features = [abi::FEATURE_DLSS];
    let preferences = abi::Preferences {
        base: abi::BaseStructure::new(abi::PREFERENCES, 1),
        show_console: false,
        log_level: if asked.log_dir.is_some() { abi::LOG_VERBOSE } else { abi::LOG_DEFAULT },
        paths_to_plugins: paths.as_ptr(),
        num_paths_to_plugins: 1,
        path_to_logs_and_data: log_wide.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
        allocate_callback: std::ptr::null(),
        release_callback: std::ptr::null(),
        log_message_callback: Some(log_message),
        // No downloads (OTA) and no hooks: only what is in the folder runs.
        flags: abi::DISABLE_CL_STATE_TRACKING
            | abi::DISABLE_DEBUG_TEXT
            | abi::USE_MANUAL_HOOKING
            | abi::USE_FRAME_BASED_RESOURCE_TAGGING,
        features_to_load: features.as_ptr(),
        num_features_to_load: features.len() as u32,
        application_id: 0,
        engine: abi::ENGINE_CUSTOM,
        engine_version: ENGINE_VERSION.as_ptr(),
        project_id: PROJECT_ID.as_ptr(),
        render_api: abi::RENDER_API_D3D12,
    };
    // SAFETY: a filled preferences structure; the library copies what it keeps.
    let code = unsafe { (sl.init)(&preferences, abi::SDK_VERSION) };
    if code != 0 {
        return Err(format!("slInit failed: {} ({code})", abi::result_name(code)));
    }
    let adapter = default_adapter().ok_or("no adapter")?;
    let info = abi::AdapterInfo {
        base: abi::BaseStructure::new(abi::ADAPTER_INFO, 1),
        device_luid: std::ptr::from_ref(&adapter.1).cast(),
        device_luid_size: size_of_val(&adapter.1) as u32,
        vk_physical_device: std::ptr::null_mut(),
    };
    // SAFETY: an adapter description that lives through the call.
    let code = unsafe { (sl.is_feature_supported)(abi::FEATURE_DLSS, &info) };
    let requirements = requirements(sl);
    if code != 0 {
        return Err(format!(
            "DLSS Super Resolution is not supported on {}: {} ({code}); {requirements}",
            adapter.0,
            abi::result_name(code)
        ));
    }
    tracing::info!(
        library = %path.display(),
        sdk = abi::SDK_NAME,
        adapter = adapter.0,
        requirements,
        "Streamline loaded (manual hooking, no downloads); DLSS Super Resolution is supported"
    );
    let _ = PLAN.set(asked.clone());
    Ok(())
}

/// What DLSS needs of the PC and what it found, for the log.
fn requirements(sl: &Sl) -> String {
    // SAFETY: plain data; pointers null, counts zero.
    let mut r: abi::FeatureRequirements = unsafe { std::mem::zeroed() };
    r.base = abi::BaseStructure::new(abi::FEATURE_REQUIREMENTS, 2);
    // SAFETY: a structure to fill.
    if unsafe { (sl.get_feature_requirements)(abi::FEATURE_DLSS, &mut r) } != 0 {
        return "requirements unknown".into();
    }
    format!(
        "OS {} (needs {}), driver {} (needs {}){}",
        r.os_version_detected,
        r.os_version_required,
        r.driver_version_detected,
        r.driver_version_required,
        if r.flags & abi::REQUIRES_HARDWARE_SCHEDULING != 0 { ", hardware GPU scheduling" } else { "" },
    )
}

unsafe extern "C" fn log_message(kind: u32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: a NUL-terminated message for the call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    let text = text.trim_end();
    // (Every plugin in the folder that was not asked for says so.)
    let noise = text.contains("since it is was not requested by the host");
    match kind {
        abi::LOG_ERROR => tracing::error!(target: "streamline", "{text}"),
        abi::LOG_WARN if !noise => tracing::warn!(target: "streamline", "{text}"),
        _ => tracing::debug!(target: "streamline", "{text}"),
    }
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// The adapter a device made with no adapter named is on (the first), its
/// name and LUID.
fn default_adapter() -> Option<(String, windows::Win32::Foundation::LUID)> {
    use windows::Win32::Graphics::Dxgi::*;
    // SAFETY: plain DXGI queries.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let adapter = factory.EnumAdapters1(0).ok()?;
        let desc = adapter.GetDesc1().ok()?;
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        Some((String::from_utf16_lossy(&desc.Description[..len]), desc.AdapterLuid))
    }
}

/// The Authenticode signature of `path`, checked without going online: it
/// must be valid and chain to a trusted root (`WinVerifyTrust`), and its
/// signing certificate must be issued to NVIDIA Corporation (a file validly
/// signed by anyone else is refused, unlike foxhound's check).
fn verify_signature(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_ATTR_TYPE, CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::*;
    let file = wide(path);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: filled structures that live through the calls.
    let code = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    let mut names: Vec<String> = Vec::new();
    if code == 0 {
        // SAFETY: the state the verification opened; the signer's chain is
        // the provider's until the state is closed below.
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = if provider.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
            if !signer.is_null() && (*signer).csCertChain > 0 && !(*signer).pasCertChain.is_null() {
                let cert = (*(*signer).pasCertChain).pCert;
                if !cert.is_null() {
                    let name = |kind: u32, para: *const c_void| {
                        let mut buf = [0u16; 256];
                        let n = CertGetNameStringW(cert, kind, 0, para, buf.as_mut_ptr(), buf.len() as u32) as usize;
                        String::from_utf16_lossy(&buf[..n.saturating_sub(1).min(buf.len())])
                    };
                    names.push(name(CERT_NAME_SIMPLE_DISPLAY_TYPE, std::ptr::null()));
                    // The subject's organisation (szOID_ORGANIZATION_NAME).
                    names.push(name(CERT_NAME_ATTR_TYPE, c"2.5.4.10".as_ptr().cast()));
                }
            }
        }
    }
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above; closes the state the first call opened.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    if code != 0 {
        return Err(format!("{} is not validly signed ({:#x})", path.display(), code as u32));
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    if !plan::nvidia_signer(&refs) {
        return Err(format!(
            "{} is signed, but not by {} (signer: {})",
            path.display(),
            plan::NVIDIA_SIGNER,
            if refs.is_empty() { "unknown".into() } else { refs.join(" / ") }
        ));
    }
    Ok(())
}

fn load(path: &Path) -> Result<Sl, String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let file = wide(path);
    // Its own folder and System32 only, never the current folder.
    // SAFETY: a NUL-terminated full path.
    let module =
        unsafe { LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(format!("{} did not load ({})", path.display(), std::io::Error::last_os_error()));
    }
    let library = Library(module);
    let find = |name: &CStr| {
        // SAFETY: a loaded module and a NUL-terminated name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("sl.interposer.dll has no {}", name.to_string_lossy()))
    };
    macro_rules! get {
        ($name:literal, $t:ty) => {
            // SAFETY: the export of that name has the header's signature.
            unsafe { std::mem::transmute::<*const c_void, $t>(find($name)?) }
        };
    }
    Ok(Sl {
        init: get!(c"slInit", abi::SlInit),
        is_feature_supported: get!(c"slIsFeatureSupported", abi::SlIsFeatureSupported),
        evaluate_feature: get!(c"slEvaluateFeature", abi::SlEvaluateFeature),
        free_resources: get!(c"slFreeResources", abi::SlFreeResources),
        get_feature_requirements: get!(c"slGetFeatureRequirements", abi::SlGetFeatureRequirements),
        get_feature_version: get!(c"slGetFeatureVersion", abi::SlGetFeatureVersion),
        set_constants: get!(c"slSetConstants", abi::SlSetConstants),
        get_feature_function: get!(c"slGetFeatureFunction", abi::SlGetFeatureFunction),
        get_new_frame_token: get!(c"slGetNewFrameToken", abi::SlGetNewFrameToken),
        set_d3d_device: get!(c"slSetD3DDevice", abi::SlSetD3DDevice),
        _library: library,
    })
}

/// Whether DLSS is to take the title's upscale dispatches (`VICTORY_DLSS=dlaa`,
/// Streamline loaded, DLSS supported): `victory_hle` then puts its own in
/// front of the title's FidelityFX calls.
pub fn upscaling() -> bool {
    PLAN.get().is_some()
}

/// What the panel shows of DLSS when it upscales: the mode's name and the
/// preset letter (`None`: the library's default).
pub fn shown() -> Option<(&'static str, Option<char>)> {
    let asked = PLAN.get()?;
    let mode = asked.mode?;
    let preset = (1..=15).contains(&asked.preset).then(|| char::from(b'A' + (asked.preset - 1) as u8));
    Some((mode.name(), preset))
}

/// The host device is made: Streamline is given it (`slSetD3DDevice`) and
/// DLSS's options function is fetched.
pub(crate) fn device_made(device: &ID3D12Device) {
    let (Some(_), Some(sl)) = (PLAN.get(), SL.get()) else { return };
    // SAFETY: the native device.
    let code = unsafe { (sl.set_d3d_device)(device.as_raw()) };
    if code != 0 {
        fall_back(format!(
            "slSetD3DDevice failed: {} ({code}); the title is already on its FidelityFX path, whose upscaler cannot run at 1440p: the picture will not update, run without VICTORY_DLSS",
            abi::result_name(code)
        ));
        tracing::error!("DLSS: the device was not handed over to Streamline");
        return;
    }
    let mut f = std::ptr::null_mut();
    // SAFETY: a NUL-terminated name and an out pointer.
    let code = unsafe { (sl.get_feature_function)(abi::FEATURE_DLSS, c"slDLSSSetOptions".as_ptr(), &mut f) };
    if code != 0 || f.is_null() {
        fall_back(format!(
            "no slDLSSSetOptions: {} ({code}); the title is already on its FidelityFX path: the picture will not update, run without VICTORY_DLSS",
            abi::result_name(code)
        ));
        return;
    }
    // SAFETY: the function of that name has the header's signature.
    let _ = SET_OPTIONS.set(unsafe { std::mem::transmute::<*mut c_void, abi::SlDlssSetOptions>(f) });
    let mut g = std::ptr::null_mut();
    // SAFETY: as above.
    if unsafe { (sl.get_feature_function)(abi::FEATURE_DLSS, c"slDLSSGetOptimalSettings".as_ptr(), &mut g) } == 0 && !g.is_null() {
        // SAFETY: the function of that name has the header's signature.
        let _ = OPTIMAL.set(unsafe { std::mem::transmute::<*mut c_void, abi::SlDlssGetOptimalSettings>(g) });
    }
    let mut version = abi::FeatureVersion {
        base: abi::BaseStructure::new(abi::FEATURE_VERSION, 1),
        version_sl: abi::Version::default(),
        version_ngx: abi::Version::default(),
    };
    // SAFETY: a structure to fill.
    let code = unsafe { (sl.get_feature_version)(abi::FEATURE_DLSS, &mut version) };
    let versions = if code == 0 {
        (version.version_sl.to_string(), version.version_ngx.to_string())
    } else {
        ("?".into(), "?".into())
    };
    tracing::info!(streamline = versions.0, ngx = versions.1, "Streamline: the host device is handed over; DLSS Super Resolution loaded");
    let _ = VERSIONS.set(versions);
    // (The timestamps are made at the first evaluation: the host is still
    // being made here.)
    DLSS_READY.store(true, Release);
}

/// The upscaling `up` asked for on the title's thread: DLSS records it at
/// this place of the title's list instead; the title's own runs if not.
pub fn upscale(up: &Upscale) -> Taken {
    if PLAN.get().is_none() {
        return Taken::No("Streamline is not loaded");
    }
    if !DLSS_READY.load(Acquire) {
        return Taken::No("Streamline has no device, or DLSS did not start");
    }
    if [COLOUR, DEPTH, MOTION, OUTPUT].iter().any(|&i| up.resources[i].0.is_null()) {
        return Taken::No("a required texture (colour, depth, motion vectors, output) is missing");
    }
    let Some(mode) = PLAN.get().and_then(|p| p.mode) else {
        return Taken::No("no DLSS mode asked");
    };
    if let Some(why) = plan::refusal(mode, &up.camera) {
        return Taken::No(why);
    }
    if let Err(why) = validate(up) {
        return Taken::No(why);
    }
    let id = NEXT_ID.fetch_add(1, Relaxed) + 1;
    let up = *up;
    if !crate::list::external(up.list, Box::new(move |host| evaluate(host, &up, id))) {
        return Taken::No("the title's list records nowhere (no host list)");
    }
    Taken::Dlss
}

/// The title's own upscaling ran.
pub fn forwarded() {
    FORWARDED.fetch_add(1, Relaxed);
}

/// What an upscaling's textures must be for DLSS, checked on the title's
/// thread (the title's own runs if not): host textures, in states they can
/// be in.
fn validate(up: &Upscale) -> Result<(), &'static str> {
    for (i, &(resource, state)) in up.resources.iter().enumerate() {
        if resource.is_null() || i == plan::TRANSPARENCY {
            continue;
        }
        if !crate::resource::is_resource(resource) {
            return Err("a texture of the upscaling is no resource of ours");
        }
        let Some(copy) = crate::resource::host_copy(resource) else {
            return Err("a texture of the upscaling has no host copy (a buffer?)");
        };
        let wanted = if i == OUTPUT { plan::output_state(state) } else { plan::input_state(state) };
        if crate::host::legal_state(&copy.texture, wanted) != wanted {
            return Err(if i == OUTPUT {
                "the output cannot be written by a shader (no unordered access)"
            } else {
                "an input cannot be read by a shader"
            });
        }
    }
    Ok(())
}

/// Colour, depth, motion vectors, exposure, reactive mask, (transparency),
/// output: the host textures DLSS is given and the states they are in.
type Textures = [Option<(ID3D12Resource, u32)>; 7];

/// DLSS in place of the title's upscaling, recorded into `host` (where the
/// title's list is now). Whether it recorded anything.
fn evaluate(host: &crate::host::HostList, up: &Upscale, id: u64) -> bool {
    let Some(asked) = PLAN.get() else { return false };
    let camera = up.camera;
    let fail = |why: &str| {
        FAILED.fetch_add(1, Relaxed);
        tracing::warn!(id, "DLSS: the upscaling was not recorded: {why} (the output keeps what it had)");
        false
    };
    let present: [bool; 7] = std::array::from_fn(|i| !up.resources[i].0.is_null());
    let tags = plan::tags(&camera, present, asked.reactive);
    // The inputs as a compute shader's would be (aliased views, uploads of
    // title-written textures, depth twins), then in the states DLSS is told.
    let mut textures: Textures = Default::default();
    for &(i, _, _) in &tags {
        let (resource, state) = up.resources[i];
        if i != OUTPUT && crate::external::prepare_input(host, resource).is_none() {
            return fail("an input could not be prepared");
        }
        let wanted = if i == OUTPUT { plan::output_state(state) } else { plan::input_state(state) };
        let Some((texture, legal)) = crate::external::host_texture(host, resource, wanted) else {
            return fail("a texture has no host copy");
        };
        if legal != wanted {
            return fail("a texture cannot be in the state DLSS needs");
        }
        textures[i] = Some((texture, legal));
    }
    let constants = camera.constants(asked.jitter, asked.mvec);
    let changed = match record(&host.list, &textures, &tags, &camera, &constants, up.pre_exposure, id) {
        Ok(changed) => changed,
        Err(why) => return fail(&why),
    };
    crate::external::output_written(up.resources[OUTPUT].0);
    EVALUATED.fetch_add(1, Relaxed);
    let all = EVALUATED_ALL.fetch_add(1, Relaxed) + 1;
    if all == 1 || changed {
        let (sl, ngx) = VERSIONS.get().cloned().unwrap_or_default();
        tracing::info!(
            streamline = sl,
            ngx,
            sdk = abi::SDK_NAME,
            mode = abi::mode_name(asked.mode.map_or(abi::DLSS_OFF, plan::Mode::sl_mode)),
            title_scale = asked.mode.map_or(1.0, plan::Mode::scale),
            optimal = ?OPTIMAL_SIZE.get().copied().flatten().map(|o| o.0),
            allowed_min = ?OPTIMAL_SIZE.get().copied().flatten().map(|o| o.1),
            allowed_max = ?OPTIMAL_SIZE.get().copied().flatten().map(|o| o.2),
            render = ?camera.render,
            output = ?camera.output,
            hdr = camera.flags & plan::FFX_HIGH_DYNAMIC_RANGE != 0,
            depth_inverted = camera.depth_inverted(),
            auto_exposure = textures[EXPOSURE].is_none(),
            reactive = textures[REACTIVE].is_some(),
            display_motion_vectors = camera.display_motion_vectors(),
            jitter = ?constants.jitter_offset,
            mvec_scale = ?constants.mvec_scale,
            near = camera.near,
            far = camera.far,
            fov = camera.fov_y,
            formats = ?formats(&textures),
            evaluations = all,
            "DLSS initialised: upscaling recorded in place of the title's FidelityFX"
        );
    }
    true
}

fn formats(textures: &Textures) -> Vec<i32> {
    textures
        .iter()
        .flatten()
        .map(|(t, _)| {
            // SAFETY: a live texture.
            unsafe { t.GetDesc() }.Format.0
        })
        .collect()
}

/// The DLSS evaluation of `textures` recorded into the open command list
/// `list`, between two timestamps: the mode's options, the frame's constants
/// (frame `id` of the upscaling's viewport), the textures as local tags.
/// The textures are left in the states given. Whether the sizes changed.
fn record(
    list: &ID3D12GraphicsCommandList,
    textures: &Textures,
    tags: &[(usize, u32, [u32; 2])],
    camera: &plan::Camera,
    constants: &abi::Constants,
    pre_exposure: f32,
    id: u64,
) -> Result<bool, String> {
    let (Some(sl), Some(set_options)) = (SL.get(), SET_OPTIONS.get()) else {
        return Err("Streamline is not ready".into());
    };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let mode = PLAN.get().and_then(|p| p.mode).map_or(abi::DLSS_DLAA, plan::Mode::sl_mode);
    let mut options = abi::DlssOptions::new(mode, camera.output);
    OPTIMAL_SIZE.get_or_init(|| {
        let optimal = OPTIMAL.get()?;
        let mut settings = abi::DlssOptimalSettings::default();
        // SAFETY: filled options and a structure to fill.
        let code = unsafe { optimal(&options, &mut settings) };
        let found = (code == 0 && settings.optimal_render_width > 0).then_some((
            [settings.optimal_render_width, settings.optimal_render_height],
            [settings.render_width_min, settings.render_height_min],
            [settings.render_width_max, settings.render_height_max],
        ));
        match found {
            Some((o, _, _)) if o != camera.render => tracing::warn!(
                optimal = ?o,
                render = ?camera.render,
                "DLSS: the library's optimal render size for this mode differs from the size the title was patched to (it renders the patched size; DLSS takes any size in its range)"
            ),
            None => tracing::warn!(code, "DLSS: no optimal render size from slDLSSGetOptimalSettings"),
            _ => {}
        }
        found
    });
    // `VICTORY_DLSS_PRESET`: the same model for every mode (0: the library's choice).
    let preset = PLAN.get().map_or(0, |p| p.preset);
    options.dlaa_preset = preset;
    options.quality_preset = preset;
    options.balanced_preset = preset;
    options.performance_preset = preset;
    options.ultra_performance_preset = preset;
    options.ultra_quality_preset = preset;
    options.pre_exposure = if pre_exposure > 0.0 { pre_exposure } else { 1.0 };
    options.color_buffers_hdr = abi::boolean(camera.flags & plan::FFX_HIGH_DYNAMIC_RANGE != 0);
    options.use_auto_exposure = abi::boolean(textures[EXPOSURE].is_none());
    let viewport = abi::ViewportHandle::new(VIEWPORT_DLSS);
    // SAFETY: filled options for our viewport.
    let code = unsafe { set_options(&viewport, &options) };
    if code != 0 {
        return Err(format!("slDLSSSetOptions: {} ({code})", abi::result_name(code)));
    }
    let changed = *last != Some((camera.render, camera.output));
    *last = Some((camera.render, camera.output));
    let mut token = std::ptr::null_mut();
    let index = id as u32;
    // SAFETY: an out pointer and an index.
    let code = unsafe { (sl.get_new_frame_token)(&mut token, &index) };
    if code != 0 || token.is_null() {
        return Err(format!("no frame token: {} ({code})", abi::result_name(code)));
    }
    // SAFETY: constants for this frame and viewport.
    let code = unsafe { (sl.set_constants)(constants, token, &viewport) };
    if code != 0 {
        return Err(format!("slSetConstants: {} ({code})", abi::result_name(code)));
    }
    let mut resources: Vec<(abi::Resource, u32, [u32; 2])> = tags
        .iter()
        .filter_map(|&(i, kind, size)| {
            textures[i].as_ref().map(|(t, state)| (abi::Resource::texture(t.as_raw(), *state), kind, size))
        })
        .collect();
    let mut tags: Vec<abi::ResourceTag> = resources
        .iter_mut()
        .map(|(r, kind, size)| abi::ResourceTag::new(r, *kind, abi::VALID_UNTIL_EVALUATE, abi::Extent::sized(*size)))
        .collect();
    let mut inputs: Vec<*const abi::BaseStructure> = vec![std::ptr::from_ref(&viewport.base)];
    inputs.extend(tags.iter_mut().map(|t| std::ptr::from_ref(&t.base)));
    let stamped = stamp_begin(list, id);
    // SAFETY: an open command list; inputs that live through the call.
    let code = unsafe { (sl.evaluate_feature)(abi::FEATURE_DLSS, token, inputs.as_ptr(), inputs.len() as u32, list.as_raw()) };
    if stamped {
        stamp_end(list, id);
    }
    if code != 0 {
        return Err(format!("slEvaluateFeature: {} ({code})", abi::result_name(code)));
    }
    Ok(changed)
}

/// The title's FidelityFX upscaler `context` is destroyed: what DLSS made
/// for it goes once submitted work has run.
pub fn upscaler_destroyed(_context: usize) {
    let (Some(sl), true) = (SL.get(), DLSS_READY.load(Acquire)) else { return };
    crate::external::finish_submitted();
    let viewport = abi::ViewportHandle::new(VIEWPORT_DLSS);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: our viewport; nothing that names it is in flight.
    let code = unsafe { (sl.free_resources)(abi::FEATURE_DLSS, &viewport) };
    *last = None;
    tracing::info!(code, result = abi::result_name(code), "DLSS: the title's upscaler was destroyed; DLSS let go of its resources");
}

// Card time of the evaluations: two timestamps around each, resolved in the
// same list into a buffer the CPU reads; a ring of `RING` evaluations, read
// `LAG` evaluations later (their lists have run by then), each pair zeroed
// once read.
const RING: u64 = 64;
const LAG: u64 = 8;

struct Timer {
    heap: ID3D12QueryHeap,
    buffer: ID3D12Resource,
    back: *mut u64,
    ticks_per_second: u64,
}

// SAFETY: free-threaded D3D12 objects and a mapping of ours.
unsafe impl Send for Timer {}
// SAFETY: as above.
unsafe impl Sync for Timer {}

static TIMER: OnceLock<Option<Timer>> = OnceLock::new();
/// The last evaluation whose time was read.
static READ_UPTO: Mutex<u64> = Mutex::new(0);

fn timer() -> Option<&'static Timer> {
    TIMER
        .get_or_init(|| {
            let host = crate::host::host()?;
            let ticks_per_second = crate::host::timestamp_frequency();
            let (buffer, back) = host.shared_buffer(16 * RING)?;
            // SAFETY: plain creation; a fresh mapping of that size.
            unsafe {
                std::ptr::write_bytes(back, 0, 16 * RING as usize);
                let mut heap: Option<ID3D12QueryHeap> = None;
                host.device
                    .CreateQueryHeap(
                        &D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * RING as u32, NodeMask: 0 },
                        &mut heap,
                    )
                    .ok()?;
                Some(Timer { heap: heap?, buffer, back: back.cast(), ticks_per_second })
            }
        })
        .as_ref()
}

fn stamp_begin(list: &ID3D12GraphicsCommandList, id: u64) -> bool {
    let Some(t) = timer() else { return false };
    // SAFETY: an open list; a query of our heap.
    unsafe { list.EndQuery(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, (2 * (id % RING)) as u32) };
    true
}

fn stamp_end(list: &ID3D12GraphicsCommandList, id: u64) {
    let Some(t) = timer() else { return };
    let slot = id % RING;
    // SAFETY: an open list; queries of our heap into our buffer.
    unsafe {
        list.EndQuery(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, (2 * slot + 1) as u32);
        list.ResolveQueryData(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, (2 * slot) as u32, 2, &t.buffer, 16 * slot);
    }
}

/// The card time of the evaluations whose lists have run since the last
/// call: (how many, total ms, longest ms).
fn card_times() -> (u64, f64, f64) {
    let Some(t) = timer() else { return (0, 0.0, 0.0) };
    let latest = NEXT_ID.load(Relaxed);
    let mut upto = READ_UPTO.lock().unwrap_or_else(|e| e.into_inner());
    let until = latest.saturating_sub(LAG);
    let from = (*upto + 1).max(until.saturating_sub(RING - LAG - 1));
    let (mut n, mut total, mut longest) = (0, 0.0, 0.0f64);
    for id in from..=until {
        if id == 0 {
            continue;
        }
        let slot = (id % RING) as usize;
        // SAFETY: inside the mapping; the card wrote these long ago or not at all.
        let (begin, end) = unsafe {
            let p = t.back.add(2 * slot);
            let pair = (p.read_volatile(), p.add(1).read_volatile());
            p.write_volatile(0);
            p.add(1).write_volatile(0);
            pair
        };
        if let Some(ms) = plan::stamp_ms(begin, end, t.ticks_per_second) {
            n += 1;
            total += ms;
            longest = longest.max(ms);
        }
    }
    *upto = until.max(*upto);
    (n, total, longest)
}

/// For the frame-rate line (`frames` presented in `seconds`).
pub(crate) fn line(frames: f64, seconds: f64) {
    let [done, failed, forwarded] = [&EVALUATED, &FAILED, &FORWARDED].map(|c| c.swap(0, Relaxed));
    if PLAN.get().is_none() {
        if let Some(why) = FALLBACK.get() {
            once!(warn, "DLSS not active: {why}");
        }
        return;
    }
    let (timed, total, longest) = card_times();
    let seconds = seconds.max(1e-3);
    tracing::info!(
        "DLSS: {:.1} evaluations/s ({:.2} per frame), card {} ms each (longest {:.2} ms, {timed} timed); {:.1}/s failed, {:.1}/s left to the title's FidelityFX ({} by DLSS so far){}",
        done as f64 / seconds,
        done as f64 / frames.max(1.0),
        if timed > 0 { format!("{:.2}", total / timed as f64) } else { "?".into() },
        longest,
        failed as f64 / seconds,
        forwarded as f64 / seconds,
        EVALUATED_ALL.load(Relaxed),
        match FALLBACK.get() {
            Some(why) => format!("; not active: {why}"),
            None => String::new(),
        }
    );
}
