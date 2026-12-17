//! The analysis tree: every line a position has been explored through.
//!
//! The review board and the free board both need more than a linear game. A
//! player tries a move, backs up and tries another; those alternatives have to
//! survive navigation, and a PGN file that already contains variations has to
//! load into the same shape.
//!
//! The tree is stored as nodes, each holding the move that reached it and the
//! position it produced. `children[0]` is the mainline continuation; every
//! further child is an alternative to it, which is exactly where PGN writes a
//! variation. Navigation is a path of node indices from the roots, so moving
//! back and forward never replays a game.

use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Move, Position};

use super::PgnTags;
use super::pgn_tree::{AnnotatedGame, AnnotatedMove};

/// Marks the position before any move.
pub const ROOT: usize = usize::MAX;

/// One explored move.
#[derive(Clone, Debug)]
pub struct TreeNode {
    pub parent: usize,
    pub mv: Move,
    pub uci: String,
    pub san: String,
    /// FEN of the position this move produced.
    pub fen: String,
    pub comment: String,
    pub nags: Vec<String>,
    /// Mainline continuation first, alternatives after it.
    pub children: Vec<usize>,
}

/// A tree of explored lines with a current branch.
#[derive(Clone, Debug)]
pub struct AnalysisTree {
    pub start_fen: String,
    pub nodes: Vec<TreeNode>,
    /// First moves: the mainline first, alternatives after it.
    pub roots: Vec<usize>,
    /// Node indices from the first move to the current position.
    pub path: Vec<usize>,
}

fn fen_of(position: &Chess) -> String {
    Fen::from_position(position, EnPassantMode::Legal).to_string()
}

fn standard_fen() -> String {
    fen_of(&Chess::default())
}

fn parse_fen(fen: &str) -> Result<Chess, super::CoreError> {
    Fen::from_ascii(fen.trim().as_bytes())
        .map_err(|e| super::CoreError::Fen(e.to_string()))?
        .into_position(CastlingMode::Standard)
        .map_err(|e| super::CoreError::Fen(e.to_string()))
}

fn san_move(position: &Chess, san: &str) -> Option<Move> {
    SanPlus::from_ascii(san.trim().as_bytes())
        .ok()?
        .san
        .to_move(position)
        .ok()
}

impl AnalysisTree {
    /// A tree with one position and no moves.
    pub fn from_fen(fen: &str) -> Result<Self, super::CoreError> {
        parse_fen(fen)?;
        Ok(Self {
            start_fen: fen.trim().to_string(),
            nodes: Vec::new(),
            roots: Vec::new(),
            path: Vec::new(),
        })
    }

    /// The tree of a played game, as one line.
    pub fn from_game(game: &super::Game) -> Self {
        let mut tree =
            Self::from_fen(&game.start().fen).expect("the game's start position is valid");
        for entry in game.entries() {
            tree.play(entry.mv);
        }
        tree.path.clear();
        tree
    }

    /// The tree of an annotated PGN game, variations included.
    ///
    /// Moves that do not replay are counted and reported rather than guessed
    /// at: a corrupt branch is dropped, the rest of the file still loads.
    pub fn from_annotated(game: &AnnotatedGame) -> (Self, Vec<String>) {
        let start = match &game.start_fen {
            Some(fen) => parse_fen(fen).unwrap_or_default(),
            None => Chess::default(),
        };
        let mut tree = Self {
            start_fen: fen_of(&start),
            nodes: Vec::new(),
            roots: Vec::new(),
            path: Vec::new(),
        };
        let mut skipped = Vec::new();
        tree.add_line(ROOT, &start, &game.moves, &mut skipped);
        (tree, skipped)
    }

    /// Add one line under `parent`, and every variation attached to its moves.
    fn add_line(
        &mut self,
        parent: usize,
        base: &Chess,
        line: &[AnnotatedMove],
        skipped: &mut Vec<String>,
    ) {
        let mut position = base.clone();
        let mut parent = parent;
        for annotated in line {
            let Some(mv) = san_move(&position, &annotated.san) else {
                skipped.push(annotated.san.clone());
                // The rest of this line cannot be trusted from here.
                break;
            };
            // A variation attached to a move replaces that move, so it branches
            // from the position the move was played out of.
            let branch_base = position.clone();
            let index = self.push_node(parent, mv, &annotated.san, &branch_base);
            self.nodes[index].comment = annotated.comment.clone();
            self.nodes[index].nags = annotated.nags.clone();
            position = position.play(mv).expect("the move was just parsed here");
            for variation in &annotated.variations {
                self.add_line(parent, &branch_base, variation, skipped);
            }
            parent = index;
        }
    }

