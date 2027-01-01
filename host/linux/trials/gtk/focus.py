"""Give an X11 window the keyboard."""
import time

from Xlib import X, display, error


def give_focus(window, timeout=20):
    """Return once `window` has the keyboard.

    The server refuses a window that it does not show yet, and a window that closes can move the
    focus after the request. So ask until the server names the window.
    """
    connection = display.Display()
    try:
        # A search of xdotool can print several windows, and xdotool takes the first.
        target = connection.create_resource_object("window", int(str(window).split()[0]))
        end = time.monotonic() + timeout
        while True:
            # The server answers 0 for no window and 1 for the one under the pointer.
            holder = connection.get_input_focus().focus
            # Under a window manager GTK gives the focus to a child of its window.
            if holder == target or holder in target.query_tree().children:
                return
            shown = target.get_attributes().map_state == X.IsViewable
            if time.monotonic() >= end:
                raise AssertionError(
                    f"window {target.id} has no keyboard after {timeout} s: "
                    f"it is {'' if shown else 'not '}viewable, and {holder} has the focus")
            if shown:
                refused = error.CatchError(error.BadMatch)
                target.set_input_focus(X.RevertToParent, X.CurrentTime, onerror=refused)
                connection.sync()
            time.sleep(0.05)
    finally:
        connection.close()
