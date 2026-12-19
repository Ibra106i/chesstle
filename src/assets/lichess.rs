//! Bundled Lichess artwork manifest: every public board and piece set from
//! the lila repository, with authors and licences taken from COPYING.md.
//!
//! Files are embedded verbatim (monarchy webp frames wrapped in SVG, mono
//! tinted per side) so appearance selection works offline.

use std::collections::HashMap;
use crate::assets::pieces::PieceSources;

/// Full lila COPYING notice, shown in the credits view.
pub const COPYING: &str = include_str!("../../assets/lichess/COPYING.md");

#[derive(Clone, Copy, Debug)]
pub struct PieceSet {
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub license: &'static str,
    pub nc: bool,
    pub sa: bool,
    pub restricted: bool,
    pub files: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub struct BoardSet {
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub license: &'static str,
    pub nc: bool,
    pub sa: bool,
    pub restricted: bool,
    pub files: &'static [&'static str],
    pub light: [u8; 3],
    pub dark: [u8; 3],
    pub thumbnail: Option<&'static [u8]>,
    pub thumbnail_key: &'static str,
}

pub const PIECES: &[PieceSet] = &[
    PieceSet { id: "alpha", name: "alpha", author: "Eric Bentzen", license: "\"free for personal non commercial use\" (see zip (http://www.enpassant.dk/chess/downl/alpha.zip))", nc: true, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "anarcandy", name: "anarcandy", author: "caderek (https://github.com/caderek)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "caliente", name: "caliente", author: "avi (https://github.com/avi-0/caliente)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "california", name: "california", author: "Jerry S. (https://sites.google.com/view/jerrychess/home)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "cardinal", name: "cardinal", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "cburnett", name: "cburnett", author: "Colin M.L. Burnett (https://en.wikipedia.org/wiki/User:Cburnett)", license: "GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "celtic", name: "celtic", author: "Maurizio Monge (https://github.com/maurimo/chess-art)", license: "MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "chess7", name: "chess7", author: "Style-7 (http://www.styleseven.com/)", license: "\"freeware\"", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "chessboart", name: "chessboart", author: "Michał Fudalej / ChessboArt (https://chessboart.com)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "chessnut", name: "chessnut", author: "Alexis Luengas (https://github.com/LexLuengas)", license: "Apache 2.0 (https://github.com/LexLuengas/chessnut-pieces/blob/master/LICENSE.txt)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "companion", name: "companion", author: "David L. Brown", license: "\"freeware\" (http://www.enpassant.dk/chess/fonteng.htm#GC)", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "cooke", name: "cooke", author: "fejfar (https://github.com/fejfar)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "disguised", name: "disguised", author: "danegraphics", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["b.svg", "bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "w.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "dubrovny", name: "dubrovny", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "fantasy", name: "fantasy", author: "Maurizio Monge (https://github.com/maurimo/chess-art)", license: "MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "firi", name: "firi", author: "James Faure (https://github.com/jfaure/Firi-pieceset)", license: "CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "fresca", name: "fresca", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "gioco", name: "gioco", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "governor", name: "governor", author: "the lila authors", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "horsey", name: "horsey", author: "cham, michael1241", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "icpieces", name: "icpieces", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "kiwen-suwi", name: "kiwen-suwi", author: "neverRare (https://github.com/neverRare)", license: "CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "kosal", name: "kosal", author: "the lila authors", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "leipzig", name: "leipzig", author: "Armando Hernandez Marroquin", license: "\"freeware\" (http://www.enpassant.dk/chess/fonteng.htm#LEIPZIG)", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "letter", name: "letter", author: "usolando (https://lichess.org/@/usolando)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "maestro", name: "maestro", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "merida", name: "merida", author: "Armando Hernandez Marroquin", license: "GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "minimal-warmth", name: "minimal-warmth", author: "blunder_reign (https://lichess.org/@/blunder_reign)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "monarchy", name: "monarchy", author: "slither77 (https://github.com/slither77)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.webp", "bK.webp", "bN.webp", "bP.webp", "bQ.webp", "bR.webp", "wB.webp", "wK.webp", "wN.webp", "wP.webp", "wQ.webp", "wR.webp"] },
    PieceSet { id: "mono", name: "mono", author: "Thibault Duplessis and Colin M.L. Burnett (https://en.wikipedia.org/wiki/User:Cburnett)", license: "GPLv2+ (https://www.gnu.org/licenses/gpl-2.0.txt)", nc: false, sa: false, restricted: false, files: &["B.svg", "K.svg", "N.svg", "P.svg", "Q.svg", "R.svg"] },
    PieceSet { id: "mpchess", name: "mpchess", author: "Maxime Chupin (https://github.com/chupinmaxime)", license: "GPL3v3+ (https://www.gnu.org/licenses/quick-guide-gplv3.en.html)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "papercut", name: "papercut", author: "Nikolay Anzarov (https://nikoichu.itch.io/)", license: "CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/)", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "pirouetti", name: "pirouetti", author: "pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "pixel", name: "pixel", author: "therealqtpi", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "reillycraig", name: "reillycraig", author: "Reilly Craig (https://instagram.com/fader_)", license: "", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "rhosgfx", name: "rhosgfx", author: "RhosGFX (https://rhosgfx.itch.io/)", license: "CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "riohacha", name: "riohacha", author: "", license: "", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "shahi-ivory-brown", name: "shahi-ivory-brown", author: "Tamer Karatekin", license: "Free for personal and commercial use, but non-derivative non-modify license (Şahî Chess & Shatranj Font License v1.0 – https://github.com/TamerKaratekin/shahi-chess-shatranj-font/blob/main/LICENSE.txt)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "shapes", name: "shapes", author: "flugsio (https://github.com/flugsio/chess_shapes)", license: "CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/)", nc: false, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "spatial", name: "spatial", author: "Maurizio Monge (https://github.com/maurimo/chess-art)", license: "MIT (https://github.com/maurimo/chess-art/blob/main/LICENSE)", nc: false, sa: false, restricted: false, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "staunty", name: "staunty", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "tatiana", name: "tatiana", author: "sadsnake1", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "totoy", name: "totoy", author: "Kosal Sen (https://github.com/lichess-org/lila)", license: "CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/)", nc: false, sa: false, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
    PieceSet { id: "xkcd", name: "xkcd", author: "Randall Munroe (https://xkcd.com/about)", license: "CC BY-NC-SA 2.5 (https://xkcd.com/license.html)", nc: true, sa: true, restricted: true, files: &["bB.svg", "bK.svg", "bN.svg", "bP.svg", "bQ.svg", "bR.svg", "wB.svg", "wK.svg", "wN.svg", "wP.svg", "wQ.svg", "wR.svg"] },
];

pub const BOARDS: &[BoardSet] = &[
    BoardSet { id: "blue", name: "blue", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["blue.png", "blue.thumbnail.png"], light: [222, 227, 230], dark: [140, 162, 173], thumbnail: Some(include_bytes!("../../assets/lichess/boards/blue.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "blue-marble", name: "blue-marble", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["blue-marble.jpg", "blue-marble.thumbnail.jpg"], light: [228, 226, 220], dark: [151, 160, 172], thumbnail: Some(include_bytes!("../../assets/lichess/boards/blue-marble.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "blue2", name: "blue2", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["blue2.jpg", "blue2.thumbnail.jpg"], light: [129, 151, 172], dark: [96, 118, 138], thumbnail: Some(include_bytes!("../../assets/lichess/boards/blue2.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "blue3", name: "blue3", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["blue3.jpg", "blue3.thumbnail.jpg"], light: [189, 200, 211], dark: [69, 114, 164], thumbnail: Some(include_bytes!("../../assets/lichess/boards/blue3.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "brown", name: "brown", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["brown.png", "brown.thumbnail.png"], light: [240, 217, 181], dark: [181, 136, 99], thumbnail: Some(include_bytes!("../../assets/lichess/boards/brown.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "canvas2", name: "canvas2", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["canvas2.jpg", "canvas2.thumbnail.jpg"], light: [203, 206, 223], dark: [114, 130, 156], thumbnail: Some(include_bytes!("../../assets/lichess/boards/canvas2.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "chessboart", name: "chessboart", author: "Michał Fudalej / ChessboArt (https://chessboart.com)", license: "CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/)", nc: true, sa: true, restricted: true, files: &["svg/chessboart.svg"], light: [223, 229, 232], dark: [125, 148, 163], thumbnail: None, thumbnail_key: "" },
    BoardSet { id: "green", name: "green", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["green.png", "green.thumbnail.png"], light: [255, 255, 221], dark: [134, 166, 102], thumbnail: Some(include_bytes!("../../assets/lichess/boards/green.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "green-plastic", name: "green-plastic", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["green-plastic.png", "green-plastic.thumbnail.png"], light: [241, 246, 179], dark: [88, 148, 93], thumbnail: Some(include_bytes!("../../assets/lichess/boards/green-plastic.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "grey", name: "grey", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["grey.jpg", "grey.thumbnail.jpg"], light: [169, 169, 169], dark: [136, 136, 136], thumbnail: Some(include_bytes!("../../assets/lichess/boards/grey.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "horsey", name: "horsey", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["horsey.jpg", "horsey.thumbnail.jpg"], light: [244, 229, 206], dark: [146, 105, 74], thumbnail: Some(include_bytes!("../../assets/lichess/boards/horsey.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "ic", name: "ic", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["ic.png", "ic.thumbnail.png"], light: [236, 236, 236], dark: [193, 193, 142], thumbnail: Some(include_bytes!("../../assets/lichess/boards/ic.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "leather", name: "leather", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["leather.jpg", "leather.thumbnail.jpg"], light: [206, 206, 198], dark: [192, 140, 19], thumbnail: Some(include_bytes!("../../assets/lichess/boards/leather.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "maple", name: "maple", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["maple.jpg", "maple.thumbnail.jpg"], light: [224, 190, 146], dark: [180, 111, 60], thumbnail: Some(include_bytes!("../../assets/lichess/boards/maple.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "maple2", name: "maple2", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["maple2.jpg", "maple2.thumbnail.jpg"], light: [225, 199, 158], dark: [173, 120, 94], thumbnail: Some(include_bytes!("../../assets/lichess/boards/maple2.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "marble", name: "marble", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["marble.jpg", "marble.thumbnail.jpg"], light: [126, 150, 128], dark: [98, 121, 98], thumbnail: Some(include_bytes!("../../assets/lichess/boards/marble.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "metal", name: "metal", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["metal.jpg", "metal.thumbnail.jpg"], light: [177, 177, 177], dark: [120, 120, 120], thumbnail: Some(include_bytes!("../../assets/lichess/boards/metal.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "ncf-board", name: "ncf-board", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["ncf-board.png"], light: [135, 163, 228], dark: [135, 163, 228], thumbnail: Some(include_bytes!("../../assets/lichess/boards/ncf-board.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "newspaper", name: "newspaper", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["svg/newspaper.svg"], light: [220, 220, 220], dark: [201, 201, 201], thumbnail: None, thumbnail_key: "" },
    BoardSet { id: "olive", name: "olive", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["olive.jpg", "olive.thumbnail.jpg"], light: [172, 165, 147], dark: [132, 123, 106], thumbnail: Some(include_bytes!("../../assets/lichess/boards/olive.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "pink-pyramid", name: "pink-pyramid", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["pink-pyramid.png", "pink-pyramid.thumbnail.png"], light: [238, 239, 192], dark: [242, 118, 118], thumbnail: Some(include_bytes!("../../assets/lichess/boards/pink-pyramid.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "purple", name: "purple", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["purple.png", "purple.thumbnail.png"], light: [159, 144, 176], dark: [125, 74, 141], thumbnail: Some(include_bytes!("../../assets/lichess/boards/purple.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "purple-diag", name: "purple-diag", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["purple-diag.png", "purple-diag.thumbnail.png"], light: [228, 217, 238], dark: [152, 124, 179], thumbnail: Some(include_bytes!("../../assets/lichess/boards/purple-diag.thumbnail.png")), thumbnail_key: "png" },
    BoardSet { id: "wood", name: "wood", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["wood.jpg", "wood.thumbnail.jpg"], light: [217, 163, 89], dark: [150, 81, 32], thumbnail: Some(include_bytes!("../../assets/lichess/boards/wood.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "wood2", name: "wood2", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["wood2.jpg", "wood2.thumbnail.jpg"], light: [151, 124, 79], dark: [120, 95, 48], thumbnail: Some(include_bytes!("../../assets/lichess/boards/wood2.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "wood3", name: "wood3", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["wood3.jpg", "wood3.thumbnail.jpg"], light: [186, 173, 157], dark: [130, 95, 56], thumbnail: Some(include_bytes!("../../assets/lichess/boards/wood3.thumbnail.jpg")), thumbnail_key: "jpg" },
    BoardSet { id: "wood4", name: "wood4", author: "the lila authors and pirouetti (https://lichess.org/@/pirouetti)", license: "AGPLv3+", nc: false, sa: false, restricted: false, files: &["wood4.jpg", "wood4.thumbnail.jpg"], light: [191, 158, 104], dark: [134, 91, 54], thumbnail: Some(include_bytes!("../../assets/lichess/boards/wood4.thumbnail.jpg")), thumbnail_key: "jpg" },
];

pub fn piece_set(id: &str) -> Option<&'static PieceSet> {
    PIECES.iter().find(|s| s.id == id)
}

pub fn board_set(id: &str) -> Option<&'static BoardSet> {
    BOARDS.iter().find(|s| s.id == id)
}

/// Build piece artwork sources for one Lichess set.
pub fn piece_sources(id: &str) -> Option<PieceSources> {
    let mut map = HashMap::new();
    match id {
        "alpha" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/alpha/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/alpha/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/alpha/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/alpha/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/alpha/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/alpha/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/alpha/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/alpha/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/alpha/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/alpha/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/alpha/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/alpha/bp.svg").to_string());
        }
        "anarcandy" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/anarcandy/bp.svg").to_string());
        }
        "caliente" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/caliente/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/caliente/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/caliente/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/caliente/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/caliente/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/caliente/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/caliente/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/caliente/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/caliente/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/caliente/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/caliente/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/caliente/bp.svg").to_string());
        }
        "california" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/california/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/california/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/california/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/california/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/california/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/california/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/california/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/california/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/california/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/california/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/california/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/california/bp.svg").to_string());
        }
        "cardinal" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/cardinal/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/cardinal/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/cardinal/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/cardinal/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/cardinal/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/cardinal/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/cardinal/bp.svg").to_string());
        }
        "cburnett" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/cburnett/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/cburnett/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/cburnett/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/cburnett/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/cburnett/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/cburnett/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/cburnett/bp.svg").to_string());
        }
        "celtic" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/celtic/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/celtic/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/celtic/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/celtic/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/celtic/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/celtic/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/celtic/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/celtic/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/celtic/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/celtic/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/celtic/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/celtic/bp.svg").to_string());
        }
        "chess7" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/chess7/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/chess7/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/chess7/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/chess7/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/chess7/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/chess7/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/chess7/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/chess7/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/chess7/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/chess7/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/chess7/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/chess7/bp.svg").to_string());
        }
        "chessboart" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/chessboart/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/chessboart/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/chessboart/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/chessboart/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/chessboart/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/chessboart/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/chessboart/bp.svg").to_string());
        }
        "chessnut" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/chessnut/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/chessnut/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/chessnut/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/chessnut/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/chessnut/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/chessnut/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/chessnut/bp.svg").to_string());
        }
        "companion" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/companion/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/companion/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/companion/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/companion/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/companion/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/companion/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/companion/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/companion/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/companion/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/companion/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/companion/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/companion/bp.svg").to_string());
        }
        "cooke" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/cooke/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/cooke/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/cooke/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/cooke/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/cooke/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/cooke/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/cooke/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/cooke/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/cooke/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/cooke/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/cooke/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/cooke/bp.svg").to_string());
        }
        "disguised" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/disguised/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/disguised/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/disguised/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/disguised/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/disguised/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/disguised/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/disguised/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/disguised/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/disguised/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/disguised/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/disguised/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/disguised/bp.svg").to_string());
        }
        "dubrovny" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/dubrovny/bp.svg").to_string());
        }
        "fantasy" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/fantasy/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/fantasy/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/fantasy/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/fantasy/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/fantasy/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/fantasy/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/fantasy/bp.svg").to_string());
        }
        "firi" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/firi/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/firi/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/firi/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/firi/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/firi/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/firi/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/firi/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/firi/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/firi/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/firi/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/firi/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/firi/bp.svg").to_string());
        }
        "fresca" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/fresca/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/fresca/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/fresca/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/fresca/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/fresca/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/fresca/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/fresca/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/fresca/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/fresca/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/fresca/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/fresca/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/fresca/bp.svg").to_string());
        }
        "gioco" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/gioco/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/gioco/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/gioco/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/gioco/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/gioco/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/gioco/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/gioco/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/gioco/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/gioco/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/gioco/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/gioco/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/gioco/bp.svg").to_string());
        }
        "governor" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/governor/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/governor/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/governor/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/governor/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/governor/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/governor/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/governor/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/governor/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/governor/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/governor/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/governor/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/governor/bp.svg").to_string());
        }
        "horsey" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/horsey/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/horsey/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/horsey/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/horsey/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/horsey/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/horsey/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/horsey/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/horsey/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/horsey/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/horsey/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/horsey/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/horsey/bp.svg").to_string());
        }
        "icpieces" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/icpieces/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/icpieces/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/icpieces/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/icpieces/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/icpieces/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/icpieces/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/icpieces/bp.svg").to_string());
        }
        "kiwen-suwi" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/kiwen-suwi/bp.svg").to_string());
        }
        "kosal" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/kosal/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/kosal/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/kosal/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/kosal/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/kosal/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/kosal/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/kosal/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/kosal/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/kosal/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/kosal/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/kosal/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/kosal/bp.svg").to_string());
        }
        "leipzig" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/leipzig/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/leipzig/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/leipzig/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/leipzig/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/leipzig/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/leipzig/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/leipzig/bp.svg").to_string());
        }
        "letter" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/letter/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/letter/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/letter/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/letter/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/letter/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/letter/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/letter/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/letter/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/letter/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/letter/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/letter/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/letter/bp.svg").to_string());
        }
        "maestro" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/maestro/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/maestro/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/maestro/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/maestro/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/maestro/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/maestro/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/maestro/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/maestro/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/maestro/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/maestro/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/maestro/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/maestro/bp.svg").to_string());
        }
        "merida" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/merida/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/merida/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/merida/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/merida/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/merida/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/merida/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/merida/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/merida/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/merida/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/merida/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/merida/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/merida/bp.svg").to_string());
        }
        "minimal-warmth" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/minimal-warmth/bp.svg").to_string());
        }
        "monarchy" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/monarchy/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/monarchy/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/monarchy/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/monarchy/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/monarchy/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/monarchy/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/monarchy/bp.svg").to_string());
        }
        "mono" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/mono/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/mono/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/mono/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/mono/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/mono/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/mono/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/mono/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/mono/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/mono/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/mono/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/mono/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/mono/bp.svg").to_string());
        }
        "mpchess" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/mpchess/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/mpchess/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/mpchess/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/mpchess/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/mpchess/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/mpchess/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/mpchess/bp.svg").to_string());
        }
        "papercut" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/papercut/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/papercut/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/papercut/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/papercut/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/papercut/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/papercut/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/papercut/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/papercut/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/papercut/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/papercut/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/papercut/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/papercut/bp.svg").to_string());
        }
        "pirouetti" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/pirouetti/bp.svg").to_string());
        }
        "pixel" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/pixel/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/pixel/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/pixel/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/pixel/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/pixel/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/pixel/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/pixel/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/pixel/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/pixel/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/pixel/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/pixel/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/pixel/bp.svg").to_string());
        }
        "reillycraig" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/reillycraig/bp.svg").to_string());
        }
        "rhosgfx" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/rhosgfx/bp.svg").to_string());
        }
        "riohacha" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/riohacha/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/riohacha/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/riohacha/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/riohacha/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/riohacha/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/riohacha/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/riohacha/bp.svg").to_string());
        }
        "shahi-ivory-brown" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bp.svg").to_string());
        }
        "shapes" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/shapes/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/shapes/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/shapes/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/shapes/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/shapes/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/shapes/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/shapes/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/shapes/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/shapes/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/shapes/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/shapes/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/shapes/bp.svg").to_string());
        }
        "spatial" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/spatial/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/spatial/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/spatial/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/spatial/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/spatial/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/spatial/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/spatial/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/spatial/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/spatial/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/spatial/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/spatial/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/spatial/bp.svg").to_string());
        }
        "staunty" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/staunty/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/staunty/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/staunty/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/staunty/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/staunty/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/staunty/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/staunty/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/staunty/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/staunty/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/staunty/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/staunty/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/staunty/bp.svg").to_string());
        }
        "tatiana" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/tatiana/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/tatiana/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/tatiana/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/tatiana/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/tatiana/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/tatiana/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/tatiana/bp.svg").to_string());
        }
        "totoy" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/totoy/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/totoy/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/totoy/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/totoy/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/totoy/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/totoy/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/totoy/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/totoy/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/totoy/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/totoy/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/totoy/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/totoy/bp.svg").to_string());
        }
        "xkcd" => {
            map.insert("wk".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wk.svg").to_string());
            map.insert("wq".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wq.svg").to_string());
            map.insert("wr".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wr.svg").to_string());
            map.insert("wb".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wb.svg").to_string());
            map.insert("wn".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wn.svg").to_string());
            map.insert("wp".to_string(), include_str!("../../assets/lichess/pieces/xkcd/wp.svg").to_string());
            map.insert("bk".to_string(), include_str!("../../assets/lichess/pieces/xkcd/bk.svg").to_string());
            map.insert("bq".to_string(), include_str!("../../assets/lichess/pieces/xkcd/bq.svg").to_string());
            map.insert("br".to_string(), include_str!("../../assets/lichess/pieces/xkcd/br.svg").to_string());
            map.insert("bb".to_string(), include_str!("../../assets/lichess/pieces/xkcd/bb.svg").to_string());
            map.insert("bn".to_string(), include_str!("../../assets/lichess/pieces/xkcd/bn.svg").to_string());
            map.insert("bp".to_string(), include_str!("../../assets/lichess/pieces/xkcd/bp.svg").to_string());
        }
        _ => return None,
    }
    Some(map)
}

/// SVG source for one preview piece (white or black).
pub fn piece_preview_src(id: &str, colour: char, role: char) -> Option<&'static str> {
    let key = format!("{}{}", colour.to_ascii_lowercase(), role.to_ascii_lowercase());
    match (id, key.as_str()) {
        ("alpha", "wk") => Some(include_str!("../../assets/lichess/pieces/alpha/wk.svg")),
        ("alpha", "wq") => Some(include_str!("../../assets/lichess/pieces/alpha/wq.svg")),
        ("alpha", "wr") => Some(include_str!("../../assets/lichess/pieces/alpha/wr.svg")),
        ("alpha", "wb") => Some(include_str!("../../assets/lichess/pieces/alpha/wb.svg")),
        ("alpha", "wn") => Some(include_str!("../../assets/lichess/pieces/alpha/wn.svg")),
        ("alpha", "wp") => Some(include_str!("../../assets/lichess/pieces/alpha/wp.svg")),
        ("alpha", "bk") => Some(include_str!("../../assets/lichess/pieces/alpha/bk.svg")),
        ("alpha", "bq") => Some(include_str!("../../assets/lichess/pieces/alpha/bq.svg")),
        ("alpha", "br") => Some(include_str!("../../assets/lichess/pieces/alpha/br.svg")),
        ("alpha", "bb") => Some(include_str!("../../assets/lichess/pieces/alpha/bb.svg")),
        ("alpha", "bn") => Some(include_str!("../../assets/lichess/pieces/alpha/bn.svg")),
        ("alpha", "bp") => Some(include_str!("../../assets/lichess/pieces/alpha/bp.svg")),
        ("anarcandy", "wk") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wk.svg")),
        ("anarcandy", "wq") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wq.svg")),
        ("anarcandy", "wr") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wr.svg")),
        ("anarcandy", "wb") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wb.svg")),
        ("anarcandy", "wn") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wn.svg")),
        ("anarcandy", "wp") => Some(include_str!("../../assets/lichess/pieces/anarcandy/wp.svg")),
        ("anarcandy", "bk") => Some(include_str!("../../assets/lichess/pieces/anarcandy/bk.svg")),
        ("anarcandy", "bq") => Some(include_str!("../../assets/lichess/pieces/anarcandy/bq.svg")),
        ("anarcandy", "br") => Some(include_str!("../../assets/lichess/pieces/anarcandy/br.svg")),
        ("anarcandy", "bb") => Some(include_str!("../../assets/lichess/pieces/anarcandy/bb.svg")),
        ("anarcandy", "bn") => Some(include_str!("../../assets/lichess/pieces/anarcandy/bn.svg")),
        ("anarcandy", "bp") => Some(include_str!("../../assets/lichess/pieces/anarcandy/bp.svg")),
        ("caliente", "wk") => Some(include_str!("../../assets/lichess/pieces/caliente/wk.svg")),
        ("caliente", "wq") => Some(include_str!("../../assets/lichess/pieces/caliente/wq.svg")),
        ("caliente", "wr") => Some(include_str!("../../assets/lichess/pieces/caliente/wr.svg")),
        ("caliente", "wb") => Some(include_str!("../../assets/lichess/pieces/caliente/wb.svg")),
        ("caliente", "wn") => Some(include_str!("../../assets/lichess/pieces/caliente/wn.svg")),
        ("caliente", "wp") => Some(include_str!("../../assets/lichess/pieces/caliente/wp.svg")),
        ("caliente", "bk") => Some(include_str!("../../assets/lichess/pieces/caliente/bk.svg")),
        ("caliente", "bq") => Some(include_str!("../../assets/lichess/pieces/caliente/bq.svg")),
        ("caliente", "br") => Some(include_str!("../../assets/lichess/pieces/caliente/br.svg")),
        ("caliente", "bb") => Some(include_str!("../../assets/lichess/pieces/caliente/bb.svg")),
        ("caliente", "bn") => Some(include_str!("../../assets/lichess/pieces/caliente/bn.svg")),
        ("caliente", "bp") => Some(include_str!("../../assets/lichess/pieces/caliente/bp.svg")),
        ("california", "wk") => Some(include_str!("../../assets/lichess/pieces/california/wk.svg")),
        ("california", "wq") => Some(include_str!("../../assets/lichess/pieces/california/wq.svg")),
        ("california", "wr") => Some(include_str!("../../assets/lichess/pieces/california/wr.svg")),
        ("california", "wb") => Some(include_str!("../../assets/lichess/pieces/california/wb.svg")),
        ("california", "wn") => Some(include_str!("../../assets/lichess/pieces/california/wn.svg")),
        ("california", "wp") => Some(include_str!("../../assets/lichess/pieces/california/wp.svg")),
        ("california", "bk") => Some(include_str!("../../assets/lichess/pieces/california/bk.svg")),
        ("california", "bq") => Some(include_str!("../../assets/lichess/pieces/california/bq.svg")),
        ("california", "br") => Some(include_str!("../../assets/lichess/pieces/california/br.svg")),
        ("california", "bb") => Some(include_str!("../../assets/lichess/pieces/california/bb.svg")),
        ("california", "bn") => Some(include_str!("../../assets/lichess/pieces/california/bn.svg")),
        ("california", "bp") => Some(include_str!("../../assets/lichess/pieces/california/bp.svg")),
        ("cardinal", "wk") => Some(include_str!("../../assets/lichess/pieces/cardinal/wk.svg")),
        ("cardinal", "wq") => Some(include_str!("../../assets/lichess/pieces/cardinal/wq.svg")),
        ("cardinal", "wr") => Some(include_str!("../../assets/lichess/pieces/cardinal/wr.svg")),
        ("cardinal", "wb") => Some(include_str!("../../assets/lichess/pieces/cardinal/wb.svg")),
        ("cardinal", "wn") => Some(include_str!("../../assets/lichess/pieces/cardinal/wn.svg")),
        ("cardinal", "wp") => Some(include_str!("../../assets/lichess/pieces/cardinal/wp.svg")),
        ("cardinal", "bk") => Some(include_str!("../../assets/lichess/pieces/cardinal/bk.svg")),
        ("cardinal", "bq") => Some(include_str!("../../assets/lichess/pieces/cardinal/bq.svg")),
        ("cardinal", "br") => Some(include_str!("../../assets/lichess/pieces/cardinal/br.svg")),
        ("cardinal", "bb") => Some(include_str!("../../assets/lichess/pieces/cardinal/bb.svg")),
        ("cardinal", "bn") => Some(include_str!("../../assets/lichess/pieces/cardinal/bn.svg")),
        ("cardinal", "bp") => Some(include_str!("../../assets/lichess/pieces/cardinal/bp.svg")),
        ("cburnett", "wk") => Some(include_str!("../../assets/lichess/pieces/cburnett/wk.svg")),
        ("cburnett", "wq") => Some(include_str!("../../assets/lichess/pieces/cburnett/wq.svg")),
        ("cburnett", "wr") => Some(include_str!("../../assets/lichess/pieces/cburnett/wr.svg")),
        ("cburnett", "wb") => Some(include_str!("../../assets/lichess/pieces/cburnett/wb.svg")),
        ("cburnett", "wn") => Some(include_str!("../../assets/lichess/pieces/cburnett/wn.svg")),
        ("cburnett", "wp") => Some(include_str!("../../assets/lichess/pieces/cburnett/wp.svg")),
        ("cburnett", "bk") => Some(include_str!("../../assets/lichess/pieces/cburnett/bk.svg")),
        ("cburnett", "bq") => Some(include_str!("../../assets/lichess/pieces/cburnett/bq.svg")),
        ("cburnett", "br") => Some(include_str!("../../assets/lichess/pieces/cburnett/br.svg")),
        ("cburnett", "bb") => Some(include_str!("../../assets/lichess/pieces/cburnett/bb.svg")),
        ("cburnett", "bn") => Some(include_str!("../../assets/lichess/pieces/cburnett/bn.svg")),
        ("cburnett", "bp") => Some(include_str!("../../assets/lichess/pieces/cburnett/bp.svg")),
        ("celtic", "wk") => Some(include_str!("../../assets/lichess/pieces/celtic/wk.svg")),
        ("celtic", "wq") => Some(include_str!("../../assets/lichess/pieces/celtic/wq.svg")),
        ("celtic", "wr") => Some(include_str!("../../assets/lichess/pieces/celtic/wr.svg")),
        ("celtic", "wb") => Some(include_str!("../../assets/lichess/pieces/celtic/wb.svg")),
        ("celtic", "wn") => Some(include_str!("../../assets/lichess/pieces/celtic/wn.svg")),
        ("celtic", "wp") => Some(include_str!("../../assets/lichess/pieces/celtic/wp.svg")),
        ("celtic", "bk") => Some(include_str!("../../assets/lichess/pieces/celtic/bk.svg")),
        ("celtic", "bq") => Some(include_str!("../../assets/lichess/pieces/celtic/bq.svg")),
        ("celtic", "br") => Some(include_str!("../../assets/lichess/pieces/celtic/br.svg")),
        ("celtic", "bb") => Some(include_str!("../../assets/lichess/pieces/celtic/bb.svg")),
        ("celtic", "bn") => Some(include_str!("../../assets/lichess/pieces/celtic/bn.svg")),
        ("celtic", "bp") => Some(include_str!("../../assets/lichess/pieces/celtic/bp.svg")),
        ("chess7", "wk") => Some(include_str!("../../assets/lichess/pieces/chess7/wk.svg")),
        ("chess7", "wq") => Some(include_str!("../../assets/lichess/pieces/chess7/wq.svg")),
        ("chess7", "wr") => Some(include_str!("../../assets/lichess/pieces/chess7/wr.svg")),
        ("chess7", "wb") => Some(include_str!("../../assets/lichess/pieces/chess7/wb.svg")),
        ("chess7", "wn") => Some(include_str!("../../assets/lichess/pieces/chess7/wn.svg")),
        ("chess7", "wp") => Some(include_str!("../../assets/lichess/pieces/chess7/wp.svg")),
        ("chess7", "bk") => Some(include_str!("../../assets/lichess/pieces/chess7/bk.svg")),
        ("chess7", "bq") => Some(include_str!("../../assets/lichess/pieces/chess7/bq.svg")),
        ("chess7", "br") => Some(include_str!("../../assets/lichess/pieces/chess7/br.svg")),
        ("chess7", "bb") => Some(include_str!("../../assets/lichess/pieces/chess7/bb.svg")),
        ("chess7", "bn") => Some(include_str!("../../assets/lichess/pieces/chess7/bn.svg")),
        ("chess7", "bp") => Some(include_str!("../../assets/lichess/pieces/chess7/bp.svg")),
        ("chessboart", "wk") => Some(include_str!("../../assets/lichess/pieces/chessboart/wk.svg")),
        ("chessboart", "wq") => Some(include_str!("../../assets/lichess/pieces/chessboart/wq.svg")),
        ("chessboart", "wr") => Some(include_str!("../../assets/lichess/pieces/chessboart/wr.svg")),
        ("chessboart", "wb") => Some(include_str!("../../assets/lichess/pieces/chessboart/wb.svg")),
        ("chessboart", "wn") => Some(include_str!("../../assets/lichess/pieces/chessboart/wn.svg")),
        ("chessboart", "wp") => Some(include_str!("../../assets/lichess/pieces/chessboart/wp.svg")),
        ("chessboart", "bk") => Some(include_str!("../../assets/lichess/pieces/chessboart/bk.svg")),
        ("chessboart", "bq") => Some(include_str!("../../assets/lichess/pieces/chessboart/bq.svg")),
        ("chessboart", "br") => Some(include_str!("../../assets/lichess/pieces/chessboart/br.svg")),
        ("chessboart", "bb") => Some(include_str!("../../assets/lichess/pieces/chessboart/bb.svg")),
        ("chessboart", "bn") => Some(include_str!("../../assets/lichess/pieces/chessboart/bn.svg")),
        ("chessboart", "bp") => Some(include_str!("../../assets/lichess/pieces/chessboart/bp.svg")),
        ("chessnut", "wk") => Some(include_str!("../../assets/lichess/pieces/chessnut/wk.svg")),
        ("chessnut", "wq") => Some(include_str!("../../assets/lichess/pieces/chessnut/wq.svg")),
        ("chessnut", "wr") => Some(include_str!("../../assets/lichess/pieces/chessnut/wr.svg")),
        ("chessnut", "wb") => Some(include_str!("../../assets/lichess/pieces/chessnut/wb.svg")),
        ("chessnut", "wn") => Some(include_str!("../../assets/lichess/pieces/chessnut/wn.svg")),
        ("chessnut", "wp") => Some(include_str!("../../assets/lichess/pieces/chessnut/wp.svg")),
        ("chessnut", "bk") => Some(include_str!("../../assets/lichess/pieces/chessnut/bk.svg")),
        ("chessnut", "bq") => Some(include_str!("../../assets/lichess/pieces/chessnut/bq.svg")),
        ("chessnut", "br") => Some(include_str!("../../assets/lichess/pieces/chessnut/br.svg")),
        ("chessnut", "bb") => Some(include_str!("../../assets/lichess/pieces/chessnut/bb.svg")),
        ("chessnut", "bn") => Some(include_str!("../../assets/lichess/pieces/chessnut/bn.svg")),
        ("chessnut", "bp") => Some(include_str!("../../assets/lichess/pieces/chessnut/bp.svg")),
        ("companion", "wk") => Some(include_str!("../../assets/lichess/pieces/companion/wk.svg")),
        ("companion", "wq") => Some(include_str!("../../assets/lichess/pieces/companion/wq.svg")),
        ("companion", "wr") => Some(include_str!("../../assets/lichess/pieces/companion/wr.svg")),
        ("companion", "wb") => Some(include_str!("../../assets/lichess/pieces/companion/wb.svg")),
        ("companion", "wn") => Some(include_str!("../../assets/lichess/pieces/companion/wn.svg")),
        ("companion", "wp") => Some(include_str!("../../assets/lichess/pieces/companion/wp.svg")),
        ("companion", "bk") => Some(include_str!("../../assets/lichess/pieces/companion/bk.svg")),
        ("companion", "bq") => Some(include_str!("../../assets/lichess/pieces/companion/bq.svg")),
        ("companion", "br") => Some(include_str!("../../assets/lichess/pieces/companion/br.svg")),
        ("companion", "bb") => Some(include_str!("../../assets/lichess/pieces/companion/bb.svg")),
        ("companion", "bn") => Some(include_str!("../../assets/lichess/pieces/companion/bn.svg")),
        ("companion", "bp") => Some(include_str!("../../assets/lichess/pieces/companion/bp.svg")),
        ("cooke", "wk") => Some(include_str!("../../assets/lichess/pieces/cooke/wk.svg")),
        ("cooke", "wq") => Some(include_str!("../../assets/lichess/pieces/cooke/wq.svg")),
        ("cooke", "wr") => Some(include_str!("../../assets/lichess/pieces/cooke/wr.svg")),
        ("cooke", "wb") => Some(include_str!("../../assets/lichess/pieces/cooke/wb.svg")),
        ("cooke", "wn") => Some(include_str!("../../assets/lichess/pieces/cooke/wn.svg")),
        ("cooke", "wp") => Some(include_str!("../../assets/lichess/pieces/cooke/wp.svg")),
        ("cooke", "bk") => Some(include_str!("../../assets/lichess/pieces/cooke/bk.svg")),
        ("cooke", "bq") => Some(include_str!("../../assets/lichess/pieces/cooke/bq.svg")),
        ("cooke", "br") => Some(include_str!("../../assets/lichess/pieces/cooke/br.svg")),
        ("cooke", "bb") => Some(include_str!("../../assets/lichess/pieces/cooke/bb.svg")),
        ("cooke", "bn") => Some(include_str!("../../assets/lichess/pieces/cooke/bn.svg")),
        ("cooke", "bp") => Some(include_str!("../../assets/lichess/pieces/cooke/bp.svg")),
        ("disguised", "wk") => Some(include_str!("../../assets/lichess/pieces/disguised/wk.svg")),
        ("disguised", "wq") => Some(include_str!("../../assets/lichess/pieces/disguised/wq.svg")),
        ("disguised", "wr") => Some(include_str!("../../assets/lichess/pieces/disguised/wr.svg")),
        ("disguised", "wb") => Some(include_str!("../../assets/lichess/pieces/disguised/wb.svg")),
        ("disguised", "wn") => Some(include_str!("../../assets/lichess/pieces/disguised/wn.svg")),
        ("disguised", "wp") => Some(include_str!("../../assets/lichess/pieces/disguised/wp.svg")),
        ("disguised", "bk") => Some(include_str!("../../assets/lichess/pieces/disguised/bk.svg")),
        ("disguised", "bq") => Some(include_str!("../../assets/lichess/pieces/disguised/bq.svg")),
        ("disguised", "br") => Some(include_str!("../../assets/lichess/pieces/disguised/br.svg")),
        ("disguised", "bb") => Some(include_str!("../../assets/lichess/pieces/disguised/bb.svg")),
        ("disguised", "bn") => Some(include_str!("../../assets/lichess/pieces/disguised/bn.svg")),
        ("disguised", "bp") => Some(include_str!("../../assets/lichess/pieces/disguised/bp.svg")),
        ("dubrovny", "wk") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wk.svg")),
        ("dubrovny", "wq") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wq.svg")),
        ("dubrovny", "wr") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wr.svg")),
        ("dubrovny", "wb") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wb.svg")),
        ("dubrovny", "wn") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wn.svg")),
        ("dubrovny", "wp") => Some(include_str!("../../assets/lichess/pieces/dubrovny/wp.svg")),
        ("dubrovny", "bk") => Some(include_str!("../../assets/lichess/pieces/dubrovny/bk.svg")),
        ("dubrovny", "bq") => Some(include_str!("../../assets/lichess/pieces/dubrovny/bq.svg")),
        ("dubrovny", "br") => Some(include_str!("../../assets/lichess/pieces/dubrovny/br.svg")),
        ("dubrovny", "bb") => Some(include_str!("../../assets/lichess/pieces/dubrovny/bb.svg")),
        ("dubrovny", "bn") => Some(include_str!("../../assets/lichess/pieces/dubrovny/bn.svg")),
        ("dubrovny", "bp") => Some(include_str!("../../assets/lichess/pieces/dubrovny/bp.svg")),
        ("fantasy", "wk") => Some(include_str!("../../assets/lichess/pieces/fantasy/wk.svg")),
        ("fantasy", "wq") => Some(include_str!("../../assets/lichess/pieces/fantasy/wq.svg")),
        ("fantasy", "wr") => Some(include_str!("../../assets/lichess/pieces/fantasy/wr.svg")),
        ("fantasy", "wb") => Some(include_str!("../../assets/lichess/pieces/fantasy/wb.svg")),
        ("fantasy", "wn") => Some(include_str!("../../assets/lichess/pieces/fantasy/wn.svg")),
        ("fantasy", "wp") => Some(include_str!("../../assets/lichess/pieces/fantasy/wp.svg")),
        ("fantasy", "bk") => Some(include_str!("../../assets/lichess/pieces/fantasy/bk.svg")),
        ("fantasy", "bq") => Some(include_str!("../../assets/lichess/pieces/fantasy/bq.svg")),
        ("fantasy", "br") => Some(include_str!("../../assets/lichess/pieces/fantasy/br.svg")),
        ("fantasy", "bb") => Some(include_str!("../../assets/lichess/pieces/fantasy/bb.svg")),
        ("fantasy", "bn") => Some(include_str!("../../assets/lichess/pieces/fantasy/bn.svg")),
        ("fantasy", "bp") => Some(include_str!("../../assets/lichess/pieces/fantasy/bp.svg")),
        ("firi", "wk") => Some(include_str!("../../assets/lichess/pieces/firi/wk.svg")),
        ("firi", "wq") => Some(include_str!("../../assets/lichess/pieces/firi/wq.svg")),
        ("firi", "wr") => Some(include_str!("../../assets/lichess/pieces/firi/wr.svg")),
        ("firi", "wb") => Some(include_str!("../../assets/lichess/pieces/firi/wb.svg")),
        ("firi", "wn") => Some(include_str!("../../assets/lichess/pieces/firi/wn.svg")),
        ("firi", "wp") => Some(include_str!("../../assets/lichess/pieces/firi/wp.svg")),
        ("firi", "bk") => Some(include_str!("../../assets/lichess/pieces/firi/bk.svg")),
        ("firi", "bq") => Some(include_str!("../../assets/lichess/pieces/firi/bq.svg")),
        ("firi", "br") => Some(include_str!("../../assets/lichess/pieces/firi/br.svg")),
        ("firi", "bb") => Some(include_str!("../../assets/lichess/pieces/firi/bb.svg")),
        ("firi", "bn") => Some(include_str!("../../assets/lichess/pieces/firi/bn.svg")),
        ("firi", "bp") => Some(include_str!("../../assets/lichess/pieces/firi/bp.svg")),
        ("fresca", "wk") => Some(include_str!("../../assets/lichess/pieces/fresca/wk.svg")),
        ("fresca", "wq") => Some(include_str!("../../assets/lichess/pieces/fresca/wq.svg")),
        ("fresca", "wr") => Some(include_str!("../../assets/lichess/pieces/fresca/wr.svg")),
        ("fresca", "wb") => Some(include_str!("../../assets/lichess/pieces/fresca/wb.svg")),
        ("fresca", "wn") => Some(include_str!("../../assets/lichess/pieces/fresca/wn.svg")),
        ("fresca", "wp") => Some(include_str!("../../assets/lichess/pieces/fresca/wp.svg")),
        ("fresca", "bk") => Some(include_str!("../../assets/lichess/pieces/fresca/bk.svg")),
        ("fresca", "bq") => Some(include_str!("../../assets/lichess/pieces/fresca/bq.svg")),
        ("fresca", "br") => Some(include_str!("../../assets/lichess/pieces/fresca/br.svg")),
        ("fresca", "bb") => Some(include_str!("../../assets/lichess/pieces/fresca/bb.svg")),
        ("fresca", "bn") => Some(include_str!("../../assets/lichess/pieces/fresca/bn.svg")),
        ("fresca", "bp") => Some(include_str!("../../assets/lichess/pieces/fresca/bp.svg")),
        ("gioco", "wk") => Some(include_str!("../../assets/lichess/pieces/gioco/wk.svg")),
        ("gioco", "wq") => Some(include_str!("../../assets/lichess/pieces/gioco/wq.svg")),
        ("gioco", "wr") => Some(include_str!("../../assets/lichess/pieces/gioco/wr.svg")),
        ("gioco", "wb") => Some(include_str!("../../assets/lichess/pieces/gioco/wb.svg")),
        ("gioco", "wn") => Some(include_str!("../../assets/lichess/pieces/gioco/wn.svg")),
        ("gioco", "wp") => Some(include_str!("../../assets/lichess/pieces/gioco/wp.svg")),
        ("gioco", "bk") => Some(include_str!("../../assets/lichess/pieces/gioco/bk.svg")),
        ("gioco", "bq") => Some(include_str!("../../assets/lichess/pieces/gioco/bq.svg")),
        ("gioco", "br") => Some(include_str!("../../assets/lichess/pieces/gioco/br.svg")),
        ("gioco", "bb") => Some(include_str!("../../assets/lichess/pieces/gioco/bb.svg")),
        ("gioco", "bn") => Some(include_str!("../../assets/lichess/pieces/gioco/bn.svg")),
        ("gioco", "bp") => Some(include_str!("../../assets/lichess/pieces/gioco/bp.svg")),
        ("governor", "wk") => Some(include_str!("../../assets/lichess/pieces/governor/wk.svg")),
        ("governor", "wq") => Some(include_str!("../../assets/lichess/pieces/governor/wq.svg")),
        ("governor", "wr") => Some(include_str!("../../assets/lichess/pieces/governor/wr.svg")),
        ("governor", "wb") => Some(include_str!("../../assets/lichess/pieces/governor/wb.svg")),
        ("governor", "wn") => Some(include_str!("../../assets/lichess/pieces/governor/wn.svg")),
        ("governor", "wp") => Some(include_str!("../../assets/lichess/pieces/governor/wp.svg")),
        ("governor", "bk") => Some(include_str!("../../assets/lichess/pieces/governor/bk.svg")),
        ("governor", "bq") => Some(include_str!("../../assets/lichess/pieces/governor/bq.svg")),
        ("governor", "br") => Some(include_str!("../../assets/lichess/pieces/governor/br.svg")),
        ("governor", "bb") => Some(include_str!("../../assets/lichess/pieces/governor/bb.svg")),
        ("governor", "bn") => Some(include_str!("../../assets/lichess/pieces/governor/bn.svg")),
        ("governor", "bp") => Some(include_str!("../../assets/lichess/pieces/governor/bp.svg")),
        ("horsey", "wk") => Some(include_str!("../../assets/lichess/pieces/horsey/wk.svg")),
        ("horsey", "wq") => Some(include_str!("../../assets/lichess/pieces/horsey/wq.svg")),
        ("horsey", "wr") => Some(include_str!("../../assets/lichess/pieces/horsey/wr.svg")),
        ("horsey", "wb") => Some(include_str!("../../assets/lichess/pieces/horsey/wb.svg")),
        ("horsey", "wn") => Some(include_str!("../../assets/lichess/pieces/horsey/wn.svg")),
        ("horsey", "wp") => Some(include_str!("../../assets/lichess/pieces/horsey/wp.svg")),
        ("horsey", "bk") => Some(include_str!("../../assets/lichess/pieces/horsey/bk.svg")),
        ("horsey", "bq") => Some(include_str!("../../assets/lichess/pieces/horsey/bq.svg")),
        ("horsey", "br") => Some(include_str!("../../assets/lichess/pieces/horsey/br.svg")),
        ("horsey", "bb") => Some(include_str!("../../assets/lichess/pieces/horsey/bb.svg")),
        ("horsey", "bn") => Some(include_str!("../../assets/lichess/pieces/horsey/bn.svg")),
        ("horsey", "bp") => Some(include_str!("../../assets/lichess/pieces/horsey/bp.svg")),
        ("icpieces", "wk") => Some(include_str!("../../assets/lichess/pieces/icpieces/wk.svg")),
        ("icpieces", "wq") => Some(include_str!("../../assets/lichess/pieces/icpieces/wq.svg")),
        ("icpieces", "wr") => Some(include_str!("../../assets/lichess/pieces/icpieces/wr.svg")),
        ("icpieces", "wb") => Some(include_str!("../../assets/lichess/pieces/icpieces/wb.svg")),
        ("icpieces", "wn") => Some(include_str!("../../assets/lichess/pieces/icpieces/wn.svg")),
        ("icpieces", "wp") => Some(include_str!("../../assets/lichess/pieces/icpieces/wp.svg")),
        ("icpieces", "bk") => Some(include_str!("../../assets/lichess/pieces/icpieces/bk.svg")),
        ("icpieces", "bq") => Some(include_str!("../../assets/lichess/pieces/icpieces/bq.svg")),
        ("icpieces", "br") => Some(include_str!("../../assets/lichess/pieces/icpieces/br.svg")),
        ("icpieces", "bb") => Some(include_str!("../../assets/lichess/pieces/icpieces/bb.svg")),
        ("icpieces", "bn") => Some(include_str!("../../assets/lichess/pieces/icpieces/bn.svg")),
        ("icpieces", "bp") => Some(include_str!("../../assets/lichess/pieces/icpieces/bp.svg")),
        ("kiwen-suwi", "wk") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wk.svg")),
        ("kiwen-suwi", "wq") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wq.svg")),
        ("kiwen-suwi", "wr") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wr.svg")),
        ("kiwen-suwi", "wb") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wb.svg")),
        ("kiwen-suwi", "wn") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wn.svg")),
        ("kiwen-suwi", "wp") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/wp.svg")),
        ("kiwen-suwi", "bk") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/bk.svg")),
        ("kiwen-suwi", "bq") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/bq.svg")),
        ("kiwen-suwi", "br") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/br.svg")),
        ("kiwen-suwi", "bb") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/bb.svg")),
        ("kiwen-suwi", "bn") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/bn.svg")),
        ("kiwen-suwi", "bp") => Some(include_str!("../../assets/lichess/pieces/kiwen-suwi/bp.svg")),
        ("kosal", "wk") => Some(include_str!("../../assets/lichess/pieces/kosal/wk.svg")),
        ("kosal", "wq") => Some(include_str!("../../assets/lichess/pieces/kosal/wq.svg")),
        ("kosal", "wr") => Some(include_str!("../../assets/lichess/pieces/kosal/wr.svg")),
        ("kosal", "wb") => Some(include_str!("../../assets/lichess/pieces/kosal/wb.svg")),
        ("kosal", "wn") => Some(include_str!("../../assets/lichess/pieces/kosal/wn.svg")),
        ("kosal", "wp") => Some(include_str!("../../assets/lichess/pieces/kosal/wp.svg")),
        ("kosal", "bk") => Some(include_str!("../../assets/lichess/pieces/kosal/bk.svg")),
        ("kosal", "bq") => Some(include_str!("../../assets/lichess/pieces/kosal/bq.svg")),
        ("kosal", "br") => Some(include_str!("../../assets/lichess/pieces/kosal/br.svg")),
        ("kosal", "bb") => Some(include_str!("../../assets/lichess/pieces/kosal/bb.svg")),
        ("kosal", "bn") => Some(include_str!("../../assets/lichess/pieces/kosal/bn.svg")),
        ("kosal", "bp") => Some(include_str!("../../assets/lichess/pieces/kosal/bp.svg")),
        ("leipzig", "wk") => Some(include_str!("../../assets/lichess/pieces/leipzig/wk.svg")),
        ("leipzig", "wq") => Some(include_str!("../../assets/lichess/pieces/leipzig/wq.svg")),
        ("leipzig", "wr") => Some(include_str!("../../assets/lichess/pieces/leipzig/wr.svg")),
        ("leipzig", "wb") => Some(include_str!("../../assets/lichess/pieces/leipzig/wb.svg")),
        ("leipzig", "wn") => Some(include_str!("../../assets/lichess/pieces/leipzig/wn.svg")),
        ("leipzig", "wp") => Some(include_str!("../../assets/lichess/pieces/leipzig/wp.svg")),
        ("leipzig", "bk") => Some(include_str!("../../assets/lichess/pieces/leipzig/bk.svg")),
        ("leipzig", "bq") => Some(include_str!("../../assets/lichess/pieces/leipzig/bq.svg")),
        ("leipzig", "br") => Some(include_str!("../../assets/lichess/pieces/leipzig/br.svg")),
        ("leipzig", "bb") => Some(include_str!("../../assets/lichess/pieces/leipzig/bb.svg")),
        ("leipzig", "bn") => Some(include_str!("../../assets/lichess/pieces/leipzig/bn.svg")),
        ("leipzig", "bp") => Some(include_str!("../../assets/lichess/pieces/leipzig/bp.svg")),
        ("letter", "wk") => Some(include_str!("../../assets/lichess/pieces/letter/wk.svg")),
        ("letter", "wq") => Some(include_str!("../../assets/lichess/pieces/letter/wq.svg")),
        ("letter", "wr") => Some(include_str!("../../assets/lichess/pieces/letter/wr.svg")),
        ("letter", "wb") => Some(include_str!("../../assets/lichess/pieces/letter/wb.svg")),
        ("letter", "wn") => Some(include_str!("../../assets/lichess/pieces/letter/wn.svg")),
        ("letter", "wp") => Some(include_str!("../../assets/lichess/pieces/letter/wp.svg")),
        ("letter", "bk") => Some(include_str!("../../assets/lichess/pieces/letter/bk.svg")),
        ("letter", "bq") => Some(include_str!("../../assets/lichess/pieces/letter/bq.svg")),
        ("letter", "br") => Some(include_str!("../../assets/lichess/pieces/letter/br.svg")),
        ("letter", "bb") => Some(include_str!("../../assets/lichess/pieces/letter/bb.svg")),
        ("letter", "bn") => Some(include_str!("../../assets/lichess/pieces/letter/bn.svg")),
        ("letter", "bp") => Some(include_str!("../../assets/lichess/pieces/letter/bp.svg")),
        ("maestro", "wk") => Some(include_str!("../../assets/lichess/pieces/maestro/wk.svg")),
        ("maestro", "wq") => Some(include_str!("../../assets/lichess/pieces/maestro/wq.svg")),
        ("maestro", "wr") => Some(include_str!("../../assets/lichess/pieces/maestro/wr.svg")),
        ("maestro", "wb") => Some(include_str!("../../assets/lichess/pieces/maestro/wb.svg")),
        ("maestro", "wn") => Some(include_str!("../../assets/lichess/pieces/maestro/wn.svg")),
        ("maestro", "wp") => Some(include_str!("../../assets/lichess/pieces/maestro/wp.svg")),
        ("maestro", "bk") => Some(include_str!("../../assets/lichess/pieces/maestro/bk.svg")),
        ("maestro", "bq") => Some(include_str!("../../assets/lichess/pieces/maestro/bq.svg")),
        ("maestro", "br") => Some(include_str!("../../assets/lichess/pieces/maestro/br.svg")),
        ("maestro", "bb") => Some(include_str!("../../assets/lichess/pieces/maestro/bb.svg")),
        ("maestro", "bn") => Some(include_str!("../../assets/lichess/pieces/maestro/bn.svg")),
        ("maestro", "bp") => Some(include_str!("../../assets/lichess/pieces/maestro/bp.svg")),
        ("merida", "wk") => Some(include_str!("../../assets/lichess/pieces/merida/wk.svg")),
        ("merida", "wq") => Some(include_str!("../../assets/lichess/pieces/merida/wq.svg")),
        ("merida", "wr") => Some(include_str!("../../assets/lichess/pieces/merida/wr.svg")),
        ("merida", "wb") => Some(include_str!("../../assets/lichess/pieces/merida/wb.svg")),
        ("merida", "wn") => Some(include_str!("../../assets/lichess/pieces/merida/wn.svg")),
        ("merida", "wp") => Some(include_str!("../../assets/lichess/pieces/merida/wp.svg")),
        ("merida", "bk") => Some(include_str!("../../assets/lichess/pieces/merida/bk.svg")),
        ("merida", "bq") => Some(include_str!("../../assets/lichess/pieces/merida/bq.svg")),
        ("merida", "br") => Some(include_str!("../../assets/lichess/pieces/merida/br.svg")),
        ("merida", "bb") => Some(include_str!("../../assets/lichess/pieces/merida/bb.svg")),
        ("merida", "bn") => Some(include_str!("../../assets/lichess/pieces/merida/bn.svg")),
        ("merida", "bp") => Some(include_str!("../../assets/lichess/pieces/merida/bp.svg")),
        ("minimal-warmth", "wk") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wk.svg")),
        ("minimal-warmth", "wq") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wq.svg")),
        ("minimal-warmth", "wr") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wr.svg")),
        ("minimal-warmth", "wb") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wb.svg")),
        ("minimal-warmth", "wn") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wn.svg")),
        ("minimal-warmth", "wp") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/wp.svg")),
        ("minimal-warmth", "bk") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/bk.svg")),
        ("minimal-warmth", "bq") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/bq.svg")),
        ("minimal-warmth", "br") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/br.svg")),
        ("minimal-warmth", "bb") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/bb.svg")),
        ("minimal-warmth", "bn") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/bn.svg")),
        ("minimal-warmth", "bp") => Some(include_str!("../../assets/lichess/pieces/minimal-warmth/bp.svg")),
        ("monarchy", "wk") => Some(include_str!("../../assets/lichess/pieces/monarchy/wk.svg")),
        ("monarchy", "wq") => Some(include_str!("../../assets/lichess/pieces/monarchy/wq.svg")),
        ("monarchy", "wr") => Some(include_str!("../../assets/lichess/pieces/monarchy/wr.svg")),
        ("monarchy", "wb") => Some(include_str!("../../assets/lichess/pieces/monarchy/wb.svg")),
        ("monarchy", "wn") => Some(include_str!("../../assets/lichess/pieces/monarchy/wn.svg")),
        ("monarchy", "wp") => Some(include_str!("../../assets/lichess/pieces/monarchy/wp.svg")),
        ("monarchy", "bk") => Some(include_str!("../../assets/lichess/pieces/monarchy/bk.svg")),
        ("monarchy", "bq") => Some(include_str!("../../assets/lichess/pieces/monarchy/bq.svg")),
        ("monarchy", "br") => Some(include_str!("../../assets/lichess/pieces/monarchy/br.svg")),
        ("monarchy", "bb") => Some(include_str!("../../assets/lichess/pieces/monarchy/bb.svg")),
        ("monarchy", "bn") => Some(include_str!("../../assets/lichess/pieces/monarchy/bn.svg")),
        ("monarchy", "bp") => Some(include_str!("../../assets/lichess/pieces/monarchy/bp.svg")),
        ("mono", "wk") => Some(include_str!("../../assets/lichess/pieces/mono/wk.svg")),
        ("mono", "wq") => Some(include_str!("../../assets/lichess/pieces/mono/wq.svg")),
        ("mono", "wr") => Some(include_str!("../../assets/lichess/pieces/mono/wr.svg")),
        ("mono", "wb") => Some(include_str!("../../assets/lichess/pieces/mono/wb.svg")),
        ("mono", "wn") => Some(include_str!("../../assets/lichess/pieces/mono/wn.svg")),
        ("mono", "wp") => Some(include_str!("../../assets/lichess/pieces/mono/wp.svg")),
        ("mono", "bk") => Some(include_str!("../../assets/lichess/pieces/mono/bk.svg")),
        ("mono", "bq") => Some(include_str!("../../assets/lichess/pieces/mono/bq.svg")),
        ("mono", "br") => Some(include_str!("../../assets/lichess/pieces/mono/br.svg")),
        ("mono", "bb") => Some(include_str!("../../assets/lichess/pieces/mono/bb.svg")),
        ("mono", "bn") => Some(include_str!("../../assets/lichess/pieces/mono/bn.svg")),
        ("mono", "bp") => Some(include_str!("../../assets/lichess/pieces/mono/bp.svg")),
        ("mpchess", "wk") => Some(include_str!("../../assets/lichess/pieces/mpchess/wk.svg")),
        ("mpchess", "wq") => Some(include_str!("../../assets/lichess/pieces/mpchess/wq.svg")),
        ("mpchess", "wr") => Some(include_str!("../../assets/lichess/pieces/mpchess/wr.svg")),
        ("mpchess", "wb") => Some(include_str!("../../assets/lichess/pieces/mpchess/wb.svg")),
        ("mpchess", "wn") => Some(include_str!("../../assets/lichess/pieces/mpchess/wn.svg")),
        ("mpchess", "wp") => Some(include_str!("../../assets/lichess/pieces/mpchess/wp.svg")),
        ("mpchess", "bk") => Some(include_str!("../../assets/lichess/pieces/mpchess/bk.svg")),
        ("mpchess", "bq") => Some(include_str!("../../assets/lichess/pieces/mpchess/bq.svg")),
        ("mpchess", "br") => Some(include_str!("../../assets/lichess/pieces/mpchess/br.svg")),
        ("mpchess", "bb") => Some(include_str!("../../assets/lichess/pieces/mpchess/bb.svg")),
        ("mpchess", "bn") => Some(include_str!("../../assets/lichess/pieces/mpchess/bn.svg")),
        ("mpchess", "bp") => Some(include_str!("../../assets/lichess/pieces/mpchess/bp.svg")),
        ("papercut", "wk") => Some(include_str!("../../assets/lichess/pieces/papercut/wk.svg")),
        ("papercut", "wq") => Some(include_str!("../../assets/lichess/pieces/papercut/wq.svg")),
        ("papercut", "wr") => Some(include_str!("../../assets/lichess/pieces/papercut/wr.svg")),
        ("papercut", "wb") => Some(include_str!("../../assets/lichess/pieces/papercut/wb.svg")),
        ("papercut", "wn") => Some(include_str!("../../assets/lichess/pieces/papercut/wn.svg")),
        ("papercut", "wp") => Some(include_str!("../../assets/lichess/pieces/papercut/wp.svg")),
        ("papercut", "bk") => Some(include_str!("../../assets/lichess/pieces/papercut/bk.svg")),
        ("papercut", "bq") => Some(include_str!("../../assets/lichess/pieces/papercut/bq.svg")),
        ("papercut", "br") => Some(include_str!("../../assets/lichess/pieces/papercut/br.svg")),
        ("papercut", "bb") => Some(include_str!("../../assets/lichess/pieces/papercut/bb.svg")),
        ("papercut", "bn") => Some(include_str!("../../assets/lichess/pieces/papercut/bn.svg")),
        ("papercut", "bp") => Some(include_str!("../../assets/lichess/pieces/papercut/bp.svg")),
        ("pirouetti", "wk") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wk.svg")),
        ("pirouetti", "wq") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wq.svg")),
        ("pirouetti", "wr") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wr.svg")),
        ("pirouetti", "wb") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wb.svg")),
        ("pirouetti", "wn") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wn.svg")),
        ("pirouetti", "wp") => Some(include_str!("../../assets/lichess/pieces/pirouetti/wp.svg")),
        ("pirouetti", "bk") => Some(include_str!("../../assets/lichess/pieces/pirouetti/bk.svg")),
        ("pirouetti", "bq") => Some(include_str!("../../assets/lichess/pieces/pirouetti/bq.svg")),
        ("pirouetti", "br") => Some(include_str!("../../assets/lichess/pieces/pirouetti/br.svg")),
        ("pirouetti", "bb") => Some(include_str!("../../assets/lichess/pieces/pirouetti/bb.svg")),
        ("pirouetti", "bn") => Some(include_str!("../../assets/lichess/pieces/pirouetti/bn.svg")),
        ("pirouetti", "bp") => Some(include_str!("../../assets/lichess/pieces/pirouetti/bp.svg")),
        ("pixel", "wk") => Some(include_str!("../../assets/lichess/pieces/pixel/wk.svg")),
        ("pixel", "wq") => Some(include_str!("../../assets/lichess/pieces/pixel/wq.svg")),
        ("pixel", "wr") => Some(include_str!("../../assets/lichess/pieces/pixel/wr.svg")),
        ("pixel", "wb") => Some(include_str!("../../assets/lichess/pieces/pixel/wb.svg")),
        ("pixel", "wn") => Some(include_str!("../../assets/lichess/pieces/pixel/wn.svg")),
        ("pixel", "wp") => Some(include_str!("../../assets/lichess/pieces/pixel/wp.svg")),
        ("pixel", "bk") => Some(include_str!("../../assets/lichess/pieces/pixel/bk.svg")),
        ("pixel", "bq") => Some(include_str!("../../assets/lichess/pieces/pixel/bq.svg")),
        ("pixel", "br") => Some(include_str!("../../assets/lichess/pieces/pixel/br.svg")),
        ("pixel", "bb") => Some(include_str!("../../assets/lichess/pieces/pixel/bb.svg")),
        ("pixel", "bn") => Some(include_str!("../../assets/lichess/pieces/pixel/bn.svg")),
        ("pixel", "bp") => Some(include_str!("../../assets/lichess/pieces/pixel/bp.svg")),
        ("reillycraig", "wk") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wk.svg")),
        ("reillycraig", "wq") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wq.svg")),
        ("reillycraig", "wr") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wr.svg")),
        ("reillycraig", "wb") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wb.svg")),
        ("reillycraig", "wn") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wn.svg")),
        ("reillycraig", "wp") => Some(include_str!("../../assets/lichess/pieces/reillycraig/wp.svg")),
        ("reillycraig", "bk") => Some(include_str!("../../assets/lichess/pieces/reillycraig/bk.svg")),
        ("reillycraig", "bq") => Some(include_str!("../../assets/lichess/pieces/reillycraig/bq.svg")),
        ("reillycraig", "br") => Some(include_str!("../../assets/lichess/pieces/reillycraig/br.svg")),
        ("reillycraig", "bb") => Some(include_str!("../../assets/lichess/pieces/reillycraig/bb.svg")),
        ("reillycraig", "bn") => Some(include_str!("../../assets/lichess/pieces/reillycraig/bn.svg")),
        ("reillycraig", "bp") => Some(include_str!("../../assets/lichess/pieces/reillycraig/bp.svg")),
        ("rhosgfx", "wk") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wk.svg")),
        ("rhosgfx", "wq") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wq.svg")),
        ("rhosgfx", "wr") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wr.svg")),
        ("rhosgfx", "wb") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wb.svg")),
        ("rhosgfx", "wn") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wn.svg")),
        ("rhosgfx", "wp") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/wp.svg")),
        ("rhosgfx", "bk") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/bk.svg")),
        ("rhosgfx", "bq") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/bq.svg")),
        ("rhosgfx", "br") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/br.svg")),
        ("rhosgfx", "bb") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/bb.svg")),
        ("rhosgfx", "bn") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/bn.svg")),
        ("rhosgfx", "bp") => Some(include_str!("../../assets/lichess/pieces/rhosgfx/bp.svg")),
        ("riohacha", "wk") => Some(include_str!("../../assets/lichess/pieces/riohacha/wk.svg")),
        ("riohacha", "wq") => Some(include_str!("../../assets/lichess/pieces/riohacha/wq.svg")),
        ("riohacha", "wr") => Some(include_str!("../../assets/lichess/pieces/riohacha/wr.svg")),
        ("riohacha", "wb") => Some(include_str!("../../assets/lichess/pieces/riohacha/wb.svg")),
        ("riohacha", "wn") => Some(include_str!("../../assets/lichess/pieces/riohacha/wn.svg")),
        ("riohacha", "wp") => Some(include_str!("../../assets/lichess/pieces/riohacha/wp.svg")),
        ("riohacha", "bk") => Some(include_str!("../../assets/lichess/pieces/riohacha/bk.svg")),
        ("riohacha", "bq") => Some(include_str!("../../assets/lichess/pieces/riohacha/bq.svg")),
        ("riohacha", "br") => Some(include_str!("../../assets/lichess/pieces/riohacha/br.svg")),
        ("riohacha", "bb") => Some(include_str!("../../assets/lichess/pieces/riohacha/bb.svg")),
        ("riohacha", "bn") => Some(include_str!("../../assets/lichess/pieces/riohacha/bn.svg")),
        ("riohacha", "bp") => Some(include_str!("../../assets/lichess/pieces/riohacha/bp.svg")),
        ("shahi-ivory-brown", "wk") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wk.svg")),
        ("shahi-ivory-brown", "wq") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wq.svg")),
        ("shahi-ivory-brown", "wr") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wr.svg")),
        ("shahi-ivory-brown", "wb") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wb.svg")),
        ("shahi-ivory-brown", "wn") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wn.svg")),
        ("shahi-ivory-brown", "wp") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/wp.svg")),
        ("shahi-ivory-brown", "bk") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bk.svg")),
        ("shahi-ivory-brown", "bq") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bq.svg")),
        ("shahi-ivory-brown", "br") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/br.svg")),
        ("shahi-ivory-brown", "bb") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bb.svg")),
        ("shahi-ivory-brown", "bn") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bn.svg")),
        ("shahi-ivory-brown", "bp") => Some(include_str!("../../assets/lichess/pieces/shahi-ivory-brown/bp.svg")),
        ("shapes", "wk") => Some(include_str!("../../assets/lichess/pieces/shapes/wk.svg")),
        ("shapes", "wq") => Some(include_str!("../../assets/lichess/pieces/shapes/wq.svg")),
        ("shapes", "wr") => Some(include_str!("../../assets/lichess/pieces/shapes/wr.svg")),
        ("shapes", "wb") => Some(include_str!("../../assets/lichess/pieces/shapes/wb.svg")),
        ("shapes", "wn") => Some(include_str!("../../assets/lichess/pieces/shapes/wn.svg")),
        ("shapes", "wp") => Some(include_str!("../../assets/lichess/pieces/shapes/wp.svg")),
        ("shapes", "bk") => Some(include_str!("../../assets/lichess/pieces/shapes/bk.svg")),
        ("shapes", "bq") => Some(include_str!("../../assets/lichess/pieces/shapes/bq.svg")),
        ("shapes", "br") => Some(include_str!("../../assets/lichess/pieces/shapes/br.svg")),
        ("shapes", "bb") => Some(include_str!("../../assets/lichess/pieces/shapes/bb.svg")),
        ("shapes", "bn") => Some(include_str!("../../assets/lichess/pieces/shapes/bn.svg")),
        ("shapes", "bp") => Some(include_str!("../../assets/lichess/pieces/shapes/bp.svg")),
        ("spatial", "wk") => Some(include_str!("../../assets/lichess/pieces/spatial/wk.svg")),
        ("spatial", "wq") => Some(include_str!("../../assets/lichess/pieces/spatial/wq.svg")),
        ("spatial", "wr") => Some(include_str!("../../assets/lichess/pieces/spatial/wr.svg")),
        ("spatial", "wb") => Some(include_str!("../../assets/lichess/pieces/spatial/wb.svg")),
        ("spatial", "wn") => Some(include_str!("../../assets/lichess/pieces/spatial/wn.svg")),
        ("spatial", "wp") => Some(include_str!("../../assets/lichess/pieces/spatial/wp.svg")),
        ("spatial", "bk") => Some(include_str!("../../assets/lichess/pieces/spatial/bk.svg")),
        ("spatial", "bq") => Some(include_str!("../../assets/lichess/pieces/spatial/bq.svg")),
        ("spatial", "br") => Some(include_str!("../../assets/lichess/pieces/spatial/br.svg")),
        ("spatial", "bb") => Some(include_str!("../../assets/lichess/pieces/spatial/bb.svg")),
        ("spatial", "bn") => Some(include_str!("../../assets/lichess/pieces/spatial/bn.svg")),
        ("spatial", "bp") => Some(include_str!("../../assets/lichess/pieces/spatial/bp.svg")),
        ("staunty", "wk") => Some(include_str!("../../assets/lichess/pieces/staunty/wk.svg")),
        ("staunty", "wq") => Some(include_str!("../../assets/lichess/pieces/staunty/wq.svg")),
        ("staunty", "wr") => Some(include_str!("../../assets/lichess/pieces/staunty/wr.svg")),
        ("staunty", "wb") => Some(include_str!("../../assets/lichess/pieces/staunty/wb.svg")),
        ("staunty", "wn") => Some(include_str!("../../assets/lichess/pieces/staunty/wn.svg")),
        ("staunty", "wp") => Some(include_str!("../../assets/lichess/pieces/staunty/wp.svg")),
        ("staunty", "bk") => Some(include_str!("../../assets/lichess/pieces/staunty/bk.svg")),
        ("staunty", "bq") => Some(include_str!("../../assets/lichess/pieces/staunty/bq.svg")),
        ("staunty", "br") => Some(include_str!("../../assets/lichess/pieces/staunty/br.svg")),
        ("staunty", "bb") => Some(include_str!("../../assets/lichess/pieces/staunty/bb.svg")),
        ("staunty", "bn") => Some(include_str!("../../assets/lichess/pieces/staunty/bn.svg")),
        ("staunty", "bp") => Some(include_str!("../../assets/lichess/pieces/staunty/bp.svg")),
        ("tatiana", "wk") => Some(include_str!("../../assets/lichess/pieces/tatiana/wk.svg")),
        ("tatiana", "wq") => Some(include_str!("../../assets/lichess/pieces/tatiana/wq.svg")),
        ("tatiana", "wr") => Some(include_str!("../../assets/lichess/pieces/tatiana/wr.svg")),
        ("tatiana", "wb") => Some(include_str!("../../assets/lichess/pieces/tatiana/wb.svg")),
        ("tatiana", "wn") => Some(include_str!("../../assets/lichess/pieces/tatiana/wn.svg")),
        ("tatiana", "wp") => Some(include_str!("../../assets/lichess/pieces/tatiana/wp.svg")),
        ("tatiana", "bk") => Some(include_str!("../../assets/lichess/pieces/tatiana/bk.svg")),
        ("tatiana", "bq") => Some(include_str!("../../assets/lichess/pieces/tatiana/bq.svg")),
        ("tatiana", "br") => Some(include_str!("../../assets/lichess/pieces/tatiana/br.svg")),
        ("tatiana", "bb") => Some(include_str!("../../assets/lichess/pieces/tatiana/bb.svg")),
        ("tatiana", "bn") => Some(include_str!("../../assets/lichess/pieces/tatiana/bn.svg")),
        ("tatiana", "bp") => Some(include_str!("../../assets/lichess/pieces/tatiana/bp.svg")),
        ("totoy", "wk") => Some(include_str!("../../assets/lichess/pieces/totoy/wk.svg")),
        ("totoy", "wq") => Some(include_str!("../../assets/lichess/pieces/totoy/wq.svg")),
        ("totoy", "wr") => Some(include_str!("../../assets/lichess/pieces/totoy/wr.svg")),
        ("totoy", "wb") => Some(include_str!("../../assets/lichess/pieces/totoy/wb.svg")),
        ("totoy", "wn") => Some(include_str!("../../assets/lichess/pieces/totoy/wn.svg")),
        ("totoy", "wp") => Some(include_str!("../../assets/lichess/pieces/totoy/wp.svg")),
        ("totoy", "bk") => Some(include_str!("../../assets/lichess/pieces/totoy/bk.svg")),
        ("totoy", "bq") => Some(include_str!("../../assets/lichess/pieces/totoy/bq.svg")),
        ("totoy", "br") => Some(include_str!("../../assets/lichess/pieces/totoy/br.svg")),
        ("totoy", "bb") => Some(include_str!("../../assets/lichess/pieces/totoy/bb.svg")),
        ("totoy", "bn") => Some(include_str!("../../assets/lichess/pieces/totoy/bn.svg")),
        ("totoy", "bp") => Some(include_str!("../../assets/lichess/pieces/totoy/bp.svg")),
        ("xkcd", "wk") => Some(include_str!("../../assets/lichess/pieces/xkcd/wk.svg")),
        ("xkcd", "wq") => Some(include_str!("../../assets/lichess/pieces/xkcd/wq.svg")),
        ("xkcd", "wr") => Some(include_str!("../../assets/lichess/pieces/xkcd/wr.svg")),
        ("xkcd", "wb") => Some(include_str!("../../assets/lichess/pieces/xkcd/wb.svg")),
        ("xkcd", "wn") => Some(include_str!("../../assets/lichess/pieces/xkcd/wn.svg")),
        ("xkcd", "wp") => Some(include_str!("../../assets/lichess/pieces/xkcd/wp.svg")),
        ("xkcd", "bk") => Some(include_str!("../../assets/lichess/pieces/xkcd/bk.svg")),
        ("xkcd", "bq") => Some(include_str!("../../assets/lichess/pieces/xkcd/bq.svg")),
        ("xkcd", "br") => Some(include_str!("../../assets/lichess/pieces/xkcd/br.svg")),
        ("xkcd", "bb") => Some(include_str!("../../assets/lichess/pieces/xkcd/bb.svg")),
        ("xkcd", "bn") => Some(include_str!("../../assets/lichess/pieces/xkcd/bn.svg")),
        ("xkcd", "bp") => Some(include_str!("../../assets/lichess/pieces/xkcd/bp.svg")),
        _ => None,
    }
}

pub fn board_colors(id: &str) -> Option<(crate::theme::Rgba, crate::theme::Rgba)> {
    let b = board_set(id)?;
    Some((crate::theme::Rgba::rgb(b.light[0], b.light[1], b.light[2]), crate::theme::Rgba::rgb(b.dark[0], b.dark[1], b.dark[2])))
}
