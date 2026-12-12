//! The board as a tree: the sidebar outline, "Arrange as tree", Markdown export,
//! and the minimap's geometry.

use super::*;
use std::collections::HashSet;

const H_GAP: f32 = 160.0;
const V_GAP: f32 = 60.0;
const ROOT_GAP: f32 = 140.0;

impl Tangle {
    /// Children of each card, in reading order (top to bottom).
    fn children(&self) -> HashMap<u64, Vec<u64>> {
        let mut kids: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(a, b) in &self.edges {
            if self.node(a).is_some() && self.node(b).is_some() {
                kids.entry(a).or_default().push(b);
            }
        }
        for list in kids.values_mut() {
            list.sort_by(|x, y| self.reading_order(*x, *y));
        }
        kids
    }

    fn reading_order(&self, a: u64, b: u64) -> std::cmp::Ordering {
        let (pa, pb) = (self.node(a).map(|n| n.pos), self.node(b).map(|n| n.pos));
        match (pa, pb) {
            (Some(pa), Some(pb)) => pa.y.total_cmp(&pb.y).then(pa.x.total_cmp(&pb.x)),
            _ => std::cmp::Ordering::Equal,
        }
    }

    /// Cards nobody links to, in reading order; cards only reachable through a
    /// cycle come last.
    fn roots(&self) -> Vec<u64> {
        let targets: HashSet<u64> = self.edges.iter().map(|e| e.1).collect();
        let mut roots: Vec<u64> = self.nodes.iter().map(|n| n.id).filter(|id| !targets.contains(id)).collect();
        roots.sort_by(|a, b| self.reading_order(*a, *b));
        roots
    }

    /// The board as an indented list: (depth, card).
    pub(super) fn outline(&self) -> Vec<(usize, u64)> {
        let kids = self.children();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        fn walk(id: u64, depth: usize, kids: &HashMap<u64, Vec<u64>>, seen: &mut HashSet<u64>, out: &mut Vec<(usize, u64)>) {
            if !seen.insert(id) {
                return;
            }
            out.push((depth, id));
            for k in kids.get(&id).into_iter().flatten() {
                walk(*k, depth + 1, kids, seen, out);
            }
        }
        for r in self.roots() {
            walk(r, 0, &kids, &mut seen, &mut out);
        }
        let mut rest: Vec<u64> = self.nodes.iter().map(|n| n.id).filter(|id| !seen.contains(id)).collect();
        rest.sort_by(|a, b| self.reading_order(*a, *b));
        for id in rest {
            walk(id, 0, &kids, &mut seen, &mut out);
        }
        out
    }

    /// Lays linked cards out as trees, left to right, and loose cards in rows below.
    pub(super) fn tidy(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        self.end_editing();
        let kids = self.children();
        let linked: HashSet<u64> = self.edges.iter().flat_map(|&(a, b)| [a, b]).collect();
        let outline = self.outline();
        let size = |s: &Self, id: u64| s.node(id).map(|n| n.full().size()).unwrap_or(Vec2::ZERO);

        // Column widths by depth.
        let mut col_w: Vec<f32> = Vec::new();
        for &(d, id) in outline.iter().filter(|(_, id)| linked.contains(id)) {
            if col_w.len() <= d {
                col_w.resize(d + 1, 0.0);
            }
            col_w[d] = col_w[d].max(size(self, id).x);
        }
        let mut col_x = vec![0.0f32; col_w.len()];
        for d in 1..col_w.len() {
            col_x[d] = col_x[d - 1] + col_w[d - 1] + H_GAP;
        }

        let anchor = outline.first().and_then(|(_, id)| self.node(*id)).map(|n| n.pos).unwrap_or(Pos2::ZERO);
        let mut targets: HashMap<u64, Pos2> = HashMap::new();
        let mut placed = HashSet::new();
        // Places a subtree with its top at `y`; returns the y below it.
        #[allow(clippy::too_many_arguments)]
        fn place(
            id: u64,
            depth: usize,
            y: f32,
            s: &Tangle,
            kids: &HashMap<u64, Vec<u64>>,
            col_x: &[f32],
            placed: &mut HashSet<u64>,
            targets: &mut HashMap<u64, Pos2>,
        ) -> f32 {
            if !placed.insert(id) {
                return y;
            }
            let h = s.node(id).map(|n| n.full().height()).unwrap_or(0.0);
            targets.insert(id, pos2(col_x.get(depth).copied().unwrap_or(0.0), y));
            let mut bottom = y + h;
            let mut cy = y;
            for k in kids.get(&id).into_iter().flatten() {
                if placed.contains(k) {
                    continue;
                }
                cy = place(*k, depth + 1, cy, s, kids, col_x, placed, targets) + V_GAP;
                bottom = bottom.max(cy - V_GAP);
            }
            bottom
        }
        let mut y = 0.0;
        for &(d, id) in &outline {
            if d == 0 && linked.contains(&id) {
                y = place(id, 0, y, self, &kids, &col_x, &mut placed, &mut targets) + ROOT_GAP;
            }
        }
        // Loose cards in rows as wide as the trees (or a sensible width).
        let width = (col_x.last().copied().unwrap_or(0.0) + col_w.last().copied().unwrap_or(0.0)).max(2400.0);
        let (mut x, mut row_h) = (0.0f32, 0.0f32);
        for &(_, id) in &outline {
            if placed.contains(&id) {
                continue;
            }
            let s = size(self, id);
            if x > 0.0 && x + s.x > width {
                x = 0.0;
                y += row_h + V_GAP;
                row_h = 0.0;
            }
            targets.insert(id, pos2(x, y));
            placed.insert(id);
            x += s.x + V_GAP;
            row_h = row_h.max(s.y);
        }

        self.checkpoint();
        let mut moves = Vec::new();
        let mut bounds = Rect::NOTHING;
        for n in &self.nodes {
            if let Some(t) = targets.get(&n.id) {
                let to = anchor + t.to_vec2();
                bounds = bounds.union(Rect::from_min_size(to, n.full().size()));
                moves.push((n.id, n.pos, to));
            }
        }
        self.layout_anim = Some(LayoutAnim { start: self.now, moves });
        self.fly_to_rect(bounds, 1.0);
        self.dirty = true;
    }

