//! Minimal CLAP host. Loads a built bundle, instantiates it, activates at 48 kHz and processes
//! audio, then exits non-zero if the artifact misbehaves.
//!
//! ```sh
//! cargo nice-plug bundle lupit-phase-expander --release
//! cargo run --example host_probe -- target/bundled/lupit-phase-expander.clap
//! ```
//!
//! Pass `--vst3 <path>` (the bundle directory or its shared library) to point the factory check at
//! a VST3 build instead of auto-discovering the sibling `.vst3` next to the `.clap`. A missing
//! sibling is reported as `skipped`, not as a failure, so probing a lone `.clap` still works.

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{clap_process, CLAP_PROCESS_CONTINUE, CLAP_PROCESS_CONTINUE_IF_NOT_QUIET};
use clap_sys::version::CLAP_VERSION;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

unsafe extern "C" fn host_noop(_: *const clap_host) {}
unsafe extern "C" fn host_get_extension(_: *const clap_host, _: *const c_char) -> *const c_void {
    null()
}
unsafe extern "C" fn events_size(_: *const clap_input_events) -> u32 {
    0
}
unsafe extern "C" fn events_get(_: *const clap_input_events, _: u32) -> *const clap_event_header {
    null()
}
unsafe extern "C" fn events_try_push(
    _: *const clap_output_events,
    _: *const clap_event_header,
) -> bool {
    true
}

/// The VST3 bundle layout uses one directory per platform.
fn vst3_platform_dir() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-linux",
        ("linux", "aarch64") => "aarch64-linux",
        ("macos", _) => "MacOS",
        ("windows", _) => "x86_64-win",
        _ => "unknown",
    }
}

/// Resolves an explicit `--vst3` argument, or the `.vst3` bundle next to the `.clap`.
fn vst3_library(clap_path: &Path, explicit: Option<PathBuf>) -> Option<PathBuf> {
    let candidate = explicit.unwrap_or_else(|| {
        clap_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("lupit-phase-expander.vst3")
    });

    if candidate.is_dir() {
        let lib = candidate
            .join("Contents")
            .join(vst3_platform_dir())
            .join("lupit-phase-expander.so");
        return lib.is_file().then_some(lib);
    }

    candidate.is_file().then_some(candidate)
}

