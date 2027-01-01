use crate::geometry::{Pt, Rect};
use serde::Deserialize;

#[derive(Clone, Default, Deserialize, Debug)]
#[serde(default)]
pub struct Node {
    pub id: usize,
    pub title: String,
    pub bounds: Rect,
    pub frame: Rect,
    pub region: Option<Vec<Rect>>,
    pub children: Vec<Node>,
    pub panes: Vec<Rect>,
}
pub fn valid_pane(r: Rect) -> bool {
    r.w() >= 16 && r.h() >= 16
}
impl Node {
    #[inline]
    pub fn contains(&self, p: Pt) -> bool {
        self.bounds.contains(p)
            && self
                .region
                .as_ref()
                .is_none_or(|parts| parts.iter().any(|r| r.contains(p)))
    }
    pub fn attach(&mut self, panes: &[(usize, Rect)]) {
        for &(id, r) in panes {
            if self.id == id {
                let r = r.intersect(self.bounds);
                if valid_pane(r) && r != self.bounds && !self.panes.contains(&r) {
                    self.panes.push(r)
                }
            }
        }
        for child in &mut self.children {
            child.attach(panes)
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Hit<'a> {
    pub id: usize,
    pub title: &'a str,
    pub bounds: Rect,
}

/// Resolve occlusion at each level. Even a child too small for snapping
/// can cover a sibling or prevent a parent UIA pane from winning.
pub fn at(mut nodes: &[Node], p: Pt) -> Option<Hit<'_>> {
    let mut leaf = nodes.iter().find(|n| n.contains(p))?;
    let mut owner = leaf;
    loop {
        nodes = &leaf.children;
        let Some(child) = nodes.iter().find(|n| n.contains(p)) else {
            break;
        };
        if child.bounds != owner.bounds && valid_pane(child.bounds) {
            owner = child
        }
        leaf = child;
    }
    let mut best = owner.bounds;
    for &pane in &leaf.panes {
        if pane.contains(p) && pane.area() < best.area() {
            best = pane
        }
    }
    let id = if best == owner.bounds {
        if !owner.frame.empty() {
            best = owner.frame;
        }
        owner.id
    } else {
        leaf.id
    };
    Some(Hit {
        id,
        title: &owner.title,
        bounds: best,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{pt, rect};
    #[test]
    fn occlusion_child_order_and_leaf_panes() {
        #[derive(Deserialize)]
        struct Fixture {
            roots: Vec<Node>,
            hits: Vec<Case>,
        }
        #[derive(Deserialize)]
        struct Case {
            point: Pt,
            id: usize,
            rect: Rect,
        }
        let f: Fixture =
            serde_json::from_str(include_str!("../testdata/behavior/window-tree.json")).unwrap();
        for event in f.hits {
            let hit = at(&f.roots, event.point);
            assert_eq!(
                hit.map_or((0, Rect::default()), |h| (h.id, h.bounds)),
                (event.id, event.rect)
            );
        }
        let mut n = Node {
            id: 2,
            bounds: rect(-60, 0, 50, 100),
            region: Some(vec![rect(-60, 0, 0, 100), rect(10, 0, 50, 100)]),
            ..Default::default()
        };
        let other = Node {
            id: 3,
            bounds: n.bounds,
            ..Default::default()
        };
        n.attach(&[
            (2, rect(-42, 3, -26, 19)),
            (2, rect(-42, 3, -26, 19)),
            (2, rect(-42, 3, -27, 19)),
        ]);
        assert_eq!(n.panes.len(), 1);
        assert_eq!(at(&[n, other], pt(3, 10)).unwrap().id, 3);
    }
}
