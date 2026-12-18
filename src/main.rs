mod anim;
mod animation;
mod assets;
mod character;
mod cozy;
mod eyes;
mod face;
mod film;
mod films;
mod gltf;
#[cfg(feature = "gpu")]
mod gpu;
mod ir;
mod math;
mod mesh;
mod motion3;
mod project;
mod render;
mod scene;
mod score;
mod shotqa;
mod skeleton;

mod archive;
mod backend;
mod bonedry;
mod cli;
mod director;
mod edit;
mod editor;
mod encoder;
mod filters;
mod glb;
mod ingest;
mod lipsync;
mod mcp;
mod media;
mod packs;
mod postfx;
mod project_film;
mod provenance;
mod reproduce;
mod scaffold;
mod sculta;
mod shorts_gen;
mod shorts_qa;
mod shots;
mod util;
mod voice;
#[cfg(target_arch = "wasm32")]
mod wasm;

#[allow(unused_imports)]
pub(crate) use archive::*;
#[allow(unused_imports)]
pub(crate) use backend::*;
#[allow(unused_imports)]
pub(crate) use cli::*;
#[allow(unused_imports)]
pub(crate) use encoder::*;
#[allow(unused_imports)]
pub(crate) use filters::*;
#[allow(unused_imports)]
pub(crate) use ingest::*;
#[allow(unused_imports)]
pub(crate) use mcp::*;
#[allow(unused_imports)]
pub(crate) use packs::*;
#[allow(unused_imports)]
pub(crate) use postfx::*;
#[allow(unused_imports)]
pub(crate) use reproduce::*;
#[allow(unused_imports)]
pub(crate) use scaffold::*;
#[allow(unused_imports)]
pub(crate) use sculta::*;
#[allow(unused_imports)]
pub(crate) use shots::*;
#[allow(unused_imports)]
pub(crate) use util::*;

use std::io::Write;

use std::process::{Command, Stdio};