    /// Append a node under `parent`, with the position the move produced.
    fn push_node(&mut self, parent: usize, mv: Move, san: &str, base: &Chess) -> usize {
        let next = base.clone().play(mv).expect("only legal moves are pushed");
        let index = self.nodes.len();
        self.nodes.push(TreeNode {
            parent,
            mv,
            uci: super::move_to_uci(mv),
            san: san.to_string(),
            fen: fen_of(&next),
            comment: String::new(),
            nags: Vec::new(),
            children: Vec::new(),
        });
        if parent == ROOT {
            self.roots.push(index);
        } else {
            self.nodes[parent].children.push(index);
        }
        index
    }

    /// Add a new move from the current position. Returns the node index.
    pub fn play(&mut self, mv: Move) -> usize {
        let position = self.current_position();
        let san = SanPlus::from_move(position, mv).to_string();
        let parent = self.path.last().copied().unwrap_or(ROOT);
        let index = self.push_node(parent, mv, &san, &self.current_position());
        self.path.push(index);
        index
    }

    /// Select a move from the current position, creating it when it is new.
    /// Returns the node index, or `None` when it is illegal.
    pub fn select_or_play(&mut self, mv: Move) -> Option<usize> {
        let position = self.current_position();
        if position.clone().play(mv).is_err() {
            return None;
        }
        let parent = self.path.last().copied().unwrap_or(ROOT);
        let siblings: &[usize] = if parent == ROOT {
            &self.roots
        } else {
            &self.nodes[parent].children
        };
        if let Some(&existing) = siblings.iter().find(|&&i| self.nodes[i].mv == mv) {
            self.path.push(existing);
            return Some(existing);
        }
        Some(self.play(mv))
    }

    /// Try a move given in UCI, reusing an existing branch when there is one.
    pub fn play_uci(&mut self, uci: &str) -> Option<usize> {
        let position = self.current_position();
        let mv = super::parse_uci(&position, uci)?;
        self.select_or_play(mv)
    }

    /// The position at the current path, rebuilt from the stored FEN.
    pub fn current_position(&self) -> Chess {
        match self.path.last() {
            Some(&index) => parse_fen(&self.nodes[index].fen).unwrap_or_default(),
            None => parse_fen(&self.start_fen).unwrap_or_default(),
        }
    }

    pub fn current_fen(&self) -> String {
        self.path
            .last()
            .map(|&i| self.nodes[i].fen.clone())
            .unwrap_or_else(|| self.start_fen.clone())
    }

    pub fn current_node(&self) -> Option<&TreeNode> {
        self.path.last().and_then(|&i| self.nodes.get(i))
    }

    /// The mainline from the start to the end of the first branch.
    pub fn mainline_path(&self) -> Vec<usize> {
        let mut path = Vec::new();
        let mut next = self.roots.first().copied();
        while let Some(index) = next {
            path.push(index);
            next = self.nodes[index].children.first().copied();
        }
        path
    }

    /// The ply of the current position: how many moves deep it is.
    pub fn ply(&self) -> usize {
        self.path.len()
    }

    pub fn is_at_start(&self) -> bool {
        self.path.is_empty()
    }

    /// Children of the current position, mainline first.
    pub fn continuations(&self) -> Vec<usize> {
        let parent = self.path.last().copied().unwrap_or(ROOT);
        if parent == ROOT {
            self.roots.clone()
        } else {
            self.nodes[parent].children.clone()
        }
    }

    pub fn back(&mut self) -> bool {
        self.path.pop().is_some()
    }

    pub fn forward(&mut self) -> bool {
        let next = self
            .path
            .last()
            .map(|&i| self.nodes[i].children.first().copied())
            .unwrap_or_else(|| self.roots.first().copied());
        match next {
            Some(index) => {
                self.path.push(index);
                true
            }
            None => false,
        }
    }

    /// Select the continuation that is already there, without adding a move.
    pub fn select_continuation(&mut self, node: usize) -> bool {
        let siblings = self.continuations();
        if siblings.contains(&node) {
            self.path.push(node);
            return true;
        }
        false
    }

    pub fn goto_end(&mut self) {
        self.path = self.mainline_path();
    }

    pub fn goto_start(&mut self) {
        self.path.clear();
    }

