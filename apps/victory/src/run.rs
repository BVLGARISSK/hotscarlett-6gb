use std::path::Path;

use anyhow::{Context, Result};

use crate::{Console, Unimplemented};

#[cfg(any(windows, test))]
const SKIP_CPU_CHECK_ENV: &str = "VICTORY_SKIP_CPU_CHECK";

#[cfg(any(windows, test))]
fn skip_cpu_check(value: Option<&str>) -> bool {
    value == Some("1")
}

#[cfg(any(windows, test))]
fn check_cpu_features_with(has_avx2: bool, skip_env: Option<&str>) -> Result<()> {
    if has_avx2 || skip_cpu_check(skip_env) {
        return Ok(());
    }
    anyhow::bail!(
        "this CPU does not support AVX2, which Xbox Series titles require; \
         set {SKIP_CPU_CHECK_ENV}=1 to bypass this check (for example under CPU emulation such as Intel SDE)"
    );
}

/// Pre-flight check before executing title code: Xbox Series binaries are
/// compiled for Zen 2 and require AVX2.
#[cfg(windows)]
fn check_cpu_features() -> Result<()> {
    #[cfg(target_arch = "x86_64")]
    let has_avx2 = std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    let has_avx2 = true;
    let skip = std::env::var(SKIP_CPU_CHECK_ENV).ok();
    check_cpu_features_with(has_avx2, skip.as_deref())
}

