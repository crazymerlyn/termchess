use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::uci::UciMove;
use shakmaty::Board;
use shakmaty::Chess;
use shakmaty::File;
use shakmaty::Piece;
use shakmaty::Position;
use shakmaty::Rank;
use shakmaty::Role;
use shakmaty::Square;
use uci::Engine;

use std::io::{stdin, stdout, Write};
use std::str::FromStr;

fn normalize_san(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("o-o") {
        return "O-O".to_string();
    }
    if trimmed.eq_ignore_ascii_case("o-o-o") {
        return "O-O-O".to_string();
    }
    let mut chars: Vec<char> = trimmed.chars().collect();
    if let Some(first) = chars.first_mut() {
        match first {
            'n' | 'r' | 'q' | 'k' => *first = first.to_ascii_uppercase(),
            _ => {}
        }
    }
    for i in 0..chars.len().saturating_sub(1) {
        if chars[i] == '=' {
            chars[i + 1] = chars[i + 1].to_ascii_uppercase();
            break;
        }
    }
    chars.into_iter().collect()
}

fn parse_move(s: &str, game: &Chess) -> Option<shakmaty::Move> {
    UciMove::from_ascii(s.trim().as_bytes())
        .ok()?
        .to_move(game)
        .ok()
}

fn piece_to_char(p: Piece) -> String {
    let ch = p.color.fold_wb(
        match p.role {
            Role::Pawn => '♙',
            Role::Knight => '♘',
            Role::Bishop => '♗',
            Role::Rook => '♖',
            Role::Queen => '♕',
            Role::King => '♔',
        },
        match p.role {
            Role::Pawn => '♟',
            Role::Knight => '♞',
            Role::Bishop => '♝',
            Role::Rook => '♜',
            Role::Queen => '♛',
            Role::King => '♚',
        },
    );
    if p.color.is_white() {
        format!("\x1b[97m{}", ch)
    } else {
        format!("\x1b[31m{}", ch)
    }
}

fn board_fen(game: &Chess) -> String {
    Fen::from_position(game, shakmaty::EnPassantMode::Always).to_string()
}

fn repetition_key(game: &Chess) -> String {
    let fen = Fen::from_position(game, shakmaty::EnPassantMode::Legal).to_string();
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

fn apply_move(
    game: &mut Chess,
    mov: &shakmaty::Move,
    halfmove_clock: &mut u32,
    moves: &mut Vec<String>,
    positions: &mut Vec<String>,
    game_states: &mut Vec<Chess>,
    clock_history: &mut Vec<u32>,
) -> Result<(), String> {
    let san_str = San::from_move(game, *mov).to_string();
    let is_pawn = mov.role() == Role::Pawn;
    let is_capture = mov.is_capture();
    match game.clone().play(*mov) {
        Err(_) => return Err("Internal error: failed to play move".to_string()),
        Ok(new_game) => *game = new_game,
    }
    if is_pawn || is_capture {
        *halfmove_clock = 0;
    } else {
        *halfmove_clock += 1;
    }
    moves.push(san_str);
    positions.push(repetition_key(game));
    game_states.push(game.clone());
    clock_history.push(*halfmove_clock);
    Ok(())
}

fn play_engine_move(
    engine: &Engine,
    game: &mut Chess,
    halfmove_clock: &mut u32,
    moves: &mut Vec<String>,
    positions: &mut Vec<String>,
    game_states: &mut Vec<Chess>,
    clock_history: &mut Vec<u32>,
) -> Result<shakmaty::Move, String> {
    let fen = board_fen(game);
    engine.set_position(&fen).map_err(|_| "Engine error: failed to set position".to_string())?;
    let engine_move_str = engine.bestmove().map_err(|_| "Engine error: failed to get best move".to_string())?;
    let engine_move = parse_move(&engine_move_str, game)
        .ok_or_else(|| format!("Engine error: illegal move {}", engine_move_str))?;
    apply_move(game, &engine_move, halfmove_clock, moves, positions, game_states, clock_history)
        .map_err(|_| format!("Engine error: could not play {}", engine_move_str))?;
    Ok(engine_move)
}

fn check_draw(positions: &[String], halfmove_clock: u32) -> Option<String> {
    if halfmove_clock >= 100 {
        return Some("Draw by 50-move rule".to_string());
    }
    if let Some(last) = positions.last() {
        if positions.iter().filter(|p| *p == last).count() >= 3 {
            return Some("Draw by threefold repetition".to_string());
        }
    }
    None
}

fn turn_status(game: &Chess) -> String {
    let side = if game.turn().is_white() { "White" } else { "Black" };
    format!("{} to move:", side)
}

fn generate_pgn(moves: &[String], player_white: bool, result: &str) -> String {
    let date = chrono_tag();
    let (white_name, black_name) = if player_white {
        ("Human", "Engine")
    } else {
        ("Engine", "Human")
    };
    let mut pgn = format!(
        "[Event \"Termchess Game\"]\n[Site \"?\"]\n[Date \"{}\"]\n[Round \"1\"]\n[White \"{}\"]\n[Black \"{}\"]\n[Result \"{}\"]\n\n",
        date, white_name, black_name, result
    );
    for (i, chunk) in moves.chunks(2).enumerate() {
        let w = chunk.first().map(|s| s.as_str()).unwrap_or("");
        let b = chunk.get(1).map(|s| s.as_str()).unwrap_or("");
        if !b.is_empty() {
            pgn.push_str(&format!("{}. {} {} ", i + 1, w, b));
        } else {
            pgn.push_str(&format!("{}. {} ", i + 1, w));
        }
    }
    pgn.push_str(result);
    pgn.push('\n');
    pgn
}

fn format_unix_date(days: i64) -> String {
    // Howard Hinnant's civil_from_days algorithm (exact integer arithmetic).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}.{:02}.{:02}", y, m, d)
}

fn chrono_tag() -> String {
    use std::time::SystemTime;
    match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => format_unix_date((d.as_secs() / 86400) as i64),
        Err(_) => "????.??.??".to_string(),
    }
}

