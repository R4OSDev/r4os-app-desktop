//! CPU scene references for the current icon grid, layer order and COLOR_V1
//! compositor. Scenes unaffected by the grid retain their original Zig146 hashes.
use super::super::{content_hash::Blake3, shapes::Renderer, software::tests::OriginalColors};
use super::*;
use crate::shell::{
    desktop_items::{FsKind, Item},
    message_box::{Buttons, Kind as MessageKind},
};
use crate::windows::window::Kind;
use alloc::{format, vec};
use r4os_contract::{self as a, GuiFontInfo, GuiGlyphBitmap};
struct Builtin;
impl Fonts for Builtin {
    fn revision(&mut self) -> u32 {
        1
    }
    fn has_glyph_row(&self) -> bool {
        false
    }
    fn info(&mut self, _: u32, _: &mut GuiFontInfo) -> i32 {
        -1
    }
    fn bitmap(&mut self, _: u32, _: u32, _: &mut GuiGlyphBitmap) -> i32 {
        -1
    }
    fn row(&mut self, _: u32, _: u32, _: u32) -> u64 {
        0
    }
}
struct NoIcons;
impl desktop_view::Icons for NoIcons {
    fn item<F: Fonts>(&mut self, _: &mut Ui<'_, '_, F>, _: &Item, _: i32, _: i32) -> Result<bool> {
        Ok(false)
    }
}
impl taskbar_view::Icons for NoIcons {
    fn quick<F: Fonts>(&mut self, _: &mut Ui<'_, '_, F>, _: &[u8], _: i32, _: i32) -> Result<bool> {
        Ok(false)
    }
}
#[test]
fn original_ten_complete_cpu_scene_order_fullscreen_damage_and_wallpaper_pixels() {
    check_scene_sequence(false);
}
#[test]
fn moving_window_incremental_pixels_match_fresh_full_render() {
    check_scene_sequence(true);
}
fn check_scene_sequence(movement: bool) {
    let expected = [
        "377b200086b5419bba303e84a83ef27040b2cefe37ae6b00018a07d6cdabf77f",
        "5927612dca45796f6dfaaa501b5e4ce3700927fcfb888f4f5ab9fe15a5217cf4",
        "a3c3ccf0dd7cd1e30e444cd950bef27695ab088c0dd32c21d5305c9e3dbdce30",
        "63d071460dbebb735d5b835c5f40b4baaca6dc2587aa5da1b5007588fd7843ef",
        "652c6307fa657b698126ae3f38e029aa867fc5f116044e5bb201ef82030e213e",
        "4f58dc7c0ff8f0b45c9d96564d3a996ad8be3dbade818a83c07261db98bb5eb3",
        "30a930d5a08f7999dfb3b28d07b18d5e59f1989a44b2a754ca00ab3c9e763bfe",
        "b61e7c5af5c7cf75fafec9202045d2beb9124f0f4f6cdc6b687b88b699e654fa",
        "29ea20fd22d313bce8fe5634d5cd9754d801fb096ef912a96e904e37a76fb176",
        "1dc5ad42220b3ae5b03b56041a300f298177a57074ad8de79acf23c8f81ddb31",
    ];
    for (case, expected) in expected.into_iter().enumerate() {
        if movement && case != 1 { continue; }
        let (w, h) = (640, 480);
        let mut pixels = vec![0x123456; w * h];
        let mut windows = Controller::default();
        if case > 0 && case < 9 {
            windows.window_mut(0).unwrap().bind_console(13, c"Term");
            let win = windows.window_mut(2).unwrap();
            win.bind_app(17, c"App");
            win.set_normal(Rect::new(180, 140, 300, 220));
            windows.focus_or_restore(2);
        }
        if case == 5 {
            windows.window_mut(2).unwrap().set_fullscreen(
                true,
                Rect::new(0, 0, 640, 480),
                work_area(640, 480, 32),
            );
        }
        let mut clients = Clients::default();
        let mut launches: [crate::hosted::runtime::ConsoleLaunch; 4] = core::array::from_fn(|_| Default::default());
        launches[0] = crate::hosted::runtime::ConsoleLaunch::new(b"Console title", b"C:\\APPS\\Term.R4X", b"/ARG").unwrap();
        let consoles = core::array::from_fn::<_, 4, _>(|_| Snapshot::new().unwrap());
        let texts = core::array::from_fn::<_, 4, _>(|_| Surface::default());
        let mut items = Items::new().unwrap();
        for (i, name) in [
            b"C:\\DIR".as_slice(),
            b"C:\\A.R4X",
            b"C:\\Text.txt",
            "C:\\Lange A\u{308}中.txt".as_bytes(),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(items.add(Item::new(
                name,
                if i == 0 {
                    FsKind::Directory
                } else {
                    FsKind::File
                }
            )));
        }
        items.layout(640, 480, 32);
        let config = Config::default();
        let quick = Bar::defaults();
        let menu = Menu::defaults();
        let tray = Registry::new().unwrap();
        let mut cache = Cache::new().unwrap();
        let wallpaper: [u32; 64] =
            core::array::from_fn(|i| ((i * 17397 + 0x173954) & 0xffffff) as u32);
        let overlay = match case {
            3 => Overlay::Run {
                path: b"C:\\APPS\\Editor.R4X",
                focus: Target::RunInput,
            },
            4 => Overlay::Message(message_box::View {
                kind: MessageKind::Warning,
                buttons: Buttons::OkCancel,
                title: b"Notice",
                text: b"Whole scene message.",
                focus: Target::MessageNo,
            }),
            _ => Overlay::None,
        };
        let full = Rect::new(0, 0, w as i32, h as i32);
        let mut owner = software::Owner::new(128 * 1024 * 1024).unwrap();
        let mut shapes = Renderer::default();
        // Exercise the same scene one update at a time. The reference below
        // starts with an empty target and a fresh raster cache on every step.
        for step in 0..if movement { 9 } else { 1 } {
        let mut changed = full;
        if step > 0 {
            let win = windows.window_mut(2).unwrap();
            let old = win.frame_surface().rect;
            let x = [180, 180, 194, 208, 208, -22, 60, 220, 220][step];
            let width = if step >= 7 { 318 } else { 300 };
            win.set_normal(Rect::new(x, 140, width, 220));
            changed = intersect(old.merged(win.frame_surface().rect), full).unwrap();
            if step == 1 || step == 4 {
                let handle = a::ProgramProcessHandle { instance_id:17, generation:42, ..Default::default() };
                let commands = [a::GuiFrameCommand {
                    kind: a::gui_frame_command_kind_clear,
                    rgb: if step == 1 {0x334455} else {0xf0a030},
                    ..Default::default()
                }];
                let mut reader = crate::hosted::frame_snapshot::tests::Fake::new(handle, step as u64, &commands, &[]);
                let client = clients.slot_mut(2).unwrap();
                assert!(client.bind(handle, crate::hosted::client::Origin::Adopted, b"Test", &mut reader));
                client.frames_mut().mark_pending();
                assert_eq!(client.frames_mut().refresh(&mut reader), crate::hosted::frame_snapshot::Refresh::Updated);
            }
            if step == 8 {
                windows.focus_or_restore(0);
                changed = full;
            }
        }
        let scene = Scene {
            width: 640,
            height: 480,
            path: Path::PrimaryCpu,
            disabled: false,
            hosted: Hosted {
                windows: &windows,
                clients: &clients,
                consoles: &consoles,
                texts: &texts,
                launches: &launches,
                font: a::gui_font_builtin_id,
                terminal: (case == 6).then_some(0),
                blink: true,
            },
            shell: Shell {
                config: &config,
                items: &items,
                quick: &quick,
                menu: &menu,
                menu_view: menu_controller::View {
                    open: case == 2,
                    ..menu_controller::View::default()
                },
                volume: volume::View::default(),
                tray: &tray,
                info: b"R4OS unknown | Kernel unknown",
                clock: Some(b"12:34"),
                keyboard: Some(b"DE"),
                wallpaper: if case == 9 {
                    Some(Wallpaper {
                        width: 8,
                        height: 8,
                        pixels: PixelBytes::from_words(&wallpaper),
                    })
                } else {
                    None
                },
                font: a::gui_font_builtin_id,
            },
            input: Interaction {
                selected: 32,
                drag: None,
                hover: Target::None,
                pressed: Target::None,
                tray_hover: Identity::default(),
                tray_pressed: Identity::default(),
                system: None,
                time_menu: false,
                overlay,
                cursor_x: 310,
                cursor_y: 120,
                cursor_visible: true,
                recording: 0,
            },
        };
        let regions = if step > 0 { vec![changed] } else if case == 7 {
            vec![Rect::new(160, 190, 70, 80)]
        } else if case == 8 {
            vec![Rect::new(180, 190, 20, 40), Rect::new(220, 190, 20, 40)]
        } else {
            vec![Rect::new(0, 0, 640, 480)]
        };
        let mut canvas = CpuScene::new(&mut pixels, w as i32, h as i32).unwrap();
        let warm = (owner.window_reuses, owner.cache.reserved());
        let result = unsafe {
            compose(
                &mut owner,
                &OriginalColors,
                &mut canvas,
                &scene,
                core::array::from_fn::<_, 4, _>(|_| None),
                &regions,
                &mut cache,
                &mut Builtin,
                &mut NoIcons,
                &mut shapes,
                || {},
            )
        }
        .unwrap();
        assert!(result.composition.commands != 0);
        drop(canvas);
        if step == 2 || step == 3 {
            assert_eq!(owner.window_reuses, warm.0 + 1, "unchanged full window");
            assert_eq!(owner.cache.reserved(), warm.1, "resident raster reused without growing storage");
        }
        if step == 4 || step == 5 || step == 6 || step == 7 {
            assert_eq!(owner.window_reuses, warm.0, "changed, clipped or resized source");
        }
        if movement {
            let mut reference = vec![0xabcdef; w*h];
            let mut fresh = software::Owner::new(128 * 1024 * 1024).unwrap();
            let mut target = CpuScene::new(&mut reference, w as i32, h as i32).unwrap();
            unsafe { compose(&mut fresh, &OriginalColors, &mut target, &scene,
                core::array::from_fn::<_, 4, _>(|_| None), &[full], &mut Cache::new().unwrap(),
                &mut Builtin, &mut NoIcons, &mut Renderer::default(), || {}) }.unwrap();
            assert_eq!(pixels.iter().zip(&reference).position(|(a,b)| a!=b), None, "incremental scene step {step}");
            continue;
        }
        let mut hash = Blake3::new();
        hash.update(PixelBytes::from_words(&pixels).bytes());
        let actual = hash
            .finish()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<alloc::string::String>();
        assert_eq!(actual, expected, "whole scene case {case}");
        }
    }
}
#[test]
fn original_higher_opaque_window_culls_only_complete_affected_frame() {
    let mut windows = core::array::from_fn::<_, 4, _>(|_| {
        let mut w = Window::new(Kind::App, Rect::new(10, 10, 100, 100));
        w.bind_instance(1);
        w
    });
    let damage = Rect::new(20, 20, 5, 5);
    for i in 0..3 {
        assert!(covered_by_higher(&windows, i, 3, damage));
    }
    assert!(!covered_by_higher(&windows, 3, 3, damage));
    windows[1].close();
    windows[2].minimize();
    windows[3].set_normal(Rect::new(22, 10, 100, 100));
    assert!(!covered_by_higher(&windows, 0, 3, damage));
    assert!(covered_by_higher(&windows, 0, 3, Rect::new(23, 20, 2, 2)));
    windows[3].close();
    assert!(!covered_by_higher(&windows, 0, 3, damage));
    windows[1].restore();
    windows[2].restore();
    assert!(covered_by_higher(&windows, 0, 2, damage));
    assert!(covered_by_higher(&windows, 1, 2, damage));
    assert!(!covered_by_higher(&windows, 2, 2, damage));
}
