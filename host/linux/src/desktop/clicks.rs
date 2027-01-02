//! Keeps a quick click on X11.
use gtk4::{
    gdk::{EventType, ModifierType as M},
    glib::Propagation::{Proceed, Stop},
    prelude::*,
    EventControllerLegacy, PropagationPhase, Window,
};
use std::cell::Cell;

/// Hide the motions that GTK makes up during a press and that have no button.
///
/// After a layout, `gdk_surface_ensure_motion` makes up a motion with the buttons that the display
/// has down at that time. When the button is up again but GTK has yet to hear of the release, such
/// a motion ends the gesture of the press (`gtk_gesture_single_handle_event`), and the click is
/// lost. Wayland gives GTK the buttons in the order of the events.
pub(super) fn keep(window: &Window) {
    if !WidgetExt::display(window).backend().is_x11() {
        return;
    }
    let buttons =
        M::BUTTON1_MASK | M::BUTTON2_MASK | M::BUTTON3_MASK | M::BUTTON4_MASK | M::BUTTON5_MASK;
    let pressed = Cell::new(false);
    let events = EventControllerLegacy::new();
    events.set_propagation_phase(PropagationPhase::Capture);
    events.connect_event(move |events, event| {
        match event.event_type() {
            EventType::ButtonPress => {
                pressed.set(true);
                // GTK asks the controller that was added last first, and the gestures of the window
                // can have come after this one.
                if let Some(window) = events.widget() {
                    window.remove_controller(events);
                    window.add_controller(events.clone());
                }
            }
            EventType::ButtonRelease | EventType::GrabBroken => pressed.set(false),
            EventType::MotionNotify if !event.modifier_state().intersects(buttons) => {
                // A motion of the pointer has a time.
                if event.time() != 0 {
                    pressed.set(false);
                } else if pressed.get() {
                    return Stop;
                }
            }
            _ => {}
        }
        Proceed
    });
    window.add_controller(events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{
        entry::new_window,
        focus::{give, xdotool},
    };
    use gtk4::glib;
    use std::{process::Command, rc::Rc, time::Duration};

    async fn until(what: &str, ready: impl Fn() -> bool) {
        for _ in 0..1000 {
            if ready() {
                return;
            }
            glib::timeout_future(Duration::from_millis(5)).await;
        }
        panic!("no sign that {what}");
    }

    #[gtk4::test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_click_counts_when_the_button_is_up_before_gtk_hears_of_it() {
        let window = new_window("Quick click");
        let button = gtk4::Button::with_label("Press");
        window.set_child(Some(&button));
        window.present();
        glib::MainContext::default().block_on(async {
            give(&window).await.unwrap();
            let clicks = Rc::new(Cell::new(0));
            let count = clicks.clone();
            button.connect_clicked(move |_| count.set(count.get() + 1));
            // The page adds such a gesture to the window for the presses that it hears early.
            let early = gtk4::GestureDrag::new();
            early.set_propagation_phase(PropagationPhase::Capture);
            let cancels = Rc::new(Cell::new(0));
            let count = cancels.clone();
            early.connect_cancel(move |_, _| count.set(count.get() + 1));
            window.add_controller(early);
            let down = |button: &gtk4::Button| {
                let flags = button.state_flags();
                flags.contains(gtk4::StateFlags::ACTIVE)
            };
            let title = window.title().unwrap();
            let find = ["search", "--onlyvisible", "--name", &title];
            let at = ["mousemove", "--window", "%1"];
            for x in ["200", "201"] {
                xdotool(&[&find[..], &at, &[x, "200"]].concat()).await;
            }
            until("the pointer is over the button", || {
                let flags = button.state_flags();
                flags.contains(gtk4::StateFlags::PRELIGHT)
            })
            .await;
            xdotool(&["mousedown", "1"]).await;
            until("the button is down", || down(&button)).await;
            // The layout of this frame asks for a motion, which GTK makes up before it reads the
            // release.
            let clock = window.frame_clock().unwrap();
            let lifted = Rc::new(Cell::new(false));
            let lift = lifted.clone();
            let handler = clock.connect_after_paint(move |clock| {
                if !lift.replace(true) {
                    let up = Command::new("xdotool").args(["mouseup", "1"]).status();
                    assert!(up.unwrap().success());
                    // A flush holds the events back until they resume, and this frame can have had
                    // one already.
                    for phase in ["resume-events", "flush-events", "resume-events"] {
                        clock.emit_by_name::<()>(phase, &[]);
                    }
                }
            });
            button.queue_allocate();
            until("the button is up", || lifted.get() && !down(&button)).await;
            clock.disconnect(handler);
            assert_eq!((clicks.get(), cancels.get()), (1, 0));
        });
        window.destroy();
    }
}
