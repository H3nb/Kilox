// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn parses_defaults_and_overrides() {
    let cfg = RunConfig::parse([
        "demo.jar".into(),
        "--width".into(),
        "176".into(),
        "--height".into(),
        "208".into(),
        "--scale".into(),
        "3".into(),
        "--class".into(),
        "com.example.DemoMidlet".into(),
        "--heap".into(),
        "expanded".into(),
        "--save-dir".into(),
        "saves/demo".into(),
        "--soundfont".into(),
        "gm.sf2".into(),
        "--smoke-ticks".into(),
        "10".into(),
        "--log".into(),
        "session.log".into(),
    ])
    .unwrap()
    .unwrap();

    assert_eq!(cfg.jar_path, PathBuf::from("demo.jar"));
    assert_eq!(cfg.width, 176);
    assert_eq!(cfg.height, 208);
    assert_eq!(cfg.scale, 3);
    assert_eq!(cfg.main_class.as_deref(), Some("com/example/DemoMidlet"));
    assert_eq!(cfg.limits.heap.profile, MidletHeapProfile::Expanded);
    assert_eq!(cfg.device_profile, DeviceProfile::SonyEricssonK800i);
    let generic = RunConfig::parse(["demo.jar", "--device", "generic"].map(String::from))
        .unwrap()
        .unwrap();
    assert_eq!(generic.device_profile, DeviceProfile::Generic);
    assert_eq!(generic.limits.heap.array_bytes, 32 * MIB);
    assert_eq!(generic.log_path, None);
    assert_eq!(cfg.save_dir, Some(PathBuf::from("saves/demo")));
    assert!(!cfg.no_save);
    assert_eq!(cfg.soundfont, Some(PathBuf::from("gm.sf2")));
    assert!(!cfg.no_audio);
    assert_eq!(cfg.smoke_ticks, Some(10));
    assert_eq!(cfg.log_path, Some(PathBuf::from("session.log")));
}

#[test]
fn help_returns_none() {
    assert!(RunConfig::parse(["--help".into()]).unwrap().is_none());
}

#[test]
fn gpu_window_options_are_opt_in_and_smoke_stays_headless() {
    let parse = |args: &[&str]| RunConfig::parse(args.iter().copied().map(String::from));
    let defaults = parse(&["demo.jar"]).unwrap().unwrap();
    assert_eq!(defaults.renderer, Renderer::Software);
    assert_eq!(defaults.filter, Filter::Nearest);
    assert_eq!(defaults.shader, Shader::None);
    assert!(parse(&["demo.jar", "--filter", "linear"]).is_err());
    assert!(parse(&["demo.jar", "--shader", "crt"]).is_err());
    assert!(parse(&["demo.jar", "--shader", "bloom"]).is_err());
    let window = parse(&[
        "demo.jar",
        "--renderer",
        "gpu",
        "--filter",
        "linear",
        "--shader",
        "crt",
    ]);
    if cfg!(feature = "wgpu") {
        assert_eq!(window.unwrap().unwrap().renderer, Renderer::Gpu);
    } else {
        assert!(window.unwrap_err().contains("--features wgpu"));
    }
    let smoke = parse(&[
        "demo.jar",
        "--renderer",
        "gpu",
        "--filter",
        "linear",
        "--shader",
        "crt",
        "--smoke-ticks",
        "1",
    ])
    .unwrap()
    .unwrap();
    assert_eq!(smoke.smoke_ticks, Some(1));
    assert_eq!(smoke.filter, Filter::Linear);
    assert_eq!(smoke.shader, Shader::Crt);
}

#[test]
fn gpu_3d_selection_is_independent_of_window_and_smoke_options() {
    let parse = |args: &[&str]| RunConfig::parse(args.iter().copied().map(String::from));
    let default = parse(&["demo.jar"]).unwrap().unwrap();
    assert_eq!(default.renderer_3d, Renderer::Software);
    assert_eq!(default.scale_3d, None);
    assert!(parse(&["demo.jar", "--3d-scale", "2"]).is_err());
    assert!(parse(&["demo.jar", "--3d", "gpu", "--3d-scale", "0"]).is_err());
    assert!(parse(&["demo.jar", "--3d", "gpu", "--3d-scale", "4294967296"]).is_err());
    assert!(parse(&["demo.jar", "--3d", "invalid"]).is_err());
    let explicit = parse(&[
        "demo.jar",
        "--smoke-ticks",
        "1",
        "--3d",
        "gpu",
        "--3d-scale",
        "4",
    ]);
    if cfg!(feature = "wgpu") {
        let cfg = explicit.unwrap().unwrap();
        assert_eq!(cfg.renderer, Renderer::Software);
        assert_eq!(cfg.renderer_3d, Renderer::Gpu);
        assert_eq!(cfg.scale_3d, Some(4));
        assert_eq!(cfg.smoke_ticks, Some(1));
    } else {
        assert!(explicit.unwrap_err().contains("--features wgpu"));
    }
}