    /// Make the given node the current position, walking its parent chain.
    pub fn goto(&mut self, node: usize) -> bool {
        if node >= self.nodes.len() {
            return false;
        }
        let mut path = Vec::new();
        let mut current = node;
        loop {
            path.push(current);
            let parent = self.nodes[current].parent;
            if parent == ROOT {
                break;
            }
            current = parent;
        }
        path.reverse();
        self.path = path;
        true
    }

    /// Move to the previous (`delta < 0`) or next (`delta > 0`) sibling of the
    /// current move, keeping the path up to the parent intact. This is the
    /// analysis board's Up/Down variation navigation.
    pub fn step_sibling(&mut self, delta: isize) -> bool {
        let Some(&current) = self.path.last() else {
            return false;
        };
        let parent = self.nodes[current].parent;
        let siblings: Vec<usize> = if parent == ROOT {
            self.roots.clone()
        } else {
            self.nodes[parent].children.clone()
        };
        let Some(pos) = siblings.iter().position(|&i| i == current) else {
            return false;
        };
        let next = pos as isize + delta;
        if next < 0 || next >= siblings.len() as isize {
            return false;
        }
        let replacement = siblings[next as usize];
        if let Some(last) = self.path.last_mut() {
            *last = replacement;
        }
        true
    }

    /// Delete the current move and every variation below it. The current
    /// position becomes the move's parent. Returns `false` at the start
    /// position where there is nothing to delete.
    pub fn delete_current(&mut self) -> bool {
        let Some(&target) = self.path.last() else {
            return false;
        };
        if target >= self.nodes.len() {
            return false;
        }
        let len = self.nodes.len();
        let mut doomed = vec![false; len];
        let mut stack = vec![target];
        while let Some(index) = stack.pop() {
            if index >= len || doomed[index] {
                continue;
            }
            doomed[index] = true;
            stack.extend(self.nodes[index].children.iter().copied());
        }

        // Compact the node list, remapping every surviving index.
        let mut map = vec![usize::MAX; len];
        let mut nodes = Vec::with_capacity(len);
        for old in 0..len {
            if !doomed[old] {
                map[old] = nodes.len();
                nodes.push(self.nodes[old].clone());
            }
        }
        for node in &mut nodes {
            node.parent = if node.parent == ROOT {
                ROOT
            } else {
                map[node.parent]
            };
            node.children.retain(|c| *c < len && map[*c] != usize::MAX);
            for child in &mut node.children {
                *child = map[*child];
            }
        }
        self.roots.retain(|r| *r < len && map[*r] != usize::MAX);
        for root in &mut self.roots {
            *root = map[*root];
        }
        self.path.pop();
        let parent_path = std::mem::take(&mut self.path);
        self.path = parent_path
            .into_iter()
            .filter(|p| *p < len && map[*p] != usize::MAX)
            .map(|p| map[p])
            .collect();
        self.nodes = nodes;
        true
    }

