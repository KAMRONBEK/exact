//! The readers that a product links beside its generated style cases.

macro_rules! readers {
    ($($reader:ident $name:literal,)*) => {
        /// A build record lists the names its linker knew. A record without a name cannot tell
        /// whether the build has that reader, so each new reader needs a name here.
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub enum StyleReader { $($reader,)* }

        impl StyleReader {
            pub const NAMES: &'static [&'static str] = &[$($name,)*];

            pub fn name(self) -> &'static str {
                Self::NAMES[self as usize]
            }
        }
    };
}

readers! {
    AccentRole "accent role",
    BlockChoices "block choices",
    ComputedFilterRow "computed filter row",
    DisplayComponentScope "display component scope",
    DisplayScope "display scope",
    DisplayToggle "display toggle",
    FilterChoices "filter choices",
    FilterComponents "filter components",
    FilterRow "filter row",
    FilterScope "filter scope",
    GridComponentScope "grid component scope",
    // The expression evaluator selects this reader even without a call in the shipped styles.
    GuardCalls "style guard calls",
    IndirectFilter "indirect filter",
    OpenMode "open mode",
    OptionalDisplay "optional display",
    OptionalScheme "optional scheme",
    PhotoRotation "photo rotation",
    PositionChoices "position choices",
    PressedChildren "pressed children",
    RectangleEdge "rectangle edge",
    RootPaint "root paint",
    RotationChoices "rotation choices",
    RotationGuard "rotation guard",
    ScaleOrigin "scale origin",
}
