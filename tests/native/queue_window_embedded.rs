use super::*;

#[test]
fn embedded_queue_unpins_where_it_was_dragged_and_still_dismisses() {
    let mut ui = Harness::new();
    ui.click("播放队列");
    ui.click("固定播放队列");
    ui.frame(vec![]);
    ui.frame(vec![]);
    let bounds = |view: &QueueView| match view {
        QueueView::Window(window) => window.embedded_rect.unwrap(),
        _ => panic!("Missing embedded queue window"),
    };
    let start = bounds(&ui.view);
    ui.snapshot.queue = vec![serde_json::from_value(
        serde_json::json!({"id":"first","title":"Track","artists":[]}),
    )
    .unwrap()]
    .into();
    ui.frame(vec![]);
    let p = start.left_top() + egui::vec2(180., 21.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    ui.frame(vec![Event::PointerMoved(p), button(p, true)]);
    let dropped = p - egui::vec2(79., 63.);
    ui.frame(vec![Event::PointerMoved(dropped)]);
    ui.frame(vec![]);
    ui.frame(vec![button(dropped, false)]);
    let placed = bounds(&ui.view);
    assert!(start.min.distance(placed.min) > 20.);
    ui.click("取消固定播放队列");
    ui.frame(vec![]);
    assert!(matches!(&ui.view, QueueView::Window(w) if !w.pinned));
    assert_eq!(bounds(&ui.view), placed);
    let song = placed.min + egui::vec2(25., 80.);
    ui.frame(vec![Event::PointerMoved(song), button(song, true)]);
    ui.frame(vec![button(song, false)]);
    assert!(matches!(
        ui.command,
        Some(PlayerCommand::Select { index: 0 })
    ));
    assert!(matches!(&ui.view,QueueView::Window(w) if !w.pinned));
    let outside = egui::pos2(2., 2.);
    ui.frame(vec![Event::PointerMoved(outside), button(outside, true)]);
    assert!(matches!(ui.view, QueueView::Hidden));
}
