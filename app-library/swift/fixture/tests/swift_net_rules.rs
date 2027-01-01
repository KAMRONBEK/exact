//! `app.swift` follows the rules of `app-library/fixtures/net_rules.rs`.
#![cfg(exact_swift_fixture)]

use exact_library_abi as abi;
use exact_library_carrier::Library;
use exact_library_swift_fixture::exact_library_careless_swift;

#[path = "../../../fixtures/net_rules.rs"]
mod net_rules;

fn library() -> Library {
    unsafe { Library::new(exact_library_careless_swift(&abi::Platform::NONE)) }.unwrap()
}

net_rules::net_rules!(library:
    open_socket_outlives_its_call
    connecting_socket_closes_with_its_call
    two_tasks_read_one_socket
    two_tasks_read_one_reply
    stopped_read_leaves_the_reply_open
    time_limit_loses_no_bytes
    reply_that_ends_first_ends_the_upload
    closed_upload_ends_a_waiting_send
    package_bytes_travel_beside_the_value
    package_events_wait_for_a_reader
    stopped_event_read_still_unsubscribes
    errors_have_the_same_codes
);
