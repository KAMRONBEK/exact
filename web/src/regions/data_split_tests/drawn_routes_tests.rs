//! The module each route draws its views from.
use super::*;

/// A route drawn by two separate branches draws both from its module: neither is in what a
/// cold `/` fetches. A seed that moves only one arm a route selects is refused.
#[test]
fn a_route_draws_every_branch_from_its_module() {
    let markers = ["First item view", "Second item view"];
    let (cold, modules) = cold_home(READ, Default::default());
    for marker in markers {
        assert!(!cold.contains(marker), "a cold / fetches {marker:?}");
        assert!(
            modules["item"].contains(marker),
            "the item module draws {marker:?}"
        );
    }
    let seeded = PublicationWork {
        one_data_arm: true,
        ..Default::default()
    };
    let (cold, _) = cold_home(READ, seeded);
    assert!(
        markers.iter().any(|marker| cold.contains(marker)),
        "the seed that moves one arm was not refused"
    );
}

/// In a stack view the compiler gives a `notfound` screen, each authored branch stands in the
/// `else` of that screen and reads its entry one frame out (LLP 1116.009 D2). Both branches
/// of the item route still draw from its module, and neither is in what a cold `/` fetches. A
/// seed that reads the entry only from the `each` the branch stands in is refused.
#[test]
fn a_stack_route_behind_the_written_notfound_draws_from_its_module() {
    let markers = ["First stack item view", "Second stack item view"];
    let (cold, modules) = cold_home(STACK_ROUTES, Default::default());
    for marker in markers {
        assert!(!cold.contains(marker), "a cold / fetches {marker:?}");
        assert!(
            modules["item"].contains(marker),
            "the item module draws {marker:?}"
        );
    }
    let seeded = PublicationWork {
        item_frame_zero: true,
        ..Default::default()
    };
    let (cold, _) = cold_home(STACK_ROUTES, seeded);
    assert!(
        markers.iter().all(|marker| cold.contains(marker)),
        "the seed that reads the entry at frame zero was not refused"
    );
}

/// The home view's branch on `query == "about"` compares a query with a route's name and
/// selects no route: it stays in what every document fetches, and no route module holds it.
/// A seed that takes every comparison with a route's name for a selector is refused.
#[test]
fn a_query_compared_with_a_route_name_selects_no_route() {
    let marker = "Asked about: the query names a route";
    let (cold, modules) = cold_home(READ, Default::default());
    assert!(cold.contains(marker), "a cold / lacks the query's branch");
    for (route, module) in &modules {
        assert!(
            !module.contains(marker),
            "the {route} module holds the query's branch"
        );
    }
    let seeded = PublicationWork {
        any_route_test: true,
        ..Default::default()
    };
    let (_, modules) = cold_home(READ, seeded);
    assert!(
        modules["about"].contains(marker),
        "the seed that takes any comparison for a selector was not refused"
    );
}
