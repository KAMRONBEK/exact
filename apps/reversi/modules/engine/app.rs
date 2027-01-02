use exact_app::{blocking, Error};
use exact_types::{Game, Level, PlaceOptions, ReplyOptions, Turn};
use std::sync::{Arc, Mutex};

exact_app::export!(Provider: place, reply);

use reversi_engine::{Board, Engine};

/// The engine stays between calls, with the positions that it remembers.
#[derive(Default)]
pub struct Provider {
    engine: Arc<Mutex<Engine>>,
}

impl Provider {
    async fn place(&self, args: PlaceOptions) -> Result<Game, Error> {
        let board = read(&args.board)?;
        let square = args.square as u32;
        if square > 63 || board.moves() >> square & 1 == 0 {
            return Err(Error::code("square", "this square is not open"));
        }
        Ok(game(board.play(square).pass(), square, false))
    }

    async fn reply(&self, args: ReplyOptions) -> Result<Game, Error> {
        let board = read(&args.board)?;
        // A number of positions gives the same game on a slow device as on a fast one.
        let (depth, limit) = match args.level {
            Level::Easy => (1, 10_000),
            Level::Medium => (4, 100_000),
            Level::Hard => (60, 1_000_000),
        };
        // Dropping the waiting future cancels a search still running on a worker.
        let search = Arc::new(());
        let cancelled = Arc::downgrade(&search);
        let engine = self.engine.clone();
        let found = blocking(move || {
            engine
                .lock()
                .unwrap()
                .best(board.pass(), depth, limit, &|| {
                    cancelled.strong_count() == 0
                })
        })
        .await?
        .ok_or_else(|| Error::code("move", "the engine has no move"))?;
        Ok(Game {
            depth: found.depth.into(),
            positions: found.positions as f64,
            ..game(board.pass().play(found.square), found.square, true)
        })
    }
}

/// `x` is a disc of the person and `o` one of the engine. The person is the player to move.
fn read(text: &str) -> Result<Board, Error> {
    let set = |disc| {
        let bits = text.bytes().enumerate().filter(|(_, byte)| *byte == disc);
        bits.fold(0, |set, (square, _)| set | 1_u64 << square)
    };
    if text.len() != 64 {
        return Err(Error::code("board", "a board has 64 squares"));
    }
    Ok(Board {
        own: set(b'x'),
        other: set(b'o'),
    })
}

/// The game after a move to `last`. A player without a move is passed over.
fn game(board: Board, last: u32, engine_moved: bool) -> Game {
    let (yours, engines) = (board.moves(), board.pass().moves());
    let turn = match (yours != 0, engines != 0) {
        (false, false) => Turn::Over,
        (true, false) => Turn::You,
        (false, true) => Turn::Engine,
        (true, true) if engine_moved => Turn::You,
        (true, true) => Turn::Engine,
    };
    let open = if matches!(turn, Turn::You) { yours } else { 0 };
    let square = |square: u32| match () {
        _ if board.own >> square & 1 != 0 => 'x',
        _ if board.other >> square & 1 != 0 => 'o',
        _ if open >> square & 1 != 0 => '+',
        _ => '.',
    };
    Game {
        board: (0..64).map(square).collect(),
        turn,
        last: last.into(),
        depth: 0.0,
        positions: 0.0,
    }
}