    /// Moves animations along: the camera flying, cards gliding into place.
    pub(super) fn animate(&mut self, now: f64, dt: f32) {
        if let Some((pan, zoom)) = self.fly {
            let t = 1.0 - (-dt * 12.0).exp();
            self.pan = self.pan + (pan - self.pan) * t;
            self.zoom += (zoom - self.zoom) * t;
            self.last_zoom_change = now;
            if (pan - self.pan).length() < 0.5 && (zoom - self.zoom).abs() < 0.001 {
                self.pan = pan;
                self.zoom = zoom;
                self.fly = None;
            }
            self.dirty = true;
        }
        if let Some(anim) = &self.layout_anim {
            let t = ((now - anim.start) / 0.45).clamp(0.0, 1.0) as f32;
            let e = 1.0 - (1.0 - t).powi(3);
            let moves = anim.moves.clone();
            for (id, from, to) in moves {
                if let Some(n) = self.node_mut(id) {
                    n.pos = from.lerp(to, e);
                }
            }
            if t >= 1.0 {
                self.layout_anim = None;
            }
            self.dirty = true;
        }
    }

    /// The board as a Markdown outline: pages as links, notes as text.
    pub(super) fn markdown(&self) -> String {
        let mut out = format!("# {}\n\n", self.board_name);
        for (depth, id) in self.outline() {
            let Some(n) = self.node(id) else { continue };
            let indent = "  ".repeat(depth);
            match n.kind {
                Kind::Page => out.push_str(&format!("{indent}- [{}]({})\n", n.label().replace(['[', ']'], ""), n.url)),
                Kind::Note => {
                    let mut lines = n.text.lines().map(str::trim).filter(|l| !l.is_empty());
                    let first = lines.next().unwrap_or("").trim_start_matches('#').trim();
                    out.push_str(&format!("{indent}- {first}\n"));
                    for l in lines {
                        let l = l.trim_start_matches("- ").trim_start_matches("* ");
                        out.push_str(&format!("{indent}  - {l}\n"));
                    }
                }
            }
        }
        out
    }

    // ---- minimap --------------------------------------------------------

    pub(super) fn minimap_rect(&self) -> Option<Rect> {
        // Out of the way while a page has the keyboard.
        let reading = self.focused.and_then(|id| self.node(id)).is_some_and(|n| n.is_page()) && self.drag != Drag::Minimap;
        if !self.show_minimap || reading || self.nodes.is_empty() || !self.canvas.is_positive() {
            return None;
        }
        let size = vec2(216.0, 144.0);
        Some(Rect::from_min_size(self.canvas.max - size - vec2(14.0, 14.0), size))
    }

    /// The world area the minimap shows: every card and the current view.
    pub(super) fn minimap_world(&self) -> Rect {
        if let Some(b) = self.minimap_bounds {
            return b;
        }
        let mut r = Rect::from_min_max(self.s2w(self.canvas.min), self.s2w(self.canvas.max));
        for n in &self.nodes {
            r = r.union(n.full());
        }
        r.expand(r.width().max(r.height()) * 0.04)
    }

    /// World to minimap: (center of the world area, its minimap center, scale).
    pub(super) fn minimap_map(&self) -> Option<(Pos2, Pos2, f32)> {
        let m = self.minimap_rect()?.shrink(8.0);
        let w = self.minimap_world();
        let scale = (m.width() / w.width()).min(m.height() / w.height());
        Some((w.center(), m.center(), scale))
    }

    /// Centers the view on the world point under a minimap position.
    pub(super) fn minimap_jump(&mut self, p: Pos2) {
        let Some((wc, mc, scale)) = self.minimap_map() else { return };
        let world = wc + (p - mc) / scale;
        self.pan = self.canvas.size() / 2.0 - world.to_vec2() * self.zoom;
        self.fly = None;
        self.dirty = true;
    }
}
