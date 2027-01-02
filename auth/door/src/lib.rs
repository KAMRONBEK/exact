#![forbid(unsafe_code)]

//! The account link (LLP 1172.009 E5, E11, E15; LLP 1172.026 §1.2): a plan that declares
//! `partition account keep-sealed` links this crate, and no other plan does (P9). It answers
//! the account sources from the committed login, fills a declared header's credential under
//! its grant in the moment the request is sent, and keeps exactly the signed-in account's
//! partition open, swapping engines at every change of login, whichever session made it.

// The integration tests' support names the crate, and its unit tests share it.
#[cfg(test)]
extern crate self as exact_auth_door;

mod account;
mod door;
mod fence;
mod headers;
mod kept_file;
mod product;
mod refresh;
mod shared;
mod sign_in;
mod streams;
mod windows;
mod work;

pub use account::{account_value, outcome_value, state_name};
pub use door::{
    AccountDoor, AccountEngine, Directories, DoorCapability, DoorConfig, Opener, Outbound, Phase,
};
pub use fence::{Engine, Fence, Fenced, FencedDirectory, FencedStore};
pub use headers::fill;
pub use product::Product;
pub use refresh::{RefreshTicket, RefreshWork, Refreshing};
pub use shared::{Committed, SharedStore, Unheld};
pub use sign_in::{Exchanged, Proof, SignInStep, SignInTicket, SignInWork};
#[cfg(feature = "account-actor")]
pub use streams::ActorRead;
#[cfg(feature = "compiled-streams")]
pub use streams::CompiledRead;
pub use streams::Unopened;
pub use windows::{Account, Asked, Engines, Many, One, Select, WindowOpener, Windows};
#[cfg(feature = "account-actor")]
pub use work::{ActorBody, ActorFetch};
pub use work::{DoorWork, Outgoing};

/// Whether the answers of a linked package belong to the device rather than to an account, so
/// that the page of a signed-out person has them too.
#[cfg(feature = "account-modules")]
pub fn answers_for_device(package: &str) -> bool {
    package == "local/@exact/login-item"
}