use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
};

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_overlay_tints_bottom_but_not_centre() {
        let (w, h) = (100usize, 200usize);
        let mut buf = vec![200u8; w * h * 3];
        safe_overlay(&mut buf, w, h, 3);
        let centre = (100 * w + 40) * 3;
        let bottom = (190 * w + 40) * 3;
        assert_eq!(&buf[centre..centre + 3], &[200, 200, 200]);
        assert_ne!(&buf[bottom..bottom + 3], &[200, 200, 200]);
        assert!(buf[bottom] > buf[bottom + 1], "red tint expected");
    }

    #[test]
    fn decimate_append_reassigns_plain_final_name() {
        let s = append_decimate("flange = box(1, 1, 1)\nflange\n", 0.5).unwrap();
        assert!(
            s.ends_with("flange = flange | decimate(ratio=0.5)\n"),
            "{s}"
        );
    }

    #[test]
    fn decimate_append_rejects_complex_final_expression() {
        assert!(append_decimate("x = load(\"a.obj\")\n", 0.5).is_none());
        assert!(append_decimate("box(1, 1, 1)\n", 0.5).is_none());
    }

    fn nop_stage(_s: &mut crate::scene::Scene, _b: &mut crate::film::Beat) {}

    #[test]
    fn shot_range_honours_frames_inside_the_shot() {
        let film = film::Film {
            fps: 24,
            shots: vec![
                film::Shot::new("a", 48, nop_stage),
                film::Shot::new("b", 48, nop_stage),
            ],
        };
        assert_eq!(range_for_shot(&film, 2, Some(12), None), Ok((48, 12)));
        assert_eq!(range_for_shot(&film, 2, None, None), Ok((48, 48)));
        assert_eq!(range_for_shot(&film, 1, Some(48), None), Ok((0, 48)));
        assert!(range_for_shot(&film, 2, Some(49), None).is_err());
        assert!(range_for_shot(&film, 2, Some(0), None).is_err());
        assert!(range_for_shot(&film, 2, None, Some(0)).is_err());
        assert!(range_for_shot(&film, 0, None, None).is_err());
        assert!(range_for_shot(&film, 3, None, None).is_err());
    }

    #[test]
    fn sculta_beside_uses_exe_folder() {
        let p = sculta_beside(Path::new("/opt/guide/er0s-motion-guide"));
        assert_eq!(p.parent(), Some(Path::new("/opt/guide")));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("sculta")
        );
    }

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn stored_zip_has_local_central_and_end_blocks() {
        let zip = stored_zip(&[("a.txt".to_string(), b"hello".to_vec())]);
        assert_eq!(&zip[0..4], &[0x50, 0x4B, 0x03, 0x04]);
        assert!(zip.windows(4).any(|w| w == [0x50, 0x4B, 0x01, 0x02]));
        assert_eq!(
            &zip[zip.len() - 22..zip.len() - 18],
            &[0x50, 0x4B, 0x05, 0x06]
        );
        assert!(zip.windows(5).any(|w| w == b"a.txt"));
        assert!(zip.windows(5).any(|w| w == b"hello"));
    }

    #[test]
    fn segment_local_restarts_at_each_shot() {
        let starts = [0u32, 48];
        assert_eq!(segment_local_frame(0, &starts), 0);
        assert_eq!(segment_local_frame(47, &starts), 47);
        assert_eq!(segment_local_frame(48, &starts), 0);
        assert_eq!(segment_local_frame(95, &starts), 47);
        assert_eq!(segment_local_frame(10, &[]), 10);
    }

    #[test]
    fn blurmove_leaves_uniform_frames_unchanged() {
        let mut buf = vec![200u8; 32 * 32 * 3];
        apply_blurmove(&mut buf, 32, 32, 3, true);
        assert!(buf.iter().all(|&b| b == 200));
        apply_blurmove(&mut buf, 32, 32, 3, false);
        assert!(buf.iter().all(|&b| b == 200));
    }

    #[test]
    fn blurmove_mosaic_reduces_distinct_colours_and_keeps_alpha() {
        let (w, h) = (64usize, 64usize);
        let mut buf = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                buf[i] = (x * 4) as u8;
                buf[i + 1] = (y * 4) as u8;
                buf[i + 2] = 128;
                buf[i + 3] = 77;
            }
        }
        let distinct = |b: &[u8]| {
            b.chunks_exact(4)
                .map(|p| [p[0], p[1], p[2]])
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        let before = distinct(&buf);
        apply_blurmove(&mut buf, w, h, 4, true);
        assert!(distinct(&buf) < before, "mosaic should collapse colours");
        assert!(buf.chunks_exact(4).all(|p| p[3] == 77));
    }

    #[test]
    fn lens_words_follow_focal_bands() {
        assert_eq!(lens_word(16.0), "ultra-wide angle");
        assert_eq!(lens_word(24.0), "wide-angle");
        assert_eq!(lens_word(35.0), "wide");
        assert_eq!(lens_word(50.0), "normal");
        assert_eq!(lens_word(85.0), "short telephoto");
        assert_eq!(lens_word(135.0), "telephoto");
    }

    #[test]
    fn starter_facts_prompt_and_otio_are_consistent() {
        let film = crate::films::starter::film();
        let facts = shot_facts(&film, &render::Format::LANDSCAPE).unwrap();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].title, "Wide");
        assert_eq!(facts[1].start_frame, 48);
        assert!(
            (facts[0].focal_mm - 34.0).abs() < 0.01,
            "{}",
            facts[0].focal_mm
        );
        let json = facts_json("starter", &film, &facts, "none");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["fps"], 24);
        assert_eq!(v["shots"][1]["start_frame"], 48);
        let p = prompt_text(&facts, film.fps, Some("noir"));
        let facts_s = facts_json("starter", &film, &facts, "none");
        assert!(facts_s.contains("\"size\""), "{facts_s}");
        assert!(p.contains("@vid1"), "{p}");
        assert!(p.contains("Shot 1"), "{p}");
        assert!(p.contains("Cut to shot 2"), "{p}");
        assert!(p.contains("Style: noir."), "{p}");
        let otio = build_otio("starter", &film, &render::Format::LANDSCAPE).unwrap();
        let ov: serde_json::Value = serde_json::from_str(&otio).unwrap();
        assert_eq!(ov["OTIO_SCHEMA"], "Timeline.1");
        let clips = ov["tracks"]["children"][0]["children"].as_array().unwrap();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0]["name"], "Wide");
        assert_eq!(
            clips[0]["metadata"]["er0s-motion-guide"]["lens"]["vertical_aperture_mm"]
                .as_f64()
                .unwrap(),
            20.25
        );
    }

    #[test]
    fn mcp_dispatch_covers_core_methods() {
        use serde_json::json;
        let all = films::all();
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}});
        let resp = mcp_handle(&init, &all).unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-11-25");
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let resp = mcp_handle(&list, &all).unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 15);
        assert!(tools.iter().any(|t| t["name"] == "render_film"));
        assert!(tools.iter().any(|t| t["name"] == "check_provenance"));
        let bad = json!({"jsonrpc": "2.0", "id": 3, "method": "nope/method"});
        let resp = mcp_handle(&bad, &all).unwrap();
        assert_eq!(resp["error"]["code"], -32601);
        let notif = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert!(mcp_handle(&notif, &all).is_none());
        let call = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "describe_film", "arguments": {"film": "starter"}}});
        let resp = mcp_handle(&call, &all).unwrap();
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"Wide\""), "{text}");
        let call_bad = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "describe_film", "arguments": {"film": "nope"}}});
        let resp = mcp_handle(&call_bad, &all).unwrap();
        assert_eq!(resp["result"]["isError"], true);
        let shot_call = json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "describe_shot", "arguments": {"film": "starter", "shot": 1}}});
        let resp = mcp_handle(&shot_call, &all).unwrap();
        let stext = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(stext.contains("MM"), "{stext}");
        assert!(stext.contains("subject fills"), "{stext}");
    }

    #[test]
    fn style_and_subtitle_helpers() {
        assert!(style_vf("warm").is_some());
        assert!(style_vf("noir").is_some());
        assert!(style_vf("poster").is_some());
        assert!(style_vf("blueprint").is_some());
        assert!(style_vf("cosmic").is_some());
        assert!(style_vf("bogus").is_none());
        assert_eq!(escape_subtitles_path("C:\\caps\\a.srt"), "C\\:/caps/a.srt");
    }

    #[test]
    fn audio_parsers_read_volumedetect_and_silence() {
        let text = "[Parsed_volumedetect_0 @ 0x55] mean_volume: -18.4 dB\n\
                    [Parsed_volumedetect_0 @ 0x55] max_volume: -3.1 dB\n\
                    [Parsed_silencedetect_1 @ 0x66] silence_start: 1.25\n\
                    [Parsed_silencedetect_1 @ 0x66] silence_end: 2.75 | silence_duration: 1.5\n\
                    [Parsed_silencedetect_1 @ 0x66] silence_start: 4.0\n\
                    [Parsed_silencedetect_1 @ 0x66] silence_end: 4.5 | silence_duration: 0.5\n";
        assert_eq!(parse_volumedetect(text), (Some(-18.4), Some(-3.1)));
        assert_eq!(parse_silencedetect(text), vec![(1.25, 2.75), (4.0, 4.5)]);
        assert_eq!(parse_volumedetect("nothing here"), (None, None));
        assert!(parse_silencedetect("nothing here").is_empty());
    }

    #[test]
    fn readcheck_flags_cover_clip_unsafe_and_long_static() {
        let clean = readcheck_flags(&[0.25, 0.25, 0.75, 0.75], true, true, true, 48, 24);
        assert!(clean.is_empty(), "{clean:?}");
        let clipped = readcheck_flags(&[-0.05, 0.2, 0.9, 0.8], false, true, true, 48, 24);
        assert!(
            clipped.contains(&"subject-clipped".to_string()),
            "{clipped:?}"
        );
        let unsafe_zone = readcheck_flags(&[0.3, 0.02, 0.7, 0.5], true, true, true, 48, 24);
        assert!(
            unsafe_zone.contains(&"subject-in-unsafe-zone".to_string()),
            "{unsafe_zone:?}"
        );
        let long_static =
            readcheck_flags(&[0.25, 0.25, 0.75, 0.75], false, true, false, 24 * 6, 24);
        assert!(
            long_static.contains(&"long-static-shot".to_string()),
            "{long_static:?}"
        );
        let no_lead = readcheck_flags(&[-0.5, 0.0, 1.5, 1.0], true, false, true, 48, 24);
        assert!(no_lead.is_empty(), "{no_lead:?}");
    }

    #[test]
    fn video_md_report_carries_facts_and_prompt_slots() {
        let shot = ShotAnalysis {
            index: 1,
            start_s: 0.0,
            end_s: 4.0,
            frames: 96,
            palette: vec!["#112233".to_string()],
            motion_label: "static, locked-off shot".to_string(),
            pan_px_s: 0.0,
            tilt_px_s: 0.0,
            residual: 0.0,
            luma: 80.0,
            subjects: vec![],
            qa: vec![],
        };
        let report = IngestReport {
            fps: 24.0,
            width: 640,
            height: 360,
            duration_s: 4.0,
            cuts_s: vec![],
            shots: vec![shot],
            audio: AudioReport {
                present: true,
                mean_db: Some(-18.4),
                max_db: Some(-3.1),
                silence: vec![(1.25, 2.75)],
            },
        };
        let md = video_md_report("ref.mp4", &report, "src/films/ref.rs");
        assert!(md.contains("# VIDEO.md"), "{md}");
        assert!(md.contains("Shot 1"), "{md}");
        assert!(md.contains("image_prompt:"), "{md}");
        assert!(md.contains("video_prompt:"), "{md}");
        assert!(md.contains("-18.4 dB"), "{md}");
        assert!(md.contains("1.25 to 2.75 s"), "{md}");
    }

    #[test]
    fn compare_facts_reports_diffs() {
        let mk = |focal: f64, size: &str| ShotFacts {
            index: 1,
            title: "A".to_string(),
            start_frame: 0,
            end_frame: 47,
            focal_mm: focal,
            focal_mm_end: focal,
            lens_word: "wide".to_string(),
            camera_phrase: "static, locked-off shot".to_string(),
            camera_move_id: "static",
            camera_label: "Static / locked-off",
            moving: false,
            in_frame: vec![],
            export_framing: cozy::ExportFraming {
                sampled_frames: vec![],
                screen_fraction: [0.0, 0.0],
                in_frame: None,
                behind_camera: vec![],
                cut: vec![],
            },
            eye: [0.0, 1.0, 5.0],
            camera_to: [0.0, 1.0, 5.0],
            size_name: size.to_string(),
            view: "front".to_string(),
            level: "eye level",
            distance_m: 5.0,
            subject_fill: 0.5,
            subject_box: [0.25, 0.25, 0.75, 0.75],
            subject_center: [0.0, 1.0, 0.0],
            groups: vec![4],
            qa: vec![],
        };
        let d = compare_facts(&[mk(35.0, "medium shot")], &[mk(28.0, "long shot")]);
        assert!(d.iter().any(|x| x.contains("focal_mm")), "{d:?}");
        assert!(d.iter().any(|x| x.contains("size")), "{d:?}");
        assert!(compare_facts(&[mk(35.0, "medium shot")], &[mk(35.0, "medium shot")]).is_empty());
    }

    #[test]
    fn svg_map_has_one_polyline_per_shot() {
        let film = crate::films::starter::film();
        let svg = build_svg_map(&film, &render::Format::LANDSCAPE).unwrap();
        assert!(svg.contains("<svg"));
        assert_eq!(svg.matches("<polyline").count(), 2);
    }

    #[test]
    fn ssim_line_parses() {
        let text = "[Parsed_ssim_0 @ 0x123] SSIM Y:0.9 U:0.8 V:0.85 All:0.876543 (31.2)";
        assert_eq!(parse_ssim(text), Some(0.876543));
        assert_eq!(parse_ssim("no score here"), None);
    }

    #[test]
    fn blackdetect_lines_parse() {
        let text = "black_start:1.500000 black_end:2.750000 black_duration:1.250000\nblack_start:5.000000 black_end:5.500000 black_duration:0.500000\n";
        assert_eq!(parse_blackdetect(text), vec![(1.5, 2.75), (5.0, 5.5)]);
    }

    #[test]
    fn template_names_are_sanitized_and_validated() {
        assert_eq!(
            template_stem(None, "My Cool Video!.mp4").unwrap(),
            "my_cool_video"
        );
        assert_eq!(template_stem(None, "123.mp4").unwrap(), "template_123");
        assert_eq!(
            template_stem(Some("good-name"), "x.mp4").unwrap(),
            "good_name"
        );
        assert!(template_stem(Some("Bad Name"), "x.mp4").is_err());
        assert!(template_stem(Some("type"), "x.mp4").is_err());
        assert!(template_stem(None, "/tmp/!!!.mp4").is_err());
    }

    #[test]
    fn showinfo_cuts_parse() {
        let text = "frame=1 pts_time:0.500000\n[Parsed_showinfo_1 @ 0x0] n:2 pts_time:2.250000 dur:0\nnoise\nn:3 pts_time:4.000000\n";
        assert_eq!(parse_showinfo_cuts(text), vec![0.5, 2.25, 4.0]);
    }

    #[test]
    fn diff_cuts_group_strongest_spike() {
        let times: Vec<f64> = (0..20).map(|i| i as f64 * 0.25 + 0.125).collect();
        let mut diffs = vec![1.0f64; 20];
        diffs[12] = 30.0; // spike arriving at t=3.125 -> cut midpoint 3.0
        diffs[11] = 18.0; // weaker neighbour inside the same 0.5 s group
        assert_eq!(diff_cuts(&times, &diffs, 24.0), vec![3.0]);
        assert!(diff_cuts(&times, &diffs, 40.0).is_empty());
    }

    #[test]
    fn palette_quantizes_to_dominant_colours() {
        let mut rgb = Vec::new();
        for _ in 0..4 {
            rgb.extend_from_slice(&[255, 0, 0]);
        }
        for _ in 0..4 {
            rgb.extend_from_slice(&[0, 0, 255]);
        }
        let pal = dominant_palette(&rgb, 2);
        assert_eq!(pal.len(), 2);
        assert!(pal.contains(&"#ff0000".to_string()), "{pal:?}");
        assert!(pal.contains(&"#0000ff".to_string()), "{pal:?}");
    }

    #[test]
    fn shift_estimation_recovers_translation() {
        let (w, h) = (48usize, 32usize);
        let f = |x: i32, y: i32| ((x * 7 + y * 13).rem_euclid(251)) as u8;
        let mut a = vec![0u8; w * h];
        let mut b = vec![0u8; w * h];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                a[(y as usize) * w + x as usize] = f(x, y);
                b[(y as usize) * w + x as usize] = f(x - 3, y + 2);
            }
        }
        let (dx, dy, resid) = estimate_shift(&a, &b, w, h);
        assert_eq!((dx, dy), (3, -2), "residual {resid}");
        assert!(resid < 1.0, "{resid}");
    }
}