fn main() {
    let mut clap_arg: Option<String> = None;
    let mut vst3_arg: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vst3" => vst3_arg = args.next().map(PathBuf::from),
            other => clap_arg = Some(other.to_string()),
        }
    }
    let clap_arg =
        clap_arg.unwrap_or_else(|| "target/bundled/lupit-phase-expander.clap".to_string());

    let path = std::fs::canonicalize(&clap_arg).expect("bundle exists");
    let cpath = CString::new(path.to_str().unwrap()).unwrap();

    let mut failures = Vec::new();
    fn ok_status(s: i32) -> bool {
        s == CLAP_PROCESS_CONTINUE || s == CLAP_PROCESS_CONTINUE_IF_NOT_QUIET
    }

    unsafe {
        let lib = libloading::Library::new(&path).expect("dlopen");
        let entry: *const clap_plugin_entry = *lib
            .get::<*const clap_plugin_entry>(b"clap_entry")
            .expect("clap_entry");
        let entry_ref = &*entry;

        let init = entry_ref.init.expect("entry.init");
        assert!(init(cpath.as_ptr()), "entry.init failed");

        let factory_ptr =
            (entry_ref.get_factory.expect("get_factory"))(CLAP_PLUGIN_FACTORY_ID.as_ptr());
        assert!(!factory_ptr.is_null(), "no plugin factory");
        let factory = &*(factory_ptr as *const clap_plugin_factory);

        let count = (factory.get_plugin_count.unwrap())(factory as *const _);
        assert!(count >= 1, "factory is empty");

        let desc = (factory.get_plugin_descriptor.unwrap())(factory as *const _, 0);
        let desc = &*desc;
        let id = CStr::from_ptr(desc.id);
        let name = CStr::from_ptr(desc.name);
        let uri = CStr::from_ptr(desc.url);
        println!(
            "descriptor         id={} name={:?} vendor={:?} url={}",
            id.to_string_lossy(),
            name,
            CStr::from_ptr(desc.vendor).to_string_lossy(),
            uri.to_string_lossy()
        );

        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"clap-probe".as_ptr(),
            vendor: c"probe".as_ptr(),
            url: c"https://example.com".as_ptr(),
            version: c"0.1".as_ptr(),
            get_extension: Some(host_get_extension),
            request_restart: Some(host_noop),
            request_process: Some(host_noop),
            request_callback: Some(host_noop),
        };

        let plugin_ptr =
            (factory.create_plugin.unwrap())(factory as *const _, &host as *const _, id.as_ptr());
        assert!(!plugin_ptr.is_null(), "create_plugin returned null");
        let plugin = &*plugin_ptr;

        assert!((plugin.init.unwrap())(plugin_ptr), "plugin.init failed");

        let frames = 512usize;
        assert!(
            (plugin.activate.unwrap())(plugin_ptr, 48_000.0, 32, 2048),
            "activate failed"
        );
        assert!(
            (plugin.start_processing.unwrap())(plugin_ptr),
            "start_processing failed"
        );

        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        let mut out_left = vec![0.0f32; frames];
        let mut out_right = vec![0.0f32; frames];

        let mut in_ptrs = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out_ptrs = [out_left.as_mut_ptr(), out_right.as_mut_ptr()];

        let input_buf = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut output_buf = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };

        let in_events = clap_input_events {
            ctx: null_mut(),
            size: Some(events_size),
            get: Some(events_get),
        };
        let out_events = clap_output_events {
            ctx: null_mut(),
            try_push: Some(events_try_push),
        };

        let process = |plugin: *const clap_plugin,
                       frames: u32,
                       steady: i64,
                       input: *const clap_audio_buffer,
                       output: *mut clap_audio_buffer| {
            let proc = clap_process {
                steady_time: steady,
                frames_count: frames,
                transport: null(),
                audio_inputs: input,
                audio_outputs: output,
                audio_inputs_count: 1,
                audio_outputs_count: 1,
                in_events: &in_events as *const _,
                out_events: &out_events as *const _,
            };
            (plugin.as_ref().unwrap().process.unwrap())(plugin, &proc)
        };

        // 1 · silence in, silence out
        let mut status = 0;
        for block in 0..8 {
            status = process(
                plugin_ptr,
                frames as u32,
                (block * frames) as i64,
                &input_buf,
                &mut output_buf,
            );
        }
        let silent = out_left.iter().chain(out_right.iter()).all(|v| *v == 0.0);
        println!("silence            status={status} output_all_zero={silent}");
        if !ok_status(status) || !silent {
            failures.push("silence did not stay silent".to_string());
        }

        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();

        // 2 · loud tone passes at unity
        let amp = 0.5f32;
        for block in 0..64 {
            for i in 0..frames {
                let n = (block * frames + i) as f32;
                let s = amp * (std::f32::consts::TAU * 937.5 * n / 48_000.0).sin();
                left[i] = s;
                right[i] = s;
            }
            status = process(
                plugin_ptr,
                frames as u32,
                ((8 + block) * frames) as i64,
                &input_buf,
                &mut output_buf,
            );
        }
        let tail = &out_left[frames / 2..];
        let input_tail = &left[frames / 2..];
        let db = 20.0 * (rms(tail) / rms(input_tail)).log10();
        println!("tone               status={status} gain={db:+.3} dB");
        if !ok_status(status) || db.abs() > 0.05 {
            failures.push(format!("loud tone was changed by {db:+.2} dB"));
        }

        // 3 · a quiet tone is pulled down by the default floors (-14 dB and -10 dB)
        let quiet_amp = 1.0e-3f32;
        let quiet_offset = (8 + 64) * frames;
        for block in 0..96 {
            for i in 0..frames {
                let n = (block * frames + i) as f32;
                let s = quiet_amp * (std::f32::consts::TAU * 937.5 * n / 48_000.0).sin();
                left[i] = s;
                right[i] = s;
            }
            status = process(
                plugin_ptr,
                frames as u32,
                (quiet_offset + block * frames) as i64,
                &input_buf,
                &mut output_buf,
            );
        }
        let quiet_db = 20.0 * (rms(&out_left[frames / 2..]) / rms(&left[frames / 2..])).log10();
        let expected = -24.0f32;
        println!("expansion          status={status} gain={quiet_db:+.3} dB (floors sum to {expected:+.1})");
        if !ok_status(status) || quiet_db > -12.0 || (quiet_db - expected).abs() > 3.0 {
            failures.push(format!(
                "a -60 dBFS tone was changed by {quiet_db:+.2} dB, expected about {expected:+.1} dB"
            ));
        }

        // 4 · nothing is non-finite
        let finite = out_left
            .iter()
            .chain(out_right.iter())
            .all(|v| v.is_finite());
        println!("finite             {finite}");
        if !finite {
            failures.push("non-finite samples".to_string());
        }

        (plugin.stop_processing.unwrap())(plugin_ptr);
        (plugin.deactivate.unwrap())(plugin_ptr);
        (plugin.destroy.unwrap())(plugin_ptr);

        // 5 · the sibling VST3 bundle exports the factory entry point
        let explicit_vst3 = vst3_arg.is_some();
        match vst3_library(&path, vst3_arg) {
            None if explicit_vst3 => {
                println!("vst3               missing (--vst3 path did not resolve)");
                failures.push("--vst3 did not resolve to a bundle or library".to_string());
            }
            None => println!("vst3               skipped (no .vst3 bundle; pass --vst3 <path>)"),
            Some(lib_path) => match libloading::Library::new(&lib_path) {
                Err(err) => {
                    println!(
                        "vst3               {} unloadable: {err}",
                        lib_path.display()
                    );
                    failures.push(format!("{} could not be loaded", lib_path.display()));
                }
                Ok(vst3) => {
                    let factory = vst3.get::<*const c_void>(b"GetPluginFactory");
                    let found = factory.is_ok();
                    println!(
                        "vst3               {} GetPluginFactory={found}",
                        lib_path.display()
                    );
                    if !found {
                        failures.push(format!(
                            "{} does not export GetPluginFactory",
                            lib_path.display()
                        ));
                    }
                }
            },
        }

        if failures.is_empty() {
            println!("\nPASS · loaded, activated and processed the built CLAP");
        } else {
            println!("\nFAIL · {}", failures.len());
            for f in &failures {
                println!("  - {f}");
            }
            std::process::exit(1);
        }
    }
}