fn ordered_files(flip: bool) -> Vec<File> {
    if flip {
        File::ALL.iter().rev().copied().collect()
    } else {
        File::ALL.iter().copied().collect()
    }
}

fn move_history_start(total: usize) -> usize {
    total.saturating_sub(32) & !1
}

fn render(board: &Board, moves: &[String], status: &str, last_move: Option<(Square, Square)>, flip: bool) {
    print!("\x1b[2J\x1b[H");
    println!("  {}", status);
    println!();
    let files = ordered_files(flip);
    print!("   ");
    for f in &files {
        print!(" {} ", f.char());
    }
    println!();
    let ranks: Vec<&Rank> = if flip { Rank::ALL.iter().collect() } else { Rank::ALL.iter().rev().collect() };
    for rank in ranks {
        print!(" {} ", rank.char());
        for &file in &files {
            let square = Square::from_coords(file, *rank);
            let hl = last_move.is_some() && (last_move.unwrap().0 == square || last_move.unwrap().1 == square);
            if hl {
                print!("\x1b[43m");
            }
            match board.piece_at(square) {
                Some(p) => print!(" {} ", piece_to_char(p)),
                None => print!("\x1b[90m · \x1b[0m"),
            }
            if hl {
                print!("\x1b[0m");
            }
        }
        println!(" {}", rank.char());
    }
    print!("   ");
    for f in &files {
        print!(" {} ", f.char());
    }
    println!();
    println!();
    if !moves.is_empty() {
        println!("  Moves:");
        let total = moves.len();
        let start = move_history_start(total);
        if start > 0 {
            println!("  ...");
        }
        for (i, chunk) in moves[start..].chunks(2).enumerate() {
            let w = chunk.first().map(|s| s.as_str()).unwrap_or("");
            let b = chunk.get(1).map(|s| s.as_str()).unwrap_or("");
            println!("  {}. {:>7}  {:>7}", (start / 2) + i + 1, w, b);
        }
        println!();
    }
    print!("  Your move: ");
    let _ = stdout().flush();
}

struct Config {
    engine_path: String,
    play_as_black: bool,
    skill_level: Option<u32>,
    movetime_ms: u32,
}

