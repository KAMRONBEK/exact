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
    match c.role {
        Role::Button if !c.presses_itself() => None,
        Role::Checkbox | Role::Switch if !toggles(c) => None,
        Role::Searchbox if c.kind == Kind::Field && !c.multiline => Some(Ar::SearchBox),
        Role::Meter if c.kind == Kind::Progress && c.state & state::VALUED != 0 => Some(Ar::Meter),
        Role::Treeitem | Role::Option | Role::Row | Role::Gridcell => structure(c.role),
        role => widget(role).or_else(|| {
            let holds = matches!(c.kind, Kind::Box | Kind::Text | Kind::Scroll);
            structure(role).filter(|_| holds)
        }),
    }
}

fn widget(role: Role) -> Option<Ar> {
    Some(match role {
        Role::Button => Ar::Button,
        Role::Checkbox => Ar::Checkbox,
        Role::Switch => Ar::Switch,
        Role::Tab => Ar::Tab,
        Role::Menuitem => Ar::MenuItem,
        Role::Menuitemcheckbox => Ar::MenuItemCheckbox,
        Role::Menuitemradio => Ar::MenuItemRadio,
        Role::Radio => Ar::Radio,
        Role::Link => Ar::Link,
        _ => return None,
    })
}

/// The role of a text with a press.
pub(super) fn pressed_role(role: Role) -> Option<Ar> {
    widget(role).or_else(|| structure(role))
}

/// Say whether a control is selected, checked or pressed. `said` notes the last of these, which
/// only a toggle has.
pub(super) fn say_on(w: &Widget, role: Role, state: u32, toggle: bool, said: &mut bool) {
    let on = |bit| state & bit != 0;
    let tri = |on| if on { Tri::True } else { Tri::False };
    let selected = on(state::SELECTED);
    match role {
        Role::Tab | Role::Treeitem | Role::Option => {
            w.update_state(&[State::Selected(Some(selected))])
        }
        Role::Row | Role::Gridcell if selected => w.update_state(&[State::Selected(Some(true))]),
        Role::Row | Role::Gridcell => w.reset_state(gtk4::AccessibleState::Selected),
        Role::Radio
        | Role::Menuitemradio
        | Role::Menuitemcheckbox
        | Role::Checkbox
        | Role::Switch => w.update_state(&[State::Checked(tri(on(state::CHECKED)))]),
        _ if toggle || on(state::PRESSED) => {
            *said = true;
            w.update_state(&[State::Pressed(tri(on(state::PRESSED)))]);
        }
        _ if *said => {
            // An unpressed toggle still has a state. An ordinary button has none.
            w.reset_state(gtk4::AccessibleState::Pressed);
            *said = false;
        }
        _ => {}
    }
}
