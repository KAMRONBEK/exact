//! A control's role, as GTK and the portable presenter name it.
use super::*;
use accesskit::Role as Ak;

/// How each presenter names the roles that say how a box's contents belong together.
pub(in crate::desktop) fn structures(role: Role) -> Option<(Ar, Ak)> {
    Some(match role {
        Role::Alert => (Ar::Alert, Ak::Alert),
        Role::Alertdialog => (Ar::AlertDialog, Ak::AlertDialog),
        Role::Application => (Ar::Application, Ak::Application),
        Role::Article => (Ar::Article, Ak::Article),
        Role::Banner => (Ar::Banner, Ak::Banner),
        Role::Blockquote => (Ar::BlockQuote, Ak::Blockquote),
        Role::Caption => (Ar::Caption, Ak::Caption),
        Role::Cell => (Ar::Cell, Ak::Cell),
        Role::Columnheader => (Ar::ColumnHeader, Ak::ColumnHeader),
        Role::Comment => (Ar::Comment, Ak::Comment),
        Role::Dialog => (Ar::Dialog, Ak::Dialog),
        Role::Document => (Ar::Document, Ak::Document),
        Role::Feed => (Ar::Feed, Ak::Feed),
        Role::Form => (Ar::Form, Ak::Form),
        Role::Grid => (Ar::Grid, Ak::Grid),
        Role::Gridcell => (Ar::GridCell, Ak::GridCell),
        Role::Group => (Ar::Group, Ak::Group),
        Role::Heading => (Ar::Heading, Ak::Heading),
        Role::List => (Ar::List, Ak::List),
        Role::Listbox => (Ar::ListBox, Ak::ListBox),
        Role::Listitem => (Ar::ListItem, Ak::ListItem),
        Role::Log => (Ar::Log, Ak::Log),
        Role::Main => (Ar::Main, Ak::Main),
        Role::Marquee => (Ar::Marquee, Ak::Marquee),
        Role::Math => (Ar::Math, Ak::Math),
        Role::Menu => (Ar::Menu, Ak::Menu),
        Role::Menubar => (Ar::MenuBar, Ak::MenuBar),
        Role::Navigation => (Ar::Navigation, Ak::Navigation),
        Role::Note => (Ar::Note, Ak::Note),
        Role::Option => (Ar::Option, Ak::ListBoxOption),
        Role::Paragraph => (Ar::Paragraph, Ak::Paragraph),
        Role::Radiogroup => (Ar::RadioGroup, Ak::RadioGroup),
        Role::Row => (Ar::Row, Ak::Row),
        Role::Rowgroup => (Ar::RowGroup, Ak::RowGroup),
        Role::Rowheader => (Ar::RowHeader, Ak::RowHeader),
        Role::Search => (Ar::Search, Ak::Search),
        Role::Separator => (Ar::Separator, Ak::Splitter),
        Role::Status => (Ar::Status, Ak::Status),
        Role::Table => (Ar::Table, Ak::Table),
        Role::Tablist => (Ar::TabList, Ak::TabList),
        Role::Tabpanel => (Ar::TabPanel, Ak::TabPanel),
        Role::Time => (Ar::Time, Ak::Time),
        Role::Timer => (Ar::Timer, Ak::Timer),
        Role::Toolbar => (Ar::Toolbar, Ak::Toolbar),
        Role::Tooltip => (Ar::Tooltip, Ak::Tooltip),
        Role::Tree => (Ar::Tree, Ak::Tree),
        Role::Treegrid => (Ar::TreeGrid, Ak::TreeGrid),
        Role::Treeitem => (Ar::TreeItem, Ak::TreeItem),
        Role::Complementary => (Ar::Group, Ak::Complementary),
        Role::Contentinfo => (Ar::Group, Ak::ContentInfo),
        Role::Region => (Ar::Group, Ak::Region),
        _ => return None,
    })
}

pub(in crate::desktop) fn structure(role: Role) -> Option<Ar> {
    match role {
        Role::Code | Role::Searchbox | Role::Meter => Some(Ar::Group),
        Role::Spinbutton => Some(Ar::SpinButton),
        role => structures(role).map(|(role, _)| role),
    }
}

/// Whether the app draws this checkbox or switch itself, so nothing but its state says that it is on.
pub(super) fn toggles(c: &Control) -> bool {
    matches!(c.kind, Kind::Button | Kind::Pressable) || c.presses_itself()
}

pub(super) fn standalone_image(c: &Control) -> bool {
    (c.graphic.is_some() || c.photo.is_some()) && !matches!(c.kind, Kind::Pressable | Kind::Button)
}

pub(super) fn role(c: &Control) -> Option<Ar> {
    #[cfg(feature = "surfaces")]
    if let Some(drawn) = &c.drawn {
        return Some(if drawn.holds { Ar::Group } else { Ar::Img });
    }
    if c.kind == Kind::Video {
        return Some(Ar::Img);
    }
    #[cfg(feature = "canvas-trial")]
    if c.kind == Kind::Canvas {
        return Some(Ar::Group);
    }
    if standalone_image(c) {
        return Some(Ar::Img);
    }
    Some(match c.role {
        Role::Button if c.presses_itself() => Ar::Button,
        Role::Checkbox if toggles(c) => Ar::Checkbox,
        Role::Switch if toggles(c) => Ar::Switch,
        Role::Tab => Ar::Tab,
        Role::Menuitem => Ar::MenuItem,
        Role::Menuitemcheckbox => Ar::MenuItemCheckbox,
        Role::Menuitemradio => Ar::MenuItemRadio,
        Role::Radio => Ar::Radio,
        Role::Link => Ar::Link,
        Role::Searchbox if c.kind == Kind::Field && !c.multiline => Ar::SearchBox,
        Role::Meter if c.kind == Kind::Progress && c.state & state::VALUED != 0 => Ar::Meter,
        Role::Treeitem | Role::Option | Role::Row | Role::Gridcell => return structure(c.role),
        role if matches!(c.kind, Kind::Box | Kind::Text | Kind::Scroll) => return structure(role),
        _ => return None,
    })
}