#[test]
fn host_limits_override_the_selected_preset_independently_of_option_order() {
    let config = RunConfig::parse(
        [
            "game.jar",
            "--heap-objects",
            "52000",
            "--heap",
            "large",
            "--heap-array-mib",
            "12",
            "--heap-image-mib",
            "16",
            "--jar-mib",
            "72",
        ]
        .map(str::to_owned),
    )
    .unwrap()
    .unwrap();
    assert_eq!(config.limits.heap.profile, MidletHeapProfile::Large);
    assert_eq!(config.limits.heap.object_records, 52_000);
    assert_eq!(config.limits.heap.array_bytes, 12 * MIB);
    assert_eq!(config.limits.heap.image_bytes, 16 * MIB);
    assert_eq!(config.limits.archive.archive_bytes, 72 * MIB);
}

#[test]
fn cli_command_parses_sweep_subcommand_and_run_console_options() {
    let sweep_cmd = CliCommand::parse(
        [
            "sweep",
            "roms",
            "-r",
            "-j",
            "4",
            "--ticks",
            "90",
            "--input",
            "20:fire,50:down",
            "--report",
            "out.json",
            "--thumbs",
            "thumbs",
        ]
        .map(str::to_owned),
    )
    .expect("sweep command should parse");
    match sweep_cmd {
        CliCommand::Sweep(cfg) => {
            assert_eq!(cfg.target, PathBuf::from("roms"));
            assert!(cfg.recursive);
            assert_eq!(cfg.jobs, 4);
            assert_eq!(cfg.ticks, 90);
            assert_eq!(cfg.input_macro.steps.len(), 2);
            assert_eq!(cfg.report_path, Some(PathBuf::from("out.json")));
            assert_eq!(cfg.thumbs_dir, Some(PathBuf::from("thumbs")));
        }
        other => panic!("expected Sweep command, got {other:?}"),
    }

    let run_cmd = CliCommand::parse(
        [
            "demo.jar",
            "--console",
            "--trace",
            "exceptions,probes",
            "--record",
            "take1.krec.json",
            "--dump-png",
            "frame.png",
        ]
        .map(str::to_owned),
    )
    .expect("run command should parse");
    match run_cmd {
        CliCommand::Run(cfg) => {
            assert!(cfg.console);
            assert_eq!(
                cfg.trace_mask,
                TraceMask::EXCEPTIONS.union(TraceMask::PROBES)
            );
            assert_eq!(cfg.record_path, Some(PathBuf::from("take1.krec.json")));
            assert_eq!(cfg.dump_png, Some(PathBuf::from("frame.png")));
            let cfg = RunConfig::parse(
                [
                    "demo.jar",
                    "--smoke-ticks",
                    "6",
                    "--replay",
                    "golden.krec.json",
                ]
                .map(str::to_owned),
            )
            .expect("replay should parse")
            .expect("run config");
            assert_eq!(cfg.replay_path, Some(PathBuf::from("golden.krec.json")));
        }
        other => panic!("expected Run command, got {other:?}"),
    }

    let audit_cmd = CliCommand::parse(["audit", "roms", "-r", "--top", "15"].map(str::to_owned))
        .expect("audit command should parse");
    match audit_cmd {
        CliCommand::Audit(cfg) => {
            assert_eq!(cfg.target, PathBuf::from("roms"));
            assert!(cfg.recursive);
            assert_eq!(cfg.top, 15);
        }
        other => panic!("expected Audit command, got {other:?}"),
    }

    let empty = CliCommand::parse(std::iter::empty::<String>());
    let explicit_ui = CliCommand::parse(["ui", "demo.jar"].map(str::to_owned));
    #[cfg(feature = "gui")]
    {
        assert!(matches!(empty, Ok(CliCommand::Gui(None))));
        assert!(matches!(
            explicit_ui,
            Ok(CliCommand::Gui(Some(ref p))) if p.as_os_str() == "demo.jar"
        ));
    }
    #[cfg(not(feature = "gui"))]
    {
        assert!(empty.is_err());
        assert!(explicit_ui.is_err());
    }
}