#[cfg(windows)]
pub fn run(
    exe: &Path,
    unimplemented: Unimplemented,
    strict: bool,
    execute: bool,
    console: Console,
) -> Result<()> {
    use std::sync::Arc;
    use victory_hle::{HleResolver, HostPolicy};
    use victory_loader::{BindReport, UnimplementedPolicy, WithTitleDlls};

    if execute {
        check_cpu_features()?;
    }
    // A title that relaunched itself: the old process must be gone first.
    victory_hle::modules::lifecycle::wait_for_previous();
    let cfg = victory_core::Config::load()?;
    let original = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let mut prepared = victory_loader::prepare(&original)?;
    let hash = prepared.original_hash.to_hex();
    match victory_game::identify(&hash) {
        Some(build) => println!("build          {} ({hash})", build.label),
        None => println!("build          unknown ({hash})"),
    }

    // (fox DLSS) `VICTORY_NATIVE_1440P=1` and `VICTORY_DLSS=dlaa`: the image
    // is patched for a 2560x1440 output and scene (DLAA also puts the title
    // on its FidelityFX path, which DLSS takes over), each field checked
    // against the stock bytes first; the patched image goes to a folder of
    // its own beside the stock one.
    let images = match patch_1440p(&mut prepared, matches!(console, Console::SeriesX)) {
        Some(folder) => cfg.cache_subdir(folder)?,
        None => cfg.cache_subdir("images")?,
    };
    victory_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    let image = victory_loader::load(&prepared, &images)?;
    // The program is mapped from the copy `load` wrote: the file's bytes
    // and their patched copy are not read again, and were held for the
    // whole run (two blocks of 114.7 MB each for the title, in
    // physical memory: run 65's memory map).
    let image_name = prepared.file_name();
    drop(prepared);
    drop(original);
    victory_hle::runtime::set_main_image(image.base());
    victory_hle::runtime::set_image_path(image.base(), exe);
    println!(
        "mapped at      {:#x} (preferred {:#x})",
        image.base(),
        image.info().image_base
    );
    let resolver = HleResolver::new(if strict {
        HostPolicy::none()
    } else {
        HostPolicy::default()
    });
    let wanted = |dll: &str| title_dll(&resolver.host, dll);
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    // A missing manifest leaves id 0 and no storage quota.
    let manifest =
        std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = victory_hle::runtime::Title::from_manifest(&manifest);
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    println!(
        "title          {:08X}, storage {} ({} MB)",
        title.id,
        storage.display(),
        title.storage_bytes >> 20
    );
    // The console's fixed drives: the package as `G:`, temporary files `T:`.
    victory_hle::modules::files::mount_at('G', title_dir);
    let temp = cfg.data_subdir(&format!("{:08X}/temp", title.id))?;
    victory_hle::modules::files::mount_at('T', &temp);
    victory_hle::runtime::set_title(victory_hle::runtime::Title { storage, ..title });
    victory_hle::console::set(match console {
        Console::SeriesX => victory_hle::console::Console::SeriesX,
        Console::SeriesS => victory_hle::console::Console::SeriesS,
    });
    println!("console        {}", victory_hle::console::current().name());
    let dlls = victory_loader::load_title_dlls(image.info(), title_dir, &images, &wanted)?;
    for (name, dll) in &dlls {
        println!("title dll      {name} at {:#x}", dll.base());
        victory_hle::runtime::set_image_path(dll.base(), &title_dir.join(name));
    }
    let imported: Vec<&str> = image
        .info()
        .imports
        .iter()
        .map(|m| m.dll.as_str())
        .collect();
    let mapped: Vec<&str> = dlls.iter().map(|(name, _)| name.as_str()).collect();
    let absent = absent_title_dlls(&imported, &mapped, &wanted);
    if !absent.is_empty() {
        let message = format!(
            "{} not in {}, and neither the host nor VIctory provides {}: the package is \
             incomplete; copy every file of the package next to the executable",
            absent.join(", "),
            title_dir.display(),
            if absent.len() == 1 { "it" } else { "them" },
        );
        println!("missing dlls   {message}");
        // None of their imports can be bound, so the title stops at its first
        // call into one (Grand Theft Auto VI 1.0.2.1 at +0x2237178 during
        // System Init, #930) with nothing saying why. Stubs only if asked for.
        if execute && matches!(unimplemented, Unimplemented::Trap) {
            anyhow::bail!(
                "the title's own DLLs are missing: {message} (`--unimplemented zero` runs it anyway)"
            );
        }
    }

    let policy = match unimplemented {
        Unimplemented::Trap => UnimplementedPolicy::Trap,
        Unimplemented::Zero => UnimplementedPolicy::ReturnZero,
    };
    let with_dlls = WithTitleDlls {
        inner: &resolver,
        dlls: &dlls,
    };
    let show = |name: &str, report: BindReport| {
        println!(
            "bound          {name}: {} hle, {} host, {} title, {} missing",
            report.hle,
            report.host,
            report.title,
            report.missing.len()
        );
        for m in &report.missing {
            println!("  missing      {}!{}", m.dll, m.symbol);
        }
    };
    for (name, dll) in &dlls {
        show(name, dll.bind_imports(&with_dlls, policy)?);
    }
    let exe_name = exe.file_name().unwrap_or_default().to_string_lossy();
    // (fox DLSS) The title's FidelityFX calls go through ours when DLSS is on
    // (bound as before otherwise).
    let interposed = victory_hle::modules::fidelityfx::Interpose { inner: &with_dlls };
    show(&exe_name, image.bind_imports(&interposed, policy)?);
    if execute {
        let size = image.info().size_of_image as usize;
        // SAFETY: the image stays mapped, and nothing of it has run yet.
        unsafe { victory_loader::write_sites::apply_asked(&image_name, image.base(), size) };
    }
    if !execute {
        println!("not executing (pass --execute to start the title)");
        return Ok(());
    }
    victory_loader::report_crashes();
    victory_loader::log_crashes_to(temp.with_file_name("crashes.log"));
    victory_hle::runtime::use_console_timers();
    #[cfg(feature = "diagnostics")]
    diagnostics(&image, &cfg);
    let late = LateDlls {
        host: resolver.host.clone(),
        title_dir: title_dir.to_owned(),
        cache_dir: images,
        policy,
        mapped: std::sync::Mutex::new(dlls.clone()),
        lock: LoaderLock::default(),
    };
    victory_hle::runtime::set_title_dll_loader(Box::new(move |file| {
        late.load(file, show).map_err(|e| format!("{e:#}"))
    }));
    // (Fox port A) The title-code hooks of `VICTORY_READBACK_SET`,
    // `VICTORY_READBACK_LOCKS`, `VICTORY_STREAM_METER`, `VICTORY_CHUNK_METER`,
    // `VICTORY_CHUNK_COUNT` (all off unless asked for).
    // SAFETY: the mapped title image, none of whose code has run yet.
    #[cfg(windows)]
    unsafe { victory_hle::readback::install(image.base()) };
    // (Coder H, F23) `VICTORY_LOCK_METER`: after the read-back hooks (they own the unlock with VICTORY_READBACK_LOCKS=1).
    // SAFETY: as above.
    #[cfg(windows)]
    unsafe { victory_hle::lockhook::install(image.base()) };
    // (kmfix) Native keyboard: `VICTORY_KEYBOARD_EVENTS`, `VICTORY_NATIVE_KEYS`,
    // `VICTORY_KEY_ACTIONS`, `VICTORY_KEY_BINDS` (all off unless asked for);
    // refused, with a warning, on an image that is not the build its offsets are for.
    // SAFETY: as above.
    #[cfg(windows)]
    unsafe {
        victory_loader::keyboard_events::start_checked(
            image.base(),
            image.info().size_of_image as usize,
            hash.as_str(),
        )
    };
    // SAFETY: imports are bound; from here on we run title code.
    let main = unsafe { Arc::new(image).spawn_main(dlls)? };
    let code = main
        .join()
        .map_err(|_| anyhow::anyhow!("title main thread panicked"))??;
    println!("title exited with {code}");
    Ok(())
}

