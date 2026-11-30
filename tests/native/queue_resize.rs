use super::*;
use egui::{pos2, vec2, Context, Event, FullOutput, Pos2, RawInput, Rect, ViewportId};

#[test]
fn border_press_requests_a_native_resize_in_the_matching_direction() {
    use ResizeDirection::*;
    for (position, expected) in [
        (pos2(2., 100.), Some(West)),
        (pos2(318., 100.), Some(East)),
        (pos2(160., 2.), Some(North)),
        (pos2(160., 198.), Some(South)),
        (pos2(4., 4.), Some(NorthWest)),
        (pos2(316., 4.), Some(NorthEast)),
        (pos2(4., 196.), Some(SouthWest)),
        (pos2(316., 196.), Some(SouthEast)),
        (pos2(160., 20.), None),
        (pos2(310., 100.), None),
    ] {
        let ctx = Context::default();
        let frame = |events| -> FullOutput {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 200.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            show(ui);
                        });
                },
            )
        };
        frame(vec![Event::PointerMoved(position)]);
        let output = frame(vec![Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        let commands: Vec<_> = output.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .filter_map(|command| match command {
                ViewportCommand::BeginResize(direction) => Some(*direction),
                _ => None,
            })
            .collect();
        assert_eq!(commands.as_slice(), expected.as_slice(), "{position:?}");
    }
}