fn parse_args() -> Config {
    let mut engine_path: Option<String> = None;
    let mut play_as_black = false;
    let mut skill_level: Option<u32> = None;
    let mut movetime_ms: u32 = 500;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--engine" | "-e" => {
                engine_path = Some(args.next().unwrap_or_else(|| {
                    eprintln!("error: --engine requires a path argument");
                    eprintln!("Try `termchess --help` for more information.");
                    std::process::exit(1);
                }));
            }
            "--side" | "-s" => {
                let side = args.next().unwrap_or_else(|| {
                    eprintln!("error: --side requires an argument (white or black)");
                    eprintln!("Try `termchess --help` for more information.");
                    std::process::exit(1);
                });
                match side.as_str() {
                    "black" => play_as_black = true,
                    "white" => {}
                    _ => {
                        eprintln!("error: invalid side '{}' (use white or black)", side);
                        std::process::exit(1);
                    }
                }
            }
            "--skill" | "-l" => {
                let level = args.next().unwrap_or_else(|| {
                    eprintln!("error: --skill requires a level (0-20)");
                    eprintln!("Try `termchess --help` for more information.");
                    std::process::exit(1);
                });
                match level.parse::<u32>() {
                    Ok(0..=20) => skill_level = Some(level.parse().unwrap()),
                    _ => {
                        eprintln!("error: invalid skill level '{}' (use 0-20)", level);
                        std::process::exit(1);
                    }
                }
            }
            "--movetime" | "-t" => {
                let ms = args.next().unwrap_or_else(|| {
                    eprintln!("error: --movetime requires a millisecond argument");
                    eprintln!("Try `termchess --help` for more information.");
                    std::process::exit(1);
                });
                match ms.parse::<u32>() {
                    Ok(v) => movetime_ms = v,
                    _ => {
                        eprintln!("error: invalid movetime '{}' (use milliseconds)", ms);
                        std::process::exit(1);
                    }
                }
            }
            "--help" | "-h" => {
                println!("Usage: termchess [OPTIONS]");
                println!();
                println!("Play chess against a UCI engine.");
                println!();
                println!("Options:");
                println!("  -e, --engine <PATH>  Path to UCI engine executable");
                println!("                        (default: stockfish, or $STOCKFISH_PATH)");
                println!("  -s, --side <SIDE>    Play as white or black (default: white)");
                println!("  -l, --skill <LEVEL>  Set engine skill level 0-20 (default: max)");
                println!("  -t, --movetime <MS>  Engine thinking time in ms (default: 500)");
                println!("  -h, --help           Print this help message");
                println!("  -V, --version        Print version");
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!("termchess {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ => {
                eprintln!("error: unknown flag '{}'", arg);
                eprintln!("Try `termchess --help` for more information.");
                std::process::exit(1);
            }
        }
    }
    Config {
        engine_path: engine_path.unwrap_or_else(|| {
            std::env::var("STOCKFISH_PATH")
                .ok()
                .unwrap_or_else(|| "stockfish".to_string())
        }),
        play_as_black,
        skill_level,
        movetime_ms,
    }
}