/// The debugging aids (README): scheduled stack dumps, watched values and
/// memory saved on a crash.
#[cfg(all(windows, feature = "diagnostics"))]
fn diagnostics(image: &victory_loader::LoadedImage, cfg: &victory_core::Config) {
    victory_loader::dump_stacks_on_schedule();
    victory_loader::profile_on_schedule(victory_hle::frame_phase);
    victory_hle::modules::audio::capture::start();
    watch(image.base(), image.info().size_of_image as usize);
    poke(image.base(), image.info().size_of_image as usize);
    // Debugging aid: `VICTORY_CRASH_SAVE=<rva>:<len>,...` (hex) writes those
    // title ranges to `crash-<rva>.bin` in the cache dir on a crash.
    let size = image.info().size_of_image as usize;
    let ranges = std::env::var("VICTORY_CRASH_SAVE").unwrap_or_default();
    let hex = |s: &str| usize::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    victory_loader::save_on_crash(
        ranges
            .split(',')
            .filter_map(|r| r.split_once(':'))
            .filter_map(|(rva, len)| Some((hex(rva)?, hex(len)?)))
            .filter(|&(rva, len)| rva.checked_add(len).is_some_and(|end| end <= size))
            .map(|(rva, len)| {
                let file = cfg.cache_dir.join(format!("crash-{rva:x}.bin"));
                (image.base() + rva, len, file)
            })
            .collect(),
    );
}

