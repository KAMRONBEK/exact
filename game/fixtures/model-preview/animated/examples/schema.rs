//! The shapes the page build reads, and the seed `page.mjs` states.
use exact_game_animated_preview::{Preview, COMMANDS, PLAY};

fn main() {
    exact_game_web::schema::Bridge::new(&[])
        .message_in(PLAY)
        .message_in(COMMANDS)
        .print::<Preview>(1);
}
