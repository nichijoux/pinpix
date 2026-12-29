use pinpix::{
    export::{Preview, Source},
    native::dialog::Dialog,
    task::Jobs,
};
use std::{sync::Arc, time::Duration};
use windows::Win32::Foundation::HWND;
#[test]
fn idle_preview_wakes_and_releases_original_on_shutdown() {
    let image = Arc::new(image::RgbaImage::new(960, 540));
    let weak = Arc::downgrade(&image);
    let jobs = Jobs::default();
    let (sender, rx) = Preview::tracked(Source::new(image, &[]), &jobs).unwrap();
    assert!(!jobs.idle());
    std::thread::sleep(Duration::from_millis(20));
    jobs.close();
    jobs.wait();
    assert!(rx.recv_blocking().is_err());
    assert!(weak.upgrade().is_none());
    drop(sender);
}
#[test]
fn no_shell_dialog_can_start_after_exit() {
    let jobs = Jobs::default();
    jobs.close();
    let dialog = Dialog::save("isolated".into(), ".".into(), "fixture.png".into(), "png");
    let events = dialog.show_tracked(HWND::default(), &jobs);
    assert!(events.recv_blocking().unwrap().unwrap().is_none());
    jobs.wait();
    assert!(jobs.idle());
}