fn main() {
    let cfg = parse_args();
    let engine = match Engine::new(&cfg.engine_path) {
        Ok(eng) => eng.movetime(cfg.movetime_ms),
        Err(e) => {
            eprintln!("Failed to start engine '{}': {}", cfg.engine_path, e);
            std::process::exit(1);
        }
    };
    if let Some(level) = cfg.skill_level {
        let _ = engine.set_option("Skill Level", &level.to_string());
    }
    let mut game = Chess::default();
    let mut moves: Vec<String> = vec![];
    let mut positions: Vec<String> = vec![repetition_key(&game)];
    let mut halfmove_clock: u32 = 0;
    let mut game_states: Vec<Chess> = vec![game.clone()];
    let mut clock_history: Vec<u32> = vec![0];
    let mut last_move: Option<(Square, Square)> = None;
    let flip = cfg.play_as_black;

    if cfg.play_as_black {
        match play_engine_move(&engine, &mut game, &mut halfmove_clock, &mut moves, &mut positions, &mut game_states, &mut clock_history) {
            Ok(m) => {
                last_move = Some((m.from().unwrap(), m.to()));
                render(game.board(), &moves, &turn_status(&game), last_move, flip);
            }
            Err(e) => {
                render(game.board(), &moves, &e, last_move, flip);
                return;
            }
        }
    } else {
        render(
            game.board(),
            &moves,
            "Welcome to termchess! Enter a move, or type undo/resign/draw.",
            last_move,
            flip,
        );
    }

    loop {
        let mut input = String::new();
        match stdin().read_line(&mut input) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let cmd = input.trim().to_lowercase();
        match cmd.as_str() {
            "undo" | "u" => {
                if moves.len() >= 2 {
                    game_states.truncate(game_states.len() - 2);
                    clock_history.truncate(clock_history.len() - 2);
                    game = game_states.last().unwrap().clone();
                    halfmove_clock = *clock_history.last().unwrap();
                    moves.truncate(moves.len() - 2);
                    positions.truncate(positions.len() - 2);
                    last_move = None;
                    render(game.board(), &moves, &format!("Undo. {}", turn_status(&game)), last_move, flip);
                } else {
                    render(game.board(), &moves, "Nothing to undo.", last_move, flip);
                }
                continue;
            }
            "resign" => {
                let result = if game.turn().is_white() { "0-1" } else { "1-0" };
                let winner = if game.turn().is_white() {
                    "Black"
                } else {
                    "White"
                };
                render(
                    game.board(),
                    &moves,
                    &format!("{} wins by resignation! Press Enter to exit.", winner),
                    last_move,
                    flip,
                );
                let _ = stdin().read_line(&mut String::new());
                println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, result));
                break;
            }
            "draw" => {
                render(
                    game.board(),
                    &moves,
                    "Draw by agreement! Press Enter to exit.",
                    last_move,
                    flip,
                );
                let _ = stdin().read_line(&mut String::new());
                println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, "1/2-1/2"));
                break;
            }
            "help" | "h" => {
                render(
                    game.board(),
                    &moves,
                    "Commands: e4 (pawn), Nf3 (piece), O-O (castle), undo (u), resign, draw, help (h)",
                    last_move,
                    flip,
                );
                continue;
            }
            _ => {}
        }
        match San::from_str(&normalize_san(&input)) {
            Err(_) => {
                let hint = if input.trim().starts_with('b') {
                    " (use B for bishop, e.g. Bc3)"
                } else {
                    ""
                };
                render(
                    game.board(),
                    &moves,
                    &format!(
                        "Invalid move. Use e4 (pawn), Nf3 (piece), or O-O (castle):{}",
                        hint
                    ),
                    last_move,
                    flip,
                );
                continue;
            }
            Ok(san) => match san.to_move(&game) {
                Err(_) => {
                    render(game.board(), &moves, "Illegal move. Try again:", last_move, flip);
                    continue;
                }
                Ok(mov) => {
                    if let Err(e) = apply_move(
                        &mut game,
                        &mov,
                        &mut halfmove_clock,
                        &mut moves,
                        &mut positions,
                        &mut game_states,
                        &mut clock_history,
                    ) {
                        eprintln!("{}", e);
                        println!("{}", generate_pgn(&moves, !cfg.play_as_black, "*"));
                        break;
                    }
                    last_move = Some((mov.from().unwrap(), mov.to()));

                    if let Some(outcome) = game.outcome().known() {
                        let result = outcome.to_string();
                        render(game.board(), &moves, &format!("Game over! {}", outcome), last_move, flip);
                        println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, &result));
                        break;
                    }
                    if let Some(msg) = check_draw(&positions, halfmove_clock) {
                        render(game.board(), &moves, &msg, last_move, flip);
                        println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, "1/2-1/2"));
                        break;
                    }

                    render(game.board(), &moves, "Thinking...", last_move, flip);

                    match play_engine_move(&engine, &mut game, &mut halfmove_clock, &mut moves, &mut positions, &mut game_states, &mut clock_history) {
                        Ok(m) => {
                            last_move = Some((m.from().unwrap(), m.to()));
                        }
                        Err(e) => {
                            render(game.board(), &moves, &e, last_move, flip);
                            println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, "*"));
                            break;
                        }
                    }

                    if let Some(outcome) = game.outcome().known() {
                        let result = outcome.to_string();
                        render(game.board(), &moves, &format!("Game over! {}", outcome), last_move, flip);
                        println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, &result));
                        break;
                    }
                    if let Some(msg) = check_draw(&positions, halfmove_clock) {
                        render(game.board(), &moves, &msg, last_move, flip);
                        println!("\n{}", generate_pgn(&moves, !cfg.play_as_black, "1/2-1/2"));
                        break;
                    }

                    render(game.board(), &moves, &turn_status(&game), last_move, flip);
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::Color;

    #[test]
    fn test_normalize_san_piece_initials() {
        assert_eq!(normalize_san("nf3"), "Nf3");
        assert_eq!(normalize_san("rc3"), "Rc3");
        assert_eq!(normalize_san("qc3"), "Qc3");
        assert_eq!(normalize_san("kc3"), "Kc3");
    }

    #[test]
    fn test_normalize_san_already_uppercase() {
        assert_eq!(normalize_san("Nf3"), "Nf3");
        assert_eq!(normalize_san("Rc3"), "Rc3");
    }

    #[test]
    fn test_normalize_san_castling() {
        assert_eq!(normalize_san("o-o"), "O-O");
        assert_eq!(normalize_san("O-O"), "O-O");
        assert_eq!(normalize_san("o-o-o"), "O-O-O");
        assert_eq!(normalize_san("O-O-O"), "O-O-O");
    }

    #[test]
    fn test_normalize_san_pawn_moves() {
        assert_eq!(normalize_san("e4"), "e4");
        assert_eq!(normalize_san("d5"), "d5");
        assert_eq!(normalize_san("exd5"), "exd5");
    }

    #[test]
    fn test_normalize_san_promotion() {
        assert_eq!(normalize_san("e8=q"), "e8=Q");
        assert_eq!(normalize_san("e8=Q"), "e8=Q");
    }

    #[test]
    fn test_normalize_san_ambiguous_b() {
        assert_eq!(normalize_san("bc3"), "bc3");
        assert_eq!(normalize_san("Bc3"), "Bc3");
    }

    #[test]
    fn test_normalize_san_trims_whitespace() {
        assert_eq!(normalize_san("  nf3  "), "Nf3");
    }

    #[test]
    fn test_piece_to_char() {
        let w = Piece { color: Color::White, role: Role::Pawn };
        assert_eq!(piece_to_char(w), "\x1b[97m♙");
        let w = Piece { color: Color::White, role: Role::Knight };
        assert_eq!(piece_to_char(w), "\x1b[97m♘");
        let w = Piece { color: Color::White, role: Role::Bishop };
        assert_eq!(piece_to_char(w), "\x1b[97m♗");
        let w = Piece { color: Color::White, role: Role::Rook };
        assert_eq!(piece_to_char(w), "\x1b[97m♖");
        let w = Piece { color: Color::White, role: Role::Queen };
        assert_eq!(piece_to_char(w), "\x1b[97m♕");
        let w = Piece { color: Color::White, role: Role::King };
        assert_eq!(piece_to_char(w), "\x1b[97m♔");

        let b = Piece { color: Color::Black, role: Role::Pawn };
        assert_eq!(piece_to_char(b), "\x1b[31m♟");
        let b = Piece { color: Color::Black, role: Role::Knight };
        assert_eq!(piece_to_char(b), "\x1b[31m♞");
        let b = Piece { color: Color::Black, role: Role::Bishop };
        assert_eq!(piece_to_char(b), "\x1b[31m♝");
        let b = Piece { color: Color::Black, role: Role::Rook };
        assert_eq!(piece_to_char(b), "\x1b[31m♜");
        let b = Piece { color: Color::Black, role: Role::Queen };
        assert_eq!(piece_to_char(b), "\x1b[31m♛");
        let b = Piece { color: Color::Black, role: Role::King };
        assert_eq!(piece_to_char(b), "\x1b[31m♚");
    }

    #[test]
    fn test_check_draw_none_for_short_game() {
        let game = Chess::default();
        let positions = vec![board_fen(&game)];
        assert_eq!(check_draw(&positions, 0), None);
        assert_eq!(check_draw(&positions, 99), None);
    }

    #[test]
    fn test_check_draw_fifty_move_rule() {
        let game = Chess::default();
        let positions = vec![board_fen(&game)];
        assert_eq!(
            check_draw(&positions, 100),
            Some("Draw by 50-move rule".to_string())
        );
        assert_eq!(
            check_draw(&positions, 101),
            Some("Draw by 50-move rule".to_string())
        );
    }

    #[test]
    fn test_check_draw_threefold_repetition() {
        let positions = vec!["fen1".into(), "fen2".into(), "fen1".into(), "fen1".into()];
        assert_eq!(
            check_draw(&positions, 0),
            Some("Draw by threefold repetition".to_string())
        );
    }

    #[test]
    fn test_check_draw_threefold_not_reached() {
        let positions = vec!["fen1".into(), "fen2".into(), "fen1".into()];
        assert_eq!(check_draw(&positions, 0), None);
    }

    #[test]
    fn test_apply_move_invalid() {
        let mut game = Chess::default();
        let mut halfmove_clock = 0u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        let mov = shakmaty::Move::Normal {
            role: Role::Pawn,
            from: shakmaty::Square::E2,
            to: shakmaty::Square::E5,
            capture: None,
            promotion: None,
        };
        assert!(apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .is_err());
    }

    #[test]
    fn test_apply_move_valid() {
        let mut game = Chess::default();
        let mut halfmove_clock = 0u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        let san = San::from_str("e4").unwrap();
        let mov = san.to_move(&game).unwrap();
        assert!(apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .is_ok());
        assert_eq!(moves.len(), 1);
        assert_eq!(game_states.len(), 1);
        assert_eq!(clock_history.len(), 1);
        assert_eq!(halfmove_clock, 0);
    }

    #[test]
    fn test_apply_move_non_pawn_increments_clock() {
        let mut game = Chess::default();
        let m1 = San::from_str("e4").unwrap().to_move(&game).unwrap();
        game = game.play(m1).unwrap();
        let m2 = San::from_str("e5").unwrap().to_move(&game).unwrap();
        game = game.play(m2).unwrap();
        let mut halfmove_clock = 5u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        let san = San::from_str("Nf3").unwrap();
        let mov = san.to_move(&game).unwrap();
        assert!(apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .is_ok());
        assert_eq!(halfmove_clock, 6);
    }

    #[test]
    fn test_apply_move_pawn_resets_clock() {
        let mut game = Chess::default();
        let mut halfmove_clock = 10u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        let san = San::from_str("e4").unwrap();
        let mov = san.to_move(&game).unwrap();
        assert!(apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .is_ok());
        assert_eq!(halfmove_clock, 0);
    }

    #[test]
    fn test_apply_move_capture_resets_clock() {
        let mut game = Chess::default();
        let m1 = San::from_str("e4").unwrap().to_move(&game).unwrap();
        game = game.play(m1).unwrap();
        let m2 = San::from_str("d5").unwrap().to_move(&game).unwrap();
        game = game.play(m2).unwrap();
        let mut halfmove_clock = 10u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        let san = San::from_str("exd5").unwrap();
        let mov = san.to_move(&game).unwrap();
        assert!(apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .is_ok());
        assert_eq!(halfmove_clock, 0);
    }

    #[test]
    fn test_board_fen_initial() {
        let game = Chess::default();
        assert_eq!(
            board_fen(&game),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
    }

    #[test]
    fn test_parse_move_valid() {
        let game = Chess::default();
        let mov = parse_move("e2e4", &game).expect("should parse e2e4");
        assert_eq!(San::from_move(&game, mov).to_string(), "e4");
    }

    #[test]
    fn test_parse_move_short_input() {
        let game = Chess::default();
        assert!(parse_move("e4", &game).is_none());
        assert!(parse_move("", &game).is_none());
    }

    #[test]
    fn test_parse_move_invalid_square() {
        let game = Chess::default();
        assert!(parse_move("e9e5", &game).is_none());
    }

    #[test]
    fn test_parse_move_no_piece_at_source() {
        let game = Chess::default();
        assert!(parse_move("e4e5", &game).is_none());
    }

    #[test]
    fn test_parse_move_en_passant_and_promotion() {
        // En passant position: white pawn e5, black pawn just played d7d5.
        let ep_fen: Fen = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2"
            .parse()
            .unwrap();
        let ep_game: Chess = ep_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let ep_move = parse_move("e5d6", &ep_game).expect("should parse en passant");
        assert!(ep_move.is_en_passant());
        assert!(ep_move.is_capture());

        // Promotion position.
        let promo_fen: Fen = "4k3/P7/8/8/8/8/8/4K3 w - - 0 1".parse().unwrap();
        let promo_game: Chess = promo_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let promo_move = parse_move("a7a8q", &promo_game).expect("should parse promotion");
        assert_eq!(promo_move.promotion(), Some(Role::Queen));
    }

    #[test]
    fn test_repetition_key_four_fields_and_legal_ep() {
        let fen: Fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 4 3"
            .parse()
            .unwrap();
        let game: Chess = fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        assert_eq!(
            repetition_key(&game),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq -"
        );
        // Full FEN keeps en passant and clocks for engine set_position.
        assert_eq!(
            board_fen(&game),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 4 3"
        );
    }

    #[test]
    fn test_ordered_files_flip() {
        assert_eq!(ordered_files(false)[0], File::A);
        assert_eq!(ordered_files(false)[7], File::H);
        assert_eq!(ordered_files(true)[0], File::H);
        assert_eq!(ordered_files(true)[7], File::A);
    }

    #[test]
    fn test_move_history_start_even() {
        assert_eq!(move_history_start(0), 0);
        assert_eq!(move_history_start(32), 0);
        assert_eq!(move_history_start(33), 0);
        assert_eq!(move_history_start(34), 2);
        assert_eq!(move_history_start(35), 2);
    }

    #[test]
    fn test_format_unix_date_exact() {
        assert_eq!(format_unix_date(0), "1970.01.01");
        assert_eq!(format_unix_date(10957), "2000.01.01");
        assert_eq!(format_unix_date(11016), "2000.02.29");
        assert_eq!(format_unix_date(19782), "2024.02.29");
        assert_eq!(format_unix_date(20088), "2024.12.31");
        assert_eq!(format_unix_date(20089), "2025.01.01");
    }

    #[test]
    fn test_apply_move_en_passant_resets_clock() {
        let ep_fen: Fen = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 5 4"
            .parse()
            .unwrap();
        let mut game: Chess = ep_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let mov = parse_move("e5d6", &game).unwrap();
        let mut halfmove_clock = 5u32;
        let mut moves = vec![];
        let mut positions = vec![];
        let mut game_states = vec![];
        let mut clock_history = vec![];
        apply_move(
            &mut game,
            &mov,
            &mut halfmove_clock,
            &mut moves,
            &mut positions,
            &mut game_states,
            &mut clock_history,
        )
        .unwrap();
        assert_eq!(halfmove_clock, 0);
        assert_eq!(positions[0].split_whitespace().count(), 4);
    }

    #[test]
    fn test_generate_pgn_header_and_result() {
        let moves = vec!["e4".into(), "e5".into(), "Nf3".into(), "Nc6".into()];
        let pgn = generate_pgn(&moves, true, "1-0");
        assert!(pgn.starts_with("[Event \"Termchess Game\"]\n"));
        assert!(pgn.contains("[White \"Human\"]\n"));
        assert!(pgn.contains("[Black \"Engine\"]\n"));
        assert!(pgn.contains("[Result \"1-0\"]\n"));
        assert!(pgn.ends_with("1-0\n"));
    }

    #[test]
    fn test_generate_pgn_black_player() {
        let moves = vec!["d4".into(), "d5".into()];
        let pgn = generate_pgn(&moves, false, "0-1");
        assert!(pgn.contains("[White \"Engine\"]\n"));
        assert!(pgn.contains("[Black \"Human\"]\n"));
        assert!(pgn.contains("[Result \"0-1\"]\n"));
    }

    #[test]
    fn test_generate_pgn_move_text() {
        let moves = vec!["e4".into(), "e5".into(), "Nf3".into()];
        let pgn = generate_pgn(&moves, true, "*");
        assert!(pgn.contains("1. e4 e5 "));
        assert!(pgn.contains("2. Nf3 "));
        assert!(pgn.ends_with("*\n"));
    }

    #[test]
    fn test_generate_pgn_draw_result() {
        let pgn = generate_pgn(&[], true, "1/2-1/2");
        assert!(pgn.contains("[Result \"1/2-1/2\"]\n"));
        assert!(pgn.ends_with("1/2-1/2\n"));
    }

    #[test]
    fn test_parse_move_castling_detection() {
        let wk_fen: Fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1".parse().unwrap();
        let wk_game: Chess = wk_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let m = parse_move("e1g1", &wk_game).expect("should parse e1g1");
        assert!(m.is_castle());

        let wq_fen: Fen = "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1".parse().unwrap();
        let wq_game: Chess = wq_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let m = parse_move("e1c1", &wq_game).expect("should parse e1c1");
        assert!(m.is_castle());

        let bk_fen: Fen = "4k2r/8/8/8/8/8/8/4K3 b k - 0 1".parse().unwrap();
        let bk_game: Chess = bk_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let m = parse_move("e8g8", &bk_game).expect("should parse e8g8");
        assert!(m.is_castle());

        let bq_fen: Fen = "r3k3/8/8/8/8/8/8/4K3 b q - 0 1".parse().unwrap();
        let bq_game: Chess = bq_fen.into_position(shakmaty::CastlingMode::Standard).unwrap();
        let m = parse_move("e8c8", &bq_game).expect("should parse e8c8");
        assert!(m.is_castle());
    }
}
