use super::Model;
use crate::{
    render::geometry::Rect,
    windows::window::{Kind, Window},
};
#[test]
fn reserved_generation_cannot_be_replaced_or_released_by_an_old_completion() {
    let mut model = Model::default();
    assert!(model.reserve_launch(1, 41));
    assert!(!model.free(1));
    assert!(!model.reserve_launch(1, 42));
    assert!(!model.release_launch(1, 42));
    assert!(model.cancel_launch(1));
    assert!(model.launch_cancelled(1));
    assert!(!model.free(1)); // Stop is not a real join/handle-release receipt.
    assert!(model.release_launch(1, 41));
    assert!(model.reserve_launch(1, 42));
    assert!(!model.release_launch(1, 41));
    assert!(!model.launch_cancelled(1));
    assert!(!model.free(1));
    assert!(model.release_launch(1, 42));
    assert!(model.free(1));
}
#[test]
fn cancellation_is_slot_local_and_invalid_admission_cannot_poison_capacity() {
    let mut model = Model::default();
    assert!(!model.reserve_launch(0, 0));
    assert!(!model.reserve_launch(4, 10));
    for i in 0..4 {
        assert!(model.reserve_launch(i, i as u64 + 1));
    }
    assert_eq!(model.pending_launches(), 4);
    assert!(model.cancel_launch(2));
    assert!(!model.launch_cancelled(1));
    assert!(model.release_launch(2, 3));
    assert_eq!(model.pending_launches(), 3);
    assert!(!model.cancel_launch(2));
    assert!(!model.release_launch(1, 3));
    assert!(!model.free(1));
}
#[test]
fn starting_window_has_no_process_and_binding_clears_only_its_start_marker() {
    let mut window = Window::new(Kind::App, Rect::new(100, 80, 320, 200));
    window.begin_launch(c"Starting calculator", None);
    assert!(window.starting());
    assert_eq!(window.instance_id(), 0);
    window.minimize();
    window.bind_console(71, c"Console");
    assert!(!window.starting());
    assert_eq!(window.instance_id(), 71);
    assert_eq!(window.kind(), Kind::Terminal);
    window.unbind_instance();
    assert!(!window.starting());
    assert_eq!(window.instance_id(), 0);
}

#[test]
fn control_center_opening_size_is_scoped_to_a_new_window() {
    use crate::hosted::launch;
    for path in [
        br"C:\R4OS\SOFTWARE\DESKTOP\CTRLCTR.R4X".as_slice(),
        b"/r4os/software/desktop/ctrlctr.r4x",
        b"ctrlctr.r4x",
    ] {
        assert_eq!(launch::preferred_frame(&launch::path(path).unwrap()), Some((789, 612)));
    }
    for path in [br"C:\TEMP\CTRLCTR.R4X".as_slice(), b"EXPLORER.R4X"] {
        assert_eq!(launch::preferred_frame(&launch::path(path).unwrap()), None);
    }

    let slot = Rect::new(80, 60, 430, 240);
    let area = Rect::new(0, 0, 1280, 688);
    let initial = Rect::new(80, 60, 789, 612);
    let mut window = Window::new(Kind::App, slot);
    window.toggle_maximize_in(area);
    window.close();
    window.begin_launch(c"Control Center", Some(initial));
    assert_eq!(window.geometry(), initial);
    assert!(!window.maximized());
    window.bind_app(73, c"Control Center");
    assert_eq!(window.geometry(), initial);
    window.set_normal(slot);
    window.minimize();
    window.restore();
    assert_eq!(window.geometry(), slot);

    let small = Rect::new(-640, 0, 640, 448);
    window.reconfigure(|r| r.clamp_inside(small), |_| (small, small));
    window.close();
    window.begin_launch(c"Explorer", None);
    assert!(window.maximized());
    assert_eq!(window.geometry(), small);
    window.toggle_maximize_in(small);
    assert_eq!(window.geometry(), slot.clamp_inside(small));
}
