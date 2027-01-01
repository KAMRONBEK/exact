//! What the windows of this crate link from the engine.
use super::*;

pub(crate) const fn forms<C: Sources>() -> bool {
    #[cfg(feature = "forms")]
    {
        C::FORMS
    }
    #[cfg(not(feature = "forms"))]
    {
        false
    }
}

#[cfg(feature = "pointers")]
pub(crate) const fn cursor_columns(base: Links) -> exact_core_plan::ColumnLink {
    exact_core_plan::ColumnLink {
        windows_cursor: true,
        ..base.columns.unwrap().with_visibility()
    }
}

pub(crate) const LINKS: Links = Links {
    #[cfg(feature = "pointers")]
    columns: Some(&cursor_columns(exact_core_link::dynamic(
        StyleColumn::Neutral,
    ))),
    data: None,
    fetches: None,
    ..exact_core_link::dynamic(StyleColumn::Neutral)
};

pub(crate) const fn window_tables<C: Sources>(tables: NativeTables) -> NativeTables {
    #[cfg(feature = "share")]
    let tables = tables.with_share_panel();
    #[cfg(feature = "sounds")]
    let tables = tables.with_sounds();
    tables
        .with_windows_display(forms::<C>())
        .with_uniform_renderer(cfg!(feature = "uniform"))
}

#[cfg(any(
    feature = "range-text",
    feature = "text-export",
    feature = "before-unload"
))]
pub(crate) const fn display_tables<C: Sources>() -> NativeTables {
    #[cfg(any(feature = "artwork", feature = "surfaces"))]
    let window = *exact_core_link::dynamic_desktop(StyleColumn::Neutral)
        .native
        .unwrap();
    #[cfg(not(any(feature = "artwork", feature = "surfaces")))]
    let window = NativeTables::DYNAMIC;
    let tables = window_tables::<C>(window);
    #[cfg(feature = "before-unload")]
    let tables = tables.with_before_unload();
    #[cfg(feature = "range-text")]
    let tables = tables.with_range_text();
    tables
}

#[cfg(feature = "player")]
pub(crate) const fn media_tables<C: Sources>(tables: NativeTables) -> NativeTables {
    #[cfg(feature = "before-unload")]
    let tables = tables.with_before_unload();
    #[cfg(feature = "video-feed")]
    let tables = if C::DATA {
        tables.with_video_cuts()
    } else {
        tables
    };
    let tables = window_tables::<C>(tables)
        .with_pointer_events()
        .with_media_time(C::MEDIA_TIME)
        .with_media_seek(C::MEDIA_SEEK)
        .with_media_rate(C::MEDIA_RATE)
        .with_media_volume(C::MEDIA_VOLUME);
    if C::TEXT_EXPORT {
        tables.with_text_export()
    } else {
        tables
    }
}