/// Debugging aid: `VICTORY_WATCH=<rva>,...` (hex) logs the u32 at each
/// title+rva whenever it changes, polled every 5 ms (an engine's state, say).
#[cfg(all(windows, feature = "diagnostics"))]
fn watch(base: usize, size: usize) {
    let Ok(list) = std::env::var("VICTORY_WATCH") else {
        return;
    };
    let rvas: Vec<usize> = list
        .split(',')
        .filter_map(|r| usize::from_str_radix(r.trim().trim_start_matches("0x"), 16).ok())
        .filter(|&rva| rva + 4 <= size)
        .collect();
    std::thread::spawn(move || {
        let mut seen = vec![None; rvas.len()];
        loop {
            for (&rva, seen) in rvas.iter().zip(&mut seen) {
                // SAFETY: four bytes inside the mapped image, checked above.
                let value = unsafe { ((base + rva) as *const u32).read_volatile() };
                if *seen != Some(value) {
                    eprintln!("VIctory: title+{rva:#x} = {value:#x}");
                    *seen = Some(value);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
}

/// Debugging aid: `VICTORY_POKE=<rva>:<byte>,...` (hex) writes the byte at
/// each title+rva twice a second. A title that ends itself when its main
/// loop has not ticked for a while (Grand Theft Auto VI: 30 s) runs on
/// through slower frames with its tick flag poked. The address must be
/// writable title data.
#[cfg(all(windows, feature = "diagnostics"))]
fn poke(base: usize, size: usize) {
    let Ok(list) = std::env::var("VICTORY_POKE") else {
        return;
    };
    let hex = |s: &str| usize::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok();
    let pokes: Vec<(usize, u8)> = list
        .split(',')
        .filter_map(|p| p.split_once(':'))
        .filter_map(|(rva, byte)| Some((hex(rva)?, u8::try_from(hex(byte)?).ok()?)))
        .filter(|&(rva, _)| rva < size)
        .collect();
    std::thread::spawn(move || {
        loop {
            for &(rva, byte) in &pokes {
                // SAFETY: a byte inside the mapped image, checked above.
                unsafe { ((base + rva) as *mut u8).write_volatile(byte) };
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

/// DLLs the host or our runtime provide are never taken from the title.
#[cfg(windows)]
fn title_dll(host: &victory_hle::HostPolicy, dll: &str) -> bool {
    !host.allows(dll) && !victory_hle::registry().iter().any(|m| m.serves(dll))
}

/// (fox DLSS) `VICTORY_NATIVE_1440P=1` (or `VICTORY_DLSS=dlaa`, which needs
/// it): patches `prepared` for a 2560x1440 output from a 2560x1440 scene,
/// with DLAA also onto the title's FidelityFX path, and loads Streamline
/// for it (`victory_hle::streamline::init`), which fails soft. Nothing is
/// patched for an image that differs from the stock one anywhere in the
/// fields, or for Series S; the reason is printed. The image cache folder
/// for the patched image, `None` for the stock one.
#[cfg(windows)]
fn patch_1440p(prepared: &mut victory_loader::PreparedImage, series_x: bool) -> Option<&'static str> {
    let asked = victory_hle::streamline::Asked::from_env();
    let asked_1440p = std::env::var("VICTORY_NATIVE_1440P").as_deref() == Ok("1");
    if asked.unknown.is_some() {
        // (Logs that only `dlaa` is known.)
        victory_hle::streamline::init(&asked);
    }
    if !asked_1440p && asked.mode.is_none() {
        return None;
    }
    // `VICTORY_DLSS_OUTPUT=4k` (or 2160, 3840x2160): DLSS keeps the stock
    // 3840x2160 output; only the FidelityFX path and the scene scale are
    // patched, so the interface keeps the 4K layout it is drawn for (with
    // the 1440p output, HUD draws projected on the legacy 4K canvas came out
    // 1.5 times too big).
    let output_4k = !asked_1440p
        && asked.mode.is_some()
        && std::env::var("VICTORY_DLSS_OUTPUT")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "4k" | "2160" | "2160p" | "3840x2160"));
    if !asked_1440p && !output_4k {
        println!("display        VICTORY_DLSS: the 2560x1440 output is patched in as with VICTORY_NATIVE_1440P=1");
    }
    let refuse = |why: String| {
        println!("display        1440p output left out: {why}; the title runs as stock (4K output, its own temporal pass)");
        if asked.mode.is_some() {
            victory_hle::streamline::refuse(format!("the 1440p output could not be patched in ({why})"));
        }
        None
    };
    if !series_x {
        // Series S is on its FidelityFX path already (shipping FSR4, 1280x720 -> 1920x1080): DLSS takes that
        // dispatch at the title's own sizes, nothing in the image is patched (quality is the matching 2/3 ratio).
        if let (false, Some(m)) = (asked_1440p, asked.mode) {
            if victory_hle::streamline::init(&asked) {
                println!("display        Series S stock 1920x1080 output, scene 1280x720 through its FidelityFX path, DLSS {} in place of FSR4", m.name());
            } else {
                println!("display        DLSS not active (see the log); Series S runs as stock (FSR4)");
            }
            return None;
        }
        return refuse("the 1440p output is for the Series X profile only".into());
    }
    let hash = prepared.original_hash.to_hex();
    if hash.as_str() != crate::native_1440p::RETAIL_BUILD {
        return refuse(format!("build {hash} is not the retail build {}", crate::native_1440p::RETAIL_BUILD));
    }
    let output = match crate::native_1440p::output_1440p(1.0) {
        Ok(edits) => edits,
        Err(why) => return refuse(why),
    };
    let info = &prepared.info;
    let offset = |rva: u32| info.rva_to_file_offset(rva).map(|o| o as usize);
    if let Err(why) = crate::native_1440p::check(&prepared.bytes, &offset, &output) {
        return refuse(format!("the image differs from the stock one: {why}"));
    }
    let mode = asked.mode;
    if let (true, Some(m)) = (output_4k, mode) {
        const OUTPUT_4K: [u32; 2] = [3840, 2160];
        let scale = m.scale_for(OUTPUT_4K);
        let mut edits = crate::native_1440p::fidelityfx(scale, m.ffx_mode());
        edits.push(crate::native_1440p::temporal_scale(scale));
        if let Err(why) = crate::native_1440p::check(&prepared.bytes, &offset, &edits) {
            victory_hle::streamline::refuse(format!("the FidelityFX path differs from the stock image: {why}"));
            println!("display        DLSS left out: {why}; the title runs as stock (4K output, its own temporal pass)");
            return None;
        }
        if !victory_hle::streamline::init(&asked) {
            println!("display        DLSS not active (see the log); the title runs as stock");
            return None;
        }
        let (info, bytes) = (&prepared.info, &mut prepared.bytes);
        let offset = |rva: u32| info.rva_to_file_offset(rva).map(|o| o as usize);
        if let Err(why) = crate::native_1440p::apply(bytes, &offset, &edits) {
            return refuse(why);
        }
        for e in &edits {
            println!("dlss patch     {:#010x} {}: {:02x?} -> {:02x?}", e.rva, e.what, e.stock, e.patched);
        }
        let [w, h] = OUTPUT_4K.map(|v| (v as f32 * scale) as u32);
        println!("display        3840x2160 SDR (stock), scene {w}x{h} (scale {scale}) through the title's FidelityFX path, DLSS {} in place of its upscaler", m.name());
        use victory_hle::streamline::plan::Mode;
        return Some(match m {
            Mode::Dlaa => "images/dlss-4k-dlaa",
            Mode::Quality => "images/dlss-4k-quality",
            Mode::Balanced => "images/dlss-4k-balanced",
            Mode::Performance => "images/dlss-4k-performance",
        });
    }
    let scale = mode.map_or(1.0, |m| m.scale());
    let fidelityfx = crate::native_1440p::fidelityfx(scale, mode.map_or(0, |m| m.ffx_mode()));
    let dlss = mode.is_some()
        && match crate::native_1440p::check(&prepared.bytes, &offset, &fidelityfx) {
            Ok(_) => victory_hle::streamline::init(&asked),
            Err(why) => {
                victory_hle::streamline::refuse(format!("the FidelityFX path differs from the stock image: {why}"));
                false
            }
        };
    let mut edits = output;
    if let (true, Some(m)) = (dlss, mode) {
        // The temporal pass at the mode's scale too, as the stock image
        // pairs them; then the FidelityFX path.
        edits = match crate::native_1440p::output_1440p(m.scale()) {
            Ok(edits) => edits,
            Err(why) => return refuse(why),
        };
        edits.extend(fidelityfx);
    }
    let (info, bytes) = (&prepared.info, &mut prepared.bytes);
    let offset = |rva: u32| info.rva_to_file_offset(rva).map(|o| o as usize);
    if let Err(why) = crate::native_1440p::apply(bytes, &offset, &edits) {
        // (Checked above: not reached.)
        return refuse(why);
    }
    for e in &edits {
        println!("1440p patch    {:#010x} {}: {:02x?} -> {:02x?}", e.rva, e.what, e.stock, e.patched);
    }
    // SAFETY: nothing else runs yet; the display mode list and the draw
    // state read these later.
    unsafe {
        std::env::set_var("VICTORY_DISPLAY_MODE", format!("{}x{}", crate::native_1440p::WIDTH, crate::native_1440p::HEIGHT));
        std::env::set_var("VICTORY_NATIVE_1440P", "1");
    }
    if let (true, Some(m)) = (dlss, mode) {
        let [w, h] = m.title_render([crate::native_1440p::WIDTH, crate::native_1440p::HEIGHT]);
        println!(
            "display        2560x1440 SDR, scene {w}x{h} (scale {}) through the title's FidelityFX path, DLSS {} in place of its upscaler",
            m.scale(),
            m.name()
        );
        use victory_hle::streamline::plan::Mode;
        Some(match m {
            Mode::Dlaa => "images/native-1440p-dlaa-sdr",
            Mode::Quality => "images/native-1440p-dlss-quality-sdr",
            Mode::Balanced => "images/native-1440p-dlss-balanced-sdr",
            Mode::Performance => "images/native-1440p-dlss-performance-sdr",
        })
    } else {
        println!(
            "display        2560x1440 SDR, scene 2560x1440 (the title's own temporal pass){}",
            if asked.mode.is_some() { "; DLSS not active (see the log)" } else { "" }
        );
        Some("images/native-1440p-sdr")
    }
}

/// The DLLs among `imported` (the main image's static imports) that must
/// come from the title's folder (`wanted`) but were not mapped from it:
/// none of their imports can be bound. Each named once, case ignored.
#[cfg(any(windows, test))]
fn absent_title_dlls(
    imported: &[&str],
    mapped: &[&str],
    wanted: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut absent: Vec<String> = Vec::new();
    for &dll in imported {
        let known = |list: &[&str]| list.iter().any(|m| m.eq_ignore_ascii_case(dll));
        if wanted(dll) && !known(mapped) && !absent.iter().any(|a| a.eq_ignore_ascii_case(dll)) {
            absent.push(dll.to_owned());
        }
    }
    absent
}

/// Title DLLs the title loads itself (`LoadLibrary`) that nothing imports,
/// e.g. The title's upscaler behind its FidelityFX loader.
#[cfg(windows)]
struct LateDlls {
    host: victory_hle::HostPolicy,
    title_dir: std::path::PathBuf,
    cache_dir: std::path::PathBuf,
    policy: victory_loader::UnimplementedPolicy,
    /// Every title DLL mapped so far, to bind new ones against.
    mapped: std::sync::Mutex<Vec<(String, victory_loader::LoadedImage)>>,
    lock: LoaderLock,
}

#[cfg(windows)]
impl LateDlls {
    /// Every `LoadLibrary` of the title comes here first. Returns a title
    /// image called `file`, mapping it and the title DLLs it needs first,
    /// binding them and running their `DllMain` on the calling thread, as
    /// the Windows loader would; `None` if `file` is no title image.
    fn load(
        &self,
        file: &str,
        show: impl Fn(&str, victory_loader::BindReport),
    ) -> Result<Option<usize>> {
        use victory_hle::runtime::{forget_image, image_named, set_image_path};
        // Waits while another thread initialises a DLL; a `DllMain` that
        // loads another DLL re-enters.
        self.lock.hold(|| {
            if let Some(base) = image_named(file) {
                return Ok(Some(base));
            }
            let new = {
                let mut mapped = self.mapped.lock().unwrap_or_else(|e| e.into_inner());
                let wanted = |dll: &str| title_dll(&self.host, dll) && image_named(dll).is_none();
                let new = victory_loader::load_title_dll(
                    file,
                    &self.title_dir,
                    &self.cache_dir,
                    &wanted,
                )?;
                let hle = victory_hle::HleResolver::new(self.host.clone());
                let old = victory_loader::WithTitleDlls {
                    inner: &hle,
                    dlls: &mapped,
                };
                let resolver = victory_loader::WithTitleDlls {
                    inner: &old,
                    dlls: &new,
                };
                for (name, dll) in &new {
                    println!(
                        "title dll      {name} at {:#x} (loaded by the title)",
                        dll.base()
                    );
                    show(name, dll.bind_imports(&resolver, self.policy)?);
                    set_image_path(dll.base(), &self.title_dir.join(name));
                }
                // Visible before their `DllMain`s run, which may load more.
                mapped.extend(new.iter().cloned());
                new
            };
            let failed = new.iter().enumerate().find_map(|(i, (name, dll))| {
                // SAFETY: bound above, dependencies attached first.
                let attached = unsafe { dll.attach() };
                attached
                    .err()
                    .map(|e| (i, e.context(format!("attaching {name}"))))
            });
            let Some((i, error)) = failed else {
                return Ok(new.last().map(|(_, dll)| dll.base()));
            };
            // As `LoadLibrary` does when a `DllMain` fails: detach what this
            // load attached (the failed one too) and unmap all of it.
            let bases: Vec<_> = new.iter().map(|(_, d)| d.base()).collect();
            self.mapped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(_, d)| !bases.contains(&d.base()));
            for (_, done) in new[..=i].iter().rev() {
                // SAFETY: attached (or failing to) on this thread just now.
                unsafe { done.detach() };
            }
            for (_, dll) in new {
                forget_image(dll.base());
                // SAFETY: detached, and no title code holds it yet.
                unsafe { dll.unload() };
            }
            Err(error)
        })
    }
}

/// The Windows loader lock's shape: one thread at a time, re-entered by
/// the thread that holds it.
#[cfg(windows)]
#[derive(Default)]
struct LoaderLock {
    owner: std::sync::Mutex<(Option<std::thread::ThreadId>, usize)>,
    free: std::sync::Condvar,
}

#[cfg(windows)]
impl LoaderLock {
    fn hold<T>(&self, f: impl FnOnce() -> T) -> T {
        let me = std::thread::current().id();
        let lock = || self.owner.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut owner = lock();
            while owner.0.is_some_and(|o| o != me) {
                owner = self.free.wait(owner).unwrap_or_else(|e| e.into_inner());
            }
            *owner = (Some(me), owner.1 + 1);
        }
        let result = f();
        let mut owner = lock();
        owner.1 -= 1;
        if owner.1 == 0 {
            owner.0 = None;
            self.free.notify_one();
        }
        result
    }
}

#[cfg(test)]
mod absent_tests {
    use super::absent_title_dlls;

    #[test]
    fn title_dlls_missing_from_the_folder_are_named_once() {
        // The host provides kernel32, our runtime d3d12_xs; the rest are the
        // title's own (#930: the four DLLs beside the executable missing).
        let wanted = |dll: &str| {
            !["KERNEL32.dll", "d3d12_xs.dll"]
                .iter()
                .any(|h| h.eq_ignore_ascii_case(dll))
        };
        let imported = [
            "KERNEL32.dll",
            "d3d12_xs.dll",
            "XboxBvhBuilder.dll",
            "MSVCP140.dll",
            "Bink2Scarlett.dll",
            "xboxbvhbuilder.dll",
        ];
        let mapped = ["msvcp140.dll"];
        assert_eq!(
            absent_title_dlls(&imported, &mapped, &wanted),
            ["XboxBvhBuilder.dll", "Bink2Scarlett.dll"]
        );
    }

    #[test]
    fn a_complete_package_has_nothing_absent() {
        let wanted = |dll: &str| dll.starts_with("Title");
        assert!(absent_title_dlls(&["Title.dll", "Host.dll"], &["TITLE.DLL"], &wanted).is_empty());
        assert!(absent_title_dlls(&[], &[], &wanted).is_empty());
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::{Arc, Mutex};

    #[test]
    fn loader_lock_is_reentrant_and_exclusive() {
        let lock = Arc::new(super::LoaderLock::default());
        assert_eq!(lock.hold(|| lock.hold(|| 7)), 7);
        let order = Arc::new(Mutex::new(Vec::new()));
        let other = lock.hold(|| {
            let (theirs, their_order) = (lock.clone(), order.clone());
            let other = std::thread::spawn(move || {
                theirs.hold(|| their_order.lock().unwrap().push(2));
            });
            std::thread::sleep(std::time::Duration::from_millis(50));
            order.lock().unwrap().push(1);
            other
        });
        other.join().unwrap();
        assert_eq!(*order.lock().unwrap(), [1, 2]);
    }

    #[test]
    fn cpu_feature_check_matches_host() {
        let skip = std::env::var(super::SKIP_CPU_CHECK_ENV).ok();
        #[cfg(target_arch = "x86_64")]
        let expected_ok =
            std::arch::is_x86_feature_detected!("avx2") || skip.as_deref() == Some("1");
        #[cfg(not(target_arch = "x86_64"))]
        let expected_ok = true;
        assert_eq!(super::check_cpu_features().is_ok(), expected_ok);
    }
}

#[cfg(test)]
mod cpu_check_tests {
    use super::{SKIP_CPU_CHECK_ENV, check_cpu_features_with};

    #[test]
    fn avx2_present_passes() {
        assert!(check_cpu_features_with(true, None).is_ok());
        assert!(check_cpu_features_with(true, Some("0")).is_ok());
        assert!(check_cpu_features_with(true, Some("1")).is_ok());
    }

    #[test]
    fn avx2_missing_fails_with_clear_error() {
        for skip in [None, Some(""), Some("0"), Some("true")] {
            let err = check_cpu_features_with(false, skip).unwrap_err();
            let msg = err.to_string();
            assert!(msg.contains("AVX2"), "unexpected error: {msg}");
            assert!(msg.contains("Xbox Series"), "unexpected error: {msg}");
            assert!(msg.contains(SKIP_CPU_CHECK_ENV), "unexpected error: {msg}");
        }
    }

    #[test]
    fn skip_env_var_bypasses_missing_avx2() {
        assert!(check_cpu_features_with(false, Some("1")).is_ok());
    }
}

#[cfg(not(windows))]
pub fn run(_: &Path, _: Unimplemented, _: bool, _: bool, _: Console) -> Result<()> {
    anyhow::bail!("running titles requires Windows")
}
