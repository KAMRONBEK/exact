//! Key names as the desktop hosts read them from winit.

/// The DOM's name for a key that winit names `name`, the `Debug` name of
/// its `KeyCode` or `NamedKey`. winit calls the Windows key and Command
/// `Super` (`SuperLeft`, `SuperRight`) on every platform; UI Events calls
/// it `Meta` in both [`key`](https://www.w3.org/TR/uievents-key/#key-Meta)
/// and [`code`](https://www.w3.org/TR/uievents-code/#code-MetaLeft), as the
/// agent and the Apple and web hosts do. Every other name is returned as is.
pub fn from_winit(name: &str) -> &str {
    match name {
        "Super" => "Meta",
        "SuperLeft" => "MetaLeft",
        "SuperRight" => "MetaRight",
        name => name,
    }
}

#[cfg(test)]
mod tests {
    use super::from_winit;

    #[test]
    fn the_windows_key_and_command_are_meta() {
        assert_eq!(from_winit("Super"), "Meta");
        assert_eq!(from_winit("SuperLeft"), "MetaLeft");
        assert_eq!(from_winit("SuperRight"), "MetaRight");
        assert_eq!(from_winit("Enter"), "Enter");
        assert_eq!(from_winit("Meta"), "Meta");
    }
}