    /// One edge deeper along the mainline, for the board's forward arrow.
    pub fn next_mainline(&self) -> Option<usize> {
        let parent = self.path.last().copied().unwrap_or(ROOT);
        if parent == ROOT {
            self.roots.first().copied()
        } else {
            self.nodes[parent].children.first().copied()
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree holds no moves yet.
    #[allow(dead_code)] // analysis-tree API surface not called by the current screens.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Whether the current position is one of several alternatives, which is
    /// what makes a branch worth showing.
    pub fn has_siblings(&self) -> bool {
        self.continuations().len() > 1
    }

    /// Export the whole tree as an annotated game.
    pub fn to_annotated(&self, tags: &PgnTags) -> AnnotatedGame {
        let mut game = AnnotatedGame {
            start_fen: (self.start_fen != standard_fen()).then(|| self.start_fen.clone()),
            result: tags.result.clone(),
            ..AnnotatedGame::default()
        };
        let pairs = [
            ("Event", tags.event.as_str()),
            ("Site", tags.site.as_str()),
            ("Date", tags.date.as_str()),
            ("Round", tags.round.as_str()),
            ("White", tags.white.as_str()),
            ("Black", tags.black.as_str()),
        ];
        for (name, value) in pairs {
            game.tags.insert(name.to_string(), value.to_string());
        }
        game.tags.insert(
            "Result".into(),
            tags.result.clone().unwrap_or_else(|| "*".into()),
        );
        if let Some(eco) = &tags.eco {
            game.tags.insert("ECO".into(), eco.clone());
        }
        if let Some(opening) = &tags.opening {
            game.tags.insert("Opening".into(), opening.clone());
        }
        if !tags.time_control.is_empty() {
            game.tags
                .insert("TimeControl".into(), tags.time_control.clone());
        }
        if let Some(fen) = &game.start_fen {
            game.tags.insert("FEN".into(), fen.clone());
            game.tags.insert("SetUp".into(), "1".into());
        }
        if let Some(&first) = self.roots.first() {
            game.moves = self.export_line(first, &self.roots[1..]);
        }
        game
    }

    /// Walk the first branch, writing each move's alternatives beside it.
    fn export_line(&self, first: usize, siblings: &[usize]) -> Vec<AnnotatedMove> {
        let mut out = Vec::new();
        let mut siblings: Vec<usize> = siblings.to_vec();
        let mut current = first;
        loop {
            let node = &self.nodes[current];
            let mut mv = AnnotatedMove {
                san: node.san.clone(),
                comment: node.comment.clone(),
                nags: node.nags.clone(),
                ..AnnotatedMove::default()
            };
            for &alt in &siblings {
                mv.variations.push(self.export_line(alt, &[]));
            }
            out.push(mv);
            siblings = node.children.iter().skip(1).copied().collect();
            match node.children.first() {
                Some(&next) => current = next,
                None => break,
            }
        }
        out
    }

    pub fn to_pgn(&self, tags: &PgnTags) -> String {
        self.to_annotated(tags).to_pgn()
    }

    /// Load a PGN document: the first game's tree, plus any moves that failed.
    pub fn from_pgn(pgn: &str) -> Result<(Self, Vec<String>), String> {
        crate::ui_thread_guard!("AnalysisTree::from_pgn");
        let games = super::pgn_tree::parse_annotated(pgn).map_err(|e| e.to_string())?;
        let first = games.first().ok_or("the PGN contains no game")?;
        Ok(Self::from_annotated(first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> AnalysisTree {
        let (tree, skipped) = AnalysisTree::from_pgn(
            "[Event \"t\"]\n[Result \"*\"]\n\n1. e4 e5 (1... c5 2. Nf3) 2. Nf3 Nc6 *\n",
        )
        .unwrap();
        assert!(skipped.is_empty(), "every move replays: {skipped:?}");
        tree
    }

    #[test]
    fn the_annotated_file_loads_as_a_tree() {
        let tree = tree();
        assert_eq!(tree.roots.len(), 1);
        assert_eq!(tree.nodes.len(), 6, "e4 e5, the c5 branch, then Nf3 Nc6");
        let e4 = tree.roots[0];
        let e5 = tree.nodes[e4].children[0];
        let c5 = tree.nodes[e4].children[1];
        assert_eq!(tree.nodes[e5].san, "e5");
        assert_eq!(tree.nodes[c5].san, "c5");
        assert_eq!(tree.nodes[c5].children.len(), 1, "c5 Nf3");
        assert_eq!(tree.roots[0], e4);
    }

    #[test]
    fn navigation_follows_the_mainline_and_respects_branches() {
        let mut tree = tree();
        assert!(tree.forward());
        assert_eq!(tree.current_node().unwrap().san, "e4");
        assert!(tree.forward());
        assert_eq!(tree.current_node().unwrap().san, "e5");
        assert_eq!(tree.continuations().len(), 1);
        assert!(tree.back());
        assert_eq!(tree.current_node().unwrap().san, "e4");
        assert_eq!(tree.continuations().len(), 2);
        assert!(tree.has_siblings());
        let c5 = tree.continuations()[1];
        assert!(tree.goto(c5));
        assert_eq!(tree.ply(), 2);
        assert_eq!(tree.current_node().unwrap().san, "c5");
        assert_eq!(tree.current_fen(), tree.nodes[c5].fen);
    }

    #[test]
    fn a_free_move_extends_the_tree_and_a_returning_move_reuses_its_node() {
        let mut tree = tree();
        tree.goto_start();
        let before = tree.nodes.len();
        let d4 = tree.play_uci("d2d4").expect("legal");
        assert_eq!(tree.nodes.len(), before + 1);
        assert_eq!(tree.roots.len(), 2, "e4 and d4");
        tree.goto_start();
        let again = tree.play_uci("d2d4").expect("legal");
        assert_eq!(again, d4);
        assert_eq!(tree.nodes.len(), before + 1);
    }

    #[test]
    fn a_variation_written_from_a_free_branch_round_trips() {
        let mut tree = tree();
        tree.goto_start();
        tree.play_uci("d2d4").unwrap();
        tree.play_uci("d7d5").unwrap();
        tree.goto_start();
        tree.play_uci("c2c4").unwrap();

        let tags = PgnTags::with_players("A", "B");
        let text = tree.to_pgn(&tags);
        let reloaded = AnalysisTree::from_pgn(&text).unwrap();
        assert!(reloaded.1.is_empty(), "written PGN must replay");
        let reloaded = reloaded.0;
        assert_eq!(reloaded.nodes.len(), tree.nodes.len());
        assert_eq!(reloaded.roots.len(), 3);
        let names: Vec<&str> = reloaded
            .roots
            .iter()
            .map(|&i| reloaded.nodes[i].san.as_str())
            .collect();
        assert_eq!(names, vec!["e4", "d4", "c4"]);
    }

    #[test]
    fn an_illegal_branch_is_reported_and_dropped() {
        let (tree, skipped) = AnalysisTree::from_pgn("1. e4 e5 (1... Kh6) 2. Nf3 *\n").unwrap();
        assert_eq!(skipped, vec!["Kh6".to_string()]);
        assert_eq!(tree.nodes.len(), 3, "e4, e5 and Nf3 survived");
    }

    #[test]
    fn a_fen_position_is_the_root_of_its_own_tree() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let mut tree = AnalysisTree::from_fen(fen).unwrap();
        assert!(tree.is_empty());
        assert_eq!(tree.current_fen(), fen);
        tree.play_uci("e2e4").unwrap();
        assert_eq!(tree.ply(), 1);
        assert_eq!(tree.nodes[0].parent, ROOT);
    }

    #[test]
    fn sibling_stepping_walks_variations_without_adding_nodes() {
        let mut tree = tree();
        assert!(tree.forward(), "e4");
        assert!(tree.forward(), "e5");
        let nodes_before = tree.nodes.len();
        // e5 and c5 are siblings under e4: Up/Down walks between them in place.
        assert_eq!(tree.current_node().unwrap().san, "e5");
        assert!(tree.step_sibling(1));
        assert_eq!(tree.current_node().unwrap().san, "c5");
        assert!(!tree.step_sibling(1));
        assert!(tree.step_sibling(-1));
        assert_eq!(tree.current_node().unwrap().san, "e5");
        // Back at e4, which is the only root: it has no siblings either side.
        assert!(tree.back(), "back to e4");
        assert_eq!(tree.current_node().unwrap().san, "e4");
        assert!(!tree.step_sibling(1));
        assert!(!tree.step_sibling(-1));
        assert_eq!(tree.nodes.len(), nodes_before);
        assert_eq!(tree.ply(), 1);
    }

    #[test]
    fn deleting_a_variation_removes_its_subtree_and_returns_to_the_parent() {
        let mut tree = tree();
        let e4 = tree.roots[0];
        let c5 = tree.nodes[e4].children[1];
        tree.goto(c5);
        assert_eq!(tree.current_node().unwrap().san, "c5");
        let before = tree.nodes.len();
        assert!(tree.delete_current());
        assert_eq!(
            tree.nodes.len(),
            before - 2,
            "c5 and its Nf3 child are gone"
        );
        assert_eq!(
            tree.current_fen(),
            tree.nodes[e4].fen,
            "parent position is current"
        );
        assert_eq!(tree.ply(), 1);
        assert_eq!(tree.nodes[tree.roots[0]].children.len(), 1, "e5 remains");
        // Deleting the whole e4 root leaves an empty tree at the start position.
        tree.goto_start();
        assert!(!tree.delete_current(), "nothing to delete at the start");
        tree.goto(tree.roots[0]);
        assert!(tree.delete_current());
        assert!(tree.is_empty());
        assert_eq!(
            tree.current_fen(),
            AnalysisTree::from_fen(&tree.start_fen).unwrap().start_fen
        );
    }

    #[test]
    fn a_played_game_becomes_one_line() {
        let mut game = super::super::Game::new();
        for uci in ["e2e4", "e7e5", "g1f3"] {
            game.play_uci(uci).unwrap();
        }
        let tree = AnalysisTree::from_game(&game);
        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(tree.mainline_path().len(), 3);
        let sans: Vec<&str> = tree.nodes.iter().map(|n| n.san.as_str()).collect();
        assert_eq!(sans, vec!["e4", "e5", "Nf3"]);
    }
}
